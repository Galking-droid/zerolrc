//! GSMTC-backed media session for Windows.

use std::time::Duration;

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::core::init_mta;

use crate::media_session::{MediaSession, NowPlaying};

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
        // Several sessions can claim to be playing (e.g. a stale browser
        // stream next to the actual player), and GetCurrentSession can point
        // at the stale one. Prefer the playing session whose timeline was
        // updated most recently.
        let mut best: Option<Sample> = None;
        if let Ok(sessions) = self.manager.GetSessions() {
            for session in sessions {
                let Some(sample) = read_session(&session) else {
                    continue;
                };
                if !sample.info.is_playing {
                    continue;
                }
                if best
                    .as_ref()
                    .is_none_or(|current| sample.last_updated > current.last_updated)
                {
                    best = Some(sample);
                }
            }
        }
        if let Some(sample) = best {
            return Some(sample.info);
        }
        read_session(&self.manager.GetCurrentSession().ok()?).map(|sample| sample.info)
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
