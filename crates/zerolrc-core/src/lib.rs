//! Platform-independent core of zerolrc: `.lrc` parsing, model and matching.
//!
//! This crate must not contain UI or platform-specific code so it stays
//! testable on any OS.

mod matching;
mod parser;

pub use matching::{IndexEntry, LyricsIndex, Match, normalize};
pub use parser::{ParseResult, Warning, WarningKind, decode, parse, parse_bytes};

use std::time::Duration;

/// A parsed `.lrc` file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LrcFile {
    /// Metadata tags (`[ti:]`, `[ar:]`, ...) and the global offset.
    pub metadata: Metadata,
    /// Timed lines, sorted by timestamp.
    pub lines: Vec<LyricLine>,
}

impl LrcFile {
    /// Effective display time of `line`, applying the global `[offset:]`.
    ///
    /// By LRC convention (Wikipedia/MobileRead) a positive offset makes the
    /// lyrics appear *sooner*: `effective = timestamp - offset`, saturating at
    /// zero. Note that some players apply the sign the other way around.
    pub fn effective_time(&self, line: &LyricLine) -> Duration {
        let offset = Duration::from_millis(self.metadata.offset_ms.unsigned_abs());
        if self.metadata.offset_ms >= 0 {
            line.timestamp.saturating_sub(offset)
        } else {
            line.timestamp.saturating_add(offset)
        }
    }

    /// Index of the last line whose effective timestamp is at or before
    /// `position`, or `None` if `position` is before the first line.
    pub fn line_index_at(&self, position: Duration) -> Option<usize> {
        self.lines
            .partition_point(|line| self.effective_time(line) <= position)
            .checked_sub(1)
    }
}

/// Metadata tags of a `.lrc` file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub author: Option<String>,
    /// Global offset in milliseconds from `[offset:]`.
    ///
    /// A positive value makes lyrics appear sooner; see
    /// [`LrcFile::effective_time`].
    pub offset_ms: i64,
    /// Every tag in file order, verbatim (including the recognized ones).
    pub tags: Vec<(String, String)>,
}

impl Metadata {
    /// Value of the last tag with the given key (case-insensitive).
    pub fn tag(&self, key: &str) -> Option<&str> {
        self.tags
            .iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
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
