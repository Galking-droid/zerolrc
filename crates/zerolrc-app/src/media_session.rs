//! Platform-independent media session abstraction.

use std::time::{Duration, Instant};

/// What the system is currently playing, sampled at a poll instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Playback position at the moment of the poll.
    pub position: Duration,
    pub is_playing: bool,
}

/// Source of "what is playing right now".
pub trait MediaSession {
    fn now_playing(&mut self) -> Option<NowPlaying>;
}

/// Interpolates the playback position between coarse media-session polls.
///
/// GSMTC (and most media APIs) only refresh the timeline position every so
/// often; extrapolating from the last sample keeps the lyrics in sync.
#[derive(Debug, Default)]
pub struct PositionTracker {
    anchor: Option<Anchor>,
}

#[derive(Debug, Clone, Copy)]
struct Anchor {
    position: Duration,
    at: Instant,
    playing: bool,
}

impl PositionTracker {
    /// Feeds a fresh sample from the media session.
    pub fn update(&mut self, position: Duration, playing: bool, at: Instant) {
        self.anchor = Some(Anchor {
            position,
            at,
            playing,
        });
    }

    /// Best-effort position at `now`, extrapolated from the last sample.
    pub fn position(&self, now: Instant) -> Option<Duration> {
        let anchor = self.anchor?;
        if anchor.playing {
            Some(
                anchor
                    .position
                    .saturating_add(now.saturating_duration_since(anchor.at)),
            )
        } else {
            Some(anchor.position)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_while_playing() {
        let at = Instant::now();
        let mut tracker = PositionTracker::default();
        assert_eq!(tracker.position(at), None);
        tracker.update(Duration::from_secs(10), true, at);
        assert_eq!(
            tracker.position(at + Duration::from_millis(500)),
            Some(Duration::from_millis(10_500))
        );
    }

    #[test]
    fn freezes_when_paused() {
        let at = Instant::now();
        let mut tracker = PositionTracker::default();
        tracker.update(Duration::from_secs(10), false, at);
        assert_eq!(
            tracker.position(at + Duration::from_secs(5)),
            Some(Duration::from_secs(10))
        );
    }

    #[test]
    fn adopts_new_samples_on_seek() {
        let at = Instant::now();
        let mut tracker = PositionTracker::default();
        tracker.update(Duration::from_secs(100), true, at);
        tracker.update(Duration::from_secs(5), true, at + Duration::from_secs(1));
        assert_eq!(
            tracker.position(at + Duration::from_secs(2)),
            Some(Duration::from_secs(6))
        );
    }
}
