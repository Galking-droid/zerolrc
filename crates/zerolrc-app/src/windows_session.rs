//! GSMTC-backed media session for Windows.

use std::time::Duration;

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::core::init_mta;

use crate::media_session::{MediaSession, NowPlaying};

/// Reads the active Windows media session (SMTC/GSMTC).
pub struct WindowsMediaSession {
    manager: SessionManager,
}

impl WindowsMediaSession {
    pub fn new() -> windows::core::Result<Self> {
        init_mta()?;
        let manager = SessionManager::RequestAsync()?.join()?;
        Ok(Self { manager })
    }
}

impl MediaSession for WindowsMediaSession {
    fn now_playing(&mut self) -> Option<NowPlaying> {
        // Prefer any session that is actually playing: GetCurrentSession can
        // point at a stale session while another player is the audible one.
        if let Ok(sessions) = self.manager.GetSessions() {
            for session in sessions {
                if let Some(info) = read_session(&session)
                    && info.is_playing
                {
                    return Some(info);
                }
            }
        }
        read_session(&self.manager.GetCurrentSession().ok()?)
    }
}

fn read_session(
    session: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
) -> Option<NowPlaying> {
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

    Some(NowPlaying {
        title,
        artist,
        album,
        position,
        is_playing,
    })
}

/// Converts a WinRT `TimeSpan` (100-nanosecond ticks) into a [`Duration`].
fn timespan_to_duration(span: windows::Foundation::TimeSpan) -> Duration {
    let ticks = span.duration.max(0) as u64;
    Duration::from_nanos(ticks.saturating_mul(100))
}
