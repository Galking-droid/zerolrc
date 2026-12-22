//! Matching between a playing song and the local lyrics files.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::{decode, parse};

/// One lyrics file found in the lyrics folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    pub path: PathBuf,
    /// Title from the file tags, if present.
    pub title: Option<String>,
    /// Artist from the file tags, if present.
    pub artist: Option<String>,
    title_key: Option<String>,
    artist_key: Option<String>,
    stem_key: String,
    stem_artist: Option<String>,
    stem_title: String,
}

/// A scored candidate.
#[derive(Debug)]
pub struct Match<'a> {
    pub entry: &'a IndexEntry,
    pub score: u32,
}

/// Index of the lyrics files in a folder, used to find the lyrics of a song.
#[derive(Debug, Default)]
pub struct LyricsIndex {
    entries: Vec<IndexEntry>,
}

impl LyricsIndex {
    /// Scans `folder` recursively for `.lrc`/`.txt` files.
    ///
    /// Unreadable files are skipped; only failing to read the folder itself
    /// is an error.
    pub fn scan(folder: &Path) -> io::Result<Self> {
        let mut entries = Vec::new();
        let mut stack = vec![folder.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for dir_entry in fs::read_dir(&dir)? {
                let path = dir_entry?.path();
                if path.is_dir() {
                    stack.push(path);
                } else if is_lyrics_file(&path)
                    && let Some(entry) = IndexEntry::load(&path)
                {
                    entries.push(entry);
                }
            }
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Self { entries })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[IndexEntry] {
        &self.entries
    }

    /// All candidates for a song, best first.
    pub fn find_all(&self, title: &str, artist: &str) -> Vec<Match<'_>> {
        let title = normalize(title);
        let artist = normalize(artist);
        let mut matches: Vec<Match<'_>> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let score = entry.score(&title, &artist);
                (score > 0).then_some(Match { entry, score })
            })
            .collect();
        matches.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.entry.path.cmp(&b.entry.path))
        });
        matches
    }

    /// Best candidate for a song, if any.
    pub fn find(&self, title: &str, artist: &str) -> Option<Match<'_>> {
        self.find_all(title, artist).into_iter().next()
    }
}

impl IndexEntry {
    fn load(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        let (text, _encoding) = decode(&bytes);
        let file = parse(&text).file;

        let stem = path.file_stem()?.to_string_lossy();
        let (stem_artist, stem_title) = split_stem(&stem);

        Some(Self {
            path: path.to_path_buf(),
            title: file.metadata.title.clone(),
            artist: file.metadata.artist.clone(),
            title_key: file.metadata.title.as_deref().map(normalize),
            artist_key: file.metadata.artist.as_deref().map(normalize),
            stem_key: normalize(&stem),
            stem_artist: stem_artist.as_deref().map(normalize),
            stem_title: normalize(&stem_title),
        })
    }

    fn score(&self, title: &str, artist: &str) -> u32 {
        if title.is_empty() {
            return 0;
        }
        let mut best = 0;
        let pairs = [
            (self.artist_key.as_deref(), self.title_key.as_deref()),
            (self.stem_artist.as_deref(), Some(self.stem_title.as_str())),
        ];
        for (candidate_artist, candidate_title) in pairs {
            let Some(candidate_title) = candidate_title else {
                continue;
            };
            best = best.max(pair_score(candidate_artist, candidate_title, title, artist));
        }
        if best == 0 && self.stem_key.contains(title) {
            best = 20;
        }
        best
    }
}

/// Scores a `(candidate artist, candidate title)` pair against a query.
///
/// 0 means "not a candidate at all". Exact title and artist is 90.
fn pair_score(
    candidate_artist: Option<&str>,
    candidate_title: &str,
    title: &str,
    artist: &str,
) -> u32 {
    if candidate_title.is_empty() {
        return 0;
    }

    let title_exact = candidate_title == title;
    if !title_exact && !candidate_title.contains(title) && !title.contains(candidate_title) {
        return 0;
    }

    let artist_score = match candidate_artist {
        Some(candidate) if !candidate.is_empty() && !artist.is_empty() => {
            if candidate == artist {
                30
            } else if candidate.contains(artist) || artist.contains(candidate) {
                20
            } else {
                0
            }
        }
        // Unknown artist on either side: give the benefit of the doubt.
        _ => 10,
    };

    if artist_score == 0 {
        return 0;
    }

    let title_score = if title_exact { 60 } else { 30 };
    title_score + artist_score
}

fn is_lyrics_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lrc") || ext.eq_ignore_ascii_case("txt"))
}

/// Splits `Artist - Title` filenames, dropping a leading track number.
fn split_stem(stem: &str) -> (Option<String>, String) {
    let mut rest = stem.trim();
    let without_track =
        rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-' || c == ' ');
    if !without_track.is_empty() {
        rest = without_track;
    }
    match rest.split_once(" - ") {
        Some((artist, title)) => (Some(artist.trim().to_owned()), title.trim().to_owned()),
        None => (None, rest.trim().to_owned()),
    }
}

/// Folds text for matching: lowercase, accents removed, punctuation turned
/// into single spaces. Non-Latin scripts are kept as-is.
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.to_lowercase().chars() {
        let folded = fold_accent(ch);
        if folded.is_alphanumeric() {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            out.push(folded);
            pending_space = false;
        } else {
            pending_space = true;
        }
    }
    out
}

fn fold_accent(c: char) -> char {
    match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' | 'ā' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'é' | 'è' | 'ë' | 'ê' | 'ē' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ñ' | 'ń' => 'n',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'ø' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' => 's',
        'ž' => 'z',
        'ł' => 'l',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("zerolrc-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn normalize_folds_case_accents_and_punctuation() {
        assert_eq!(normalize("AC_DC"), "ac dc");
        assert_eq!(normalize("AC-DC"), "ac dc");
        assert_eq!(normalize("Bogotá"), "bogota");
        assert_eq!(normalize("  Ñandú!!  "), "nandu");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn split_stem_drops_track_numbers() {
        assert_eq!(
            split_stem("05 Deftones - Street Carp"),
            (Some("Deftones".to_owned()), "Street Carp".to_owned())
        );
        assert_eq!(
            split_stem("Adele - Easy On Me"),
            (Some("Adele".to_owned()), "Easy On Me".to_owned())
        );
        assert_eq!(split_stem("intro"), (None, "intro".to_owned()));
    }

    #[test]
    fn index_matches_tags_and_filenames() {
        let dir = TempDir::new("matching");
        fs::write(
            dir.path().join("AC_DC - Highway To Hell.lrc"),
            "[ti:Highway to Hell]\n[ar:ACDC]\n[00:01.00]Synthetic line one\n",
        )
        .unwrap();
        fs::write(dir.path().join("untagged.lrc"), "[00:01.00]Synthetic\n").unwrap();

        let index = LyricsIndex::scan(dir.path()).unwrap();
        assert_eq!(index.len(), 2);

        // Filename match: AC_DC vs AC/DC.
        let found = index.find("Highway to Hell", "AC/DC").unwrap();
        assert!(found.entry.path.ends_with("AC_DC - Highway To Hell.lrc"));

        // Tag match: exact artist from tags.
        let found = index.find("Highway to Hell", "ACDC").unwrap();
        assert_eq!(found.score, 90);

        // No match at all.
        assert!(index.find("Unknown Song", "Nobody").is_none());

        // Empty artist (e.g. streams) still matches on the title.
        assert!(index.find("Untagged", "").is_some());
        assert!(index.find("Something Else", "").is_none());
        assert!(index.find("Highway to Hell", "").is_some());
    }
}
