//! Platform-independent core of zerolrc: `.lrc` parsing, model and matching.
//!
//! This crate must not contain UI or platform-specific code so it stays
//! testable on any OS.

use std::time::Duration;

/// A parsed `.lrc` file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LrcFile {
    /// Metadata tags (`[ti:]`, `[ar:]`, ...) and the global offset.
    pub metadata: Metadata,
    /// Timed lines, sorted by timestamp.
    pub lines: Vec<LyricLine>,
}

/// Metadata tags of a `.lrc` file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub author: Option<String>,
    /// Global offset in milliseconds, applied to every timestamp when
    /// querying the active line (the raw timestamps are kept unmodified).
    pub offset_ms: i64,
}

/// One timed lyric line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub timestamp: Duration,
    pub text: String,
    /// Word-level timestamps (enhanced LRC).
    pub words: Option<Vec<LyricWord>>,
}

/// One word with its own timestamp (enhanced LRC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricWord {
    pub timestamp: Duration,
    pub text: String,
}
