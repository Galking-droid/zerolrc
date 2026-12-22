//! GSMTC-backed media session for Windows.

use std::time::Duration;

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{PWSTR, init_mta};

use crate::media_session::{MediaSession, NowPlaying};
use crate::winamp_session::WinampSession;

/// Reads the active Windows media session (SMTC/GSMTC).
pub struct WindowsMediaSession {
    manager: SessionManager,
}

/// One media session as reported by GSMTC, for diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    /// AUMID of the app owning the session (e.g. `AIMP.exe`).
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub position: Duration,
    /// Timeline update time in 100 ns ticks since 1601 (raw, for debugging).
    pub last_updated: i64,
}

impl WindowsMediaSession {
    pub fn new() -> windows::core::Result<Self> {
        init_mta()?;
        let manager = SessionManager::RequestAsync()?.join()?;
        Ok(Self { manager })
    }

    /// Every media session currently reported by GSMTC (debug aid).
    pub fn list_sessions(&self) -> Vec<SessionSummary> {
        let mut summaries = Vec::new();
        if let Ok(sessions) = self.manager.GetSessions() {
            for session in sessions {
                let Some(sample) = read_session(&session) else {
                    continue;
                };
                summaries.push(SessionSummary {
                    app_id: sample.app_id,
                    title: sample.info.title,
                    artist: sample.info.artist,
                    is_playing: sample.info.is_playing,
                    position: sample.info.position,
                    last_updated: sample.last_updated,
                });
            }
        }
        summaries
    }
}

impl MediaSession for WindowsMediaSession {
    fn now_playing(&mut self) -> Option<NowPlaying> {
        // Live position from a Winamp-API player (e.g. AIMP), if any: AIMP's
        // SMTC plugin reports metadata but no timeline.
        let winamp = WinampSession::find().and_then(|session| {
            let state = session.state()?;
            let exe = session.process_id().and_then(process_file_name);
            Some((exe, state))
        });

        // Several sessions can claim to be playing (e.g. a stale browser
        // stream next to the actual player), and GetCurrentSession can point
        // at the stale one. Prefer the Winamp-API player when it is playing,
        // then the playing session whose timeline was updated most recently.
        let mut freshest: Option<Sample> = None;
        let mut winamp_playing: Option<NowPlaying> = None;
        if let Ok(sessions) = self.manager.GetSessions() {
            for session in sessions {
                let Some(sample) = read_session(&session) else {
                    continue;
                };
                if !sample.info.is_playing {
                    continue;
                }
                if let Some((exe, state)) = &winamp
                    && state.is_playing
                    && exe
                        .as_deref()
                        .is_some_and(|exe| exe.eq_ignore_ascii_case(&sample.app_id))
                {
                    let mut info = sample.info.clone();
                    info.position = state.position;
                    winamp_playing = Some(info);
                }
                if freshest
                    .as_ref()
                    .is_none_or(|current| sample.last_updated > current.last_updated)
                {
                    freshest = Some(sample);
                }
            }
        }

        if let Some(info) = winamp_playing {
            return Some(info);
        }
        if let Some(sample) = freshest {
            return Some(sample.info);
        }
        read_session(&self.manager.GetCurrentSession().ok()?).map(|sample| sample.info)
    }
}

/// File name (e.g. `AIMP.exe`) of the executable owning `pid`.
fn process_file_name(pid: u32) -> Option<String> {
    unsafe {
        let handle: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
        let path = String::from_utf16_lossy(&buffer[..size as usize]);
        path.rsplit('\\').next().map(str::to_owned)
    }
}

/// A session read, with the data needed to pick the freshest one.
struct Sample {
    app_id: String,
    info: NowPlaying,
    /// Timeline update time (100 ns ticks since 1601), comparable.
    last_updated: i64,
}

fn read_session(session: &Session) -> Option<Sample> {
    let app_id = session
        .SourceAppUserModelId()
        .map(|id| id.to_string_lossy())
        .unwrap_or_default();

    let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = properties
        .Title()
        .map(|title| title.to_string_lossy())
        .unwrap_or_default();
    let artist = properties
        .Artist()
        .map(|artist| artist.to_string_lossy())
        .unwrap_or_default();
    let album = properties
        .AlbumTitle()
        .map(|album| album.to_string_lossy())
        .ok()
        .filter(|album| !album.is_empty());

    let (position, last_updated) = session
        .GetTimelineProperties()
        .ok()
        .map(|timeline| {
            (
                timeline
                    .Position()
                    .map(timespan_to_duration)
                    .unwrap_or_default(),
                timeline
                    .LastUpdatedTime()
                    .map(|time| time.universal_time)
                    .unwrap_or(0),
            )
        })
        .unwrap_or_default();

    let is_playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|info| info.PlaybackStatus().ok())
        .is_some_and(|status| status == PlaybackStatus::Playing);

    Some(Sample {
        app_id,
        info: NowPlaying {
            title,
            artist,
            album,
            position,
            is_playing,
        },
        last_updated,
    })
}

/// Converts a WinRT `TimeSpan` (100-nanosecond ticks) into a [`Duration`].
fn timespan_to_duration(span: windows::Foundation::TimeSpan) -> Duration {
    let ticks = span.duration.max(0) as u64;
    Duration::from_nanos(ticks.saturating_mul(100))
}
