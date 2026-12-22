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
                let Some((app_id, info)) = read_session(&session) else {
                    continue;
                };
                summaries.push(SessionSummary {
                    app_id,
                    title: info.title,
                    artist: info.artist,
                    is_playing: info.is_playing,
                    position: info.position,
                });
            }
        }
        summaries
    }
}

impl MediaSession for WindowsMediaSession {
    fn now_playing(&mut self) -> Option<NowPlaying> {
        // Prefer any session that is actually playing: GetCurrentSession can
        // point at a stale session while another player is the audible one.
        if let Ok(sessions) = self.manager.GetSessions() {
            for session in sessions {
                if let Some((_, info)) = read_session(&session)
                    && info.is_playing
                {
                    return Some(info);
                }
            }
        }
        read_session(&self.manager.GetCurrentSession().ok()?).map(|(_, info)| info)
    }
}

fn read_session(session: &Session) -> Option<(String, NowPlaying)> {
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

    let position = session
        .GetTimelineProperties()
        .ok()
        .and_then(|timeline| timeline.Position().ok())
        .map(timespan_to_duration)
        .unwrap_or_default();

    let is_playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|info| info.PlaybackStatus().ok())
        .is_some_and(|status| status == PlaybackStatus::Playing);

    Some((
        app_id,
        NowPlaying {
            title,
            artist,
            album,
            position,
            is_playing,
        },
    ))
}

/// Converts a WinRT `TimeSpan` (100-nanosecond ticks) into a [`Duration`].
fn timespan_to_duration(span: windows::Foundation::TimeSpan) -> Duration {
    let ticks = span.duration.max(0) as u64;
    Duration::from_nanos(ticks.saturating_mul(100))
}
