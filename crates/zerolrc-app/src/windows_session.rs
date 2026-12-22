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
    preferred_app: Option<String>,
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
        Ok(Self {
            manager,
            preferred_app: None,
        })
    }

    /// Follows `app` (a GSMTC app id like `AIMP.exe`) when set, regardless of
    /// which session Windows considers current.
    pub fn set_preferred_app(&mut self, app: Option<String>) {
        self.preferred_app = app;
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

        let mut samples: Vec<Sample> = Vec::new();
        if let Ok(sessions) = self.manager.GetSessions() {
            for session in sessions {
                if let Some(sample) = read_session(&session) {
                    samples.push(sample);
                }
            }
        }

        // Selection order: the preferred app (MiniLyrics-style "choose once"),
        // the Winamp-API player when it is playing, the freshest playing
        // timeline, and finally the freshest session of any kind.
        let preferred = self.preferred_app.as_deref().and_then(|app| {
            samples
                .iter()
                .find(|sample| sample.app_id.eq_ignore_ascii_case(app))
        });
        let winamp_sample = winamp
            .as_ref()
            .filter(|(_, state)| state.is_playing)
            .and_then(|(exe, _)| {
                let exe = exe.as_deref()?;
                samples
                    .iter()
                    .find(|sample| sample.app_id.eq_ignore_ascii_case(exe))
            });
        let freshest_playing = samples
            .iter()
            .filter(|sample| sample.info.is_playing)
            .max_by_key(|sample| sample.last_updated);
        let freshest = samples.iter().max_by_key(|sample| sample.last_updated);

        let chosen = preferred
            .or(winamp_sample)
            .or(freshest_playing)
            .or(freshest)?;
        let mut info = chosen.info.clone();

        // The Winamp IPC gives a live, millisecond-accurate position for its
        // player, better than the SMTC timeline (or filling it when absent).
        if let Some((exe, state)) = &winamp
            && exe
                .as_deref()
                .is_some_and(|exe| exe.eq_ignore_ascii_case(&chosen.app_id))
        {
            info.position = state.position;
            info.is_playing = state.is_playing;
        }

        Some(info)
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
