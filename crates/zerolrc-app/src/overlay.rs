//! Floating, always-on-top lyrics overlay.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::Color32;

use zerolrc_core::{LrcFile, LyricsIndex, decode, parse};

use crate::media_session::{MediaSession, PositionTracker};
use crate::settings::Settings;
use crate::windows_session::WindowsMediaSession;

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const WATCH_INTERVAL: Duration = Duration::from_secs(2);

/// #183C7B at ~35% opacity, premultiplied (from_rgba_unmultiplied is not const).
const BG_ALPHA: u8 = 90;
const BG: Color32 = Color32::from_rgba_premultiplied(
    (0x18 * BG_ALPHA as u16 / 255) as u8,
    (0x3C * BG_ALPHA as u16 / 255) as u8,
    (0x7B * BG_ALPHA as u16 / 255) as u8,
    BG_ALPHA,
);
const FG: Color32 = Color32::WHITE;
const FG_LOW: Color32 = Color32::from_rgb(0xC7, 0xD4, 0xEA);
const SHADOW: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 180);

/// What identifies the current song.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SongKey {
    title: String,
    artist: String,
}

/// One candidate file when several lyrics match a song.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    path: PathBuf,
    label: String,
    score: u32,
}

impl Candidate {
    fn from_path(path: &Path, score: u32) -> Self {
        let label = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Self {
            path: path.to_path_buf(),
            label,
            score,
        }
    }
}

pub struct OverlayApp {
    session: WindowsMediaSession,
    index: LyricsIndex,
    settings: Settings,
    lyrics_dir: PathBuf,
    tracker: PositionTracker,
    last_poll: Option<Instant>,
    last_watch: Option<Instant>,
    folder_fingerprint: u64,
    song: Option<SongKey>,
    lyrics: Option<LrcFile>,
    lyrics_path: Option<PathBuf>,
    /// Matching files waiting for the user to pick one.
    candidates: Vec<Candidate>,
    /// Settings key of the song being chosen, if any.
    choice_key: Option<String>,
    status: String,
    /// User adjustment in ms: positive shows the lyrics later.
    user_offset_ms: i64,
}

impl OverlayApp {
    pub fn new(
        session: WindowsMediaSession,
        index: LyricsIndex,
        settings: Settings,
        lyrics_dir: PathBuf,
    ) -> Self {
        let folder_fingerprint = folder_fingerprint(&lyrics_dir);
        Self {
            session,
            index,
            settings,
            lyrics_dir,
            tracker: PositionTracker::default(),
            last_poll: None,
            last_watch: None,
            folder_fingerprint,
            song: None,
            lyrics: None,
            lyrics_path: None,
            candidates: Vec::new(),
            choice_key: None,
            status: "waiting for a song...".to_owned(),
            user_offset_ms: 0,
        }
    }

    fn poll(&mut self) {
        let now = Instant::now();
        if self
            .last_poll
            .is_some_and(|last| now.duration_since(last) < POLL_INTERVAL)
        {
            return;
        }
        self.last_poll = Some(now);

        let Some(info) = self.session.now_playing() else {
            self.song = None;
            self.lyrics = None;
            self.lyrics_path = None;
            self.status = "no song playing".to_owned();
            return;
        };

        self.tracker.update(info.position, info.is_playing, now);

        let key = SongKey {
            title: info.title.clone(),
            artist: info.artist.clone(),
        };
        if self.song.as_ref() != Some(&key) {
            self.load_lyrics(&key);
            self.user_offset_ms = self
                .settings
                .offsets_ms
                .get(&Settings::offset_key(&key.artist, &key.title))
                .copied()
                .unwrap_or(0);
            self.song = Some(key);
        }
    }

    fn load_lyrics(&mut self, key: &SongKey) {
        self.lyrics = None;
        self.lyrics_path = None;
        self.candidates.clear();
        self.choice_key = None;
        self.status = format!("{} - {}", key.artist, key.title);

        let song_key = Settings::offset_key(&key.artist, &key.title);
        if let Some(path) = self.settings.chosen_files.get(&song_key).cloned() {
            self.load_path(&path);
            return;
        }

        let candidates = self.index.find_all(&key.title, &key.artist);
        let Some(best) = candidates.first() else {
            self.status = format!("no lyrics for {} - {}", key.artist, key.title);
            return;
        };
        let top_score = best.score;
        let tied: Vec<Candidate> = candidates
            .iter()
            .take_while(|candidate| candidate.score == top_score)
            .take(5)
            .map(|candidate| Candidate::from_path(&candidate.entry.path, candidate.score))
            .collect();

        if let [only] = tied.as_slice() {
            let path = only.path.clone();
            self.load_path(&path);
        } else {
            self.status = format!("{} - {}: several matches", key.artist, key.title);
            self.candidates = tied;
            self.choice_key = Some(song_key);
        }
    }

    /// Loads and parses one lyrics file.
    fn load_path(&mut self, path: &Path) {
        self.lyrics = None;
        self.lyrics_path = None;
        let Some(bytes) = fs::read(path).ok() else {
            self.status = format!("could not read {}", path.display());
            return;
        };
        let (text, _encoding) = decode(&bytes);
        self.lyrics = Some(parse(&text).file);
        self.lyrics_path = Some(path.to_path_buf());
    }

    /// Applies the candidate clicked by the user and remembers the choice.
    fn choose(&mut self, index: usize) {
        let Some(candidate) = self.candidates.get(index).cloned() else {
            return;
        };
        self.load_path(&candidate.path);
        if let Some(key) = self.choice_key.take() {
            self.settings.chosen_files.insert(key, candidate.path);
            if let Err(error) = self.settings.save() {
                self.status = format!("could not save settings: {error}");
            }
        }
        self.candidates.clear();
    }

    /// Re-scans the lyrics folder when its contents change on disk.
    fn watch_folder(&mut self) {
        let now = Instant::now();
        if self
            .last_watch
            .is_some_and(|last| now.duration_since(last) < WATCH_INTERVAL)
        {
            return;
        }
        self.last_watch = Some(now);

        let fingerprint = folder_fingerprint(&self.lyrics_dir);
        if fingerprint == self.folder_fingerprint {
            return;
        }
        self.folder_fingerprint = fingerprint;

        match LyricsIndex::scan(&self.lyrics_dir) {
            Ok(index) => self.index = index,
            Err(error) => {
                self.status = format!("could not rescan {}: {error}", self.lyrics_dir.display());
                return;
            }
        }
        if let Some(song) = self.song.clone() {
            self.load_lyrics(&song);
        }
    }

    /// Playback position at `now`, adjusted by the user offset.
    fn query_position(&self, now: Instant) -> Option<Duration> {
        let position = self.tracker.position(now)?;
        Some(if self.user_offset_ms >= 0 {
            position.saturating_sub(Duration::from_millis(self.user_offset_ms as u64))
        } else {
            position.saturating_add(Duration::from_millis(self.user_offset_ms.unsigned_abs()))
        })
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let (escape, earlier, later) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Escape),
                input.key_pressed(egui::Key::ArrowLeft),
                input.key_pressed(egui::Key::ArrowRight),
            )
        });
        if escape {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if earlier {
            self.user_offset_ms -= 100;
        }
        if later {
            self.user_offset_ms += 100;
        }
        if (earlier || later)
            && let Some(song) = &self.song
        {
            self.settings.offsets_ms.insert(
                Settings::offset_key(&song.artist, &song.title),
                self.user_offset_ms,
            );
            if let Err(error) = self.settings.save() {
                self.status = format!("could not save settings: {error}");
            }
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, BG);

        // Frameless window: dragging anywhere moves it.
        let response = ui.interact(rect, egui::Id::unique("overlay-drag"), egui::Sense::drag());
        if response.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let mut clicked: Option<usize> = None;
        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
            if self.candidates.is_empty() {
                match (&self.lyrics, self.query_position(Instant::now())) {
                    (Some(lyrics), Some(position)) => {
                        let current = lyrics.line_index_at(position);
                        for (index, line) in lyrics.lines.iter().enumerate() {
                            if line.text.trim().is_empty() {
                                continue;
                            }
                            let distance = match current {
                                Some(current) => index.abs_diff(current),
                                None => index,
                            };
                            if distance > 2 {
                                continue;
                            }
                            if Some(index) == current {
                                shadowed_text(ui, &line.text, 30.0, FG);
                            } else {
                                shadowed_text(ui, &line.text, 15.0, FG_LOW);
                            }
                        }
                    }
                    (None, _) => {
                        shadowed_text(ui, &self.status, 18.0, FG_LOW);
                    }
                    (Some(_), None) => {
                        shadowed_text(ui, "waiting for playback...", 18.0, FG_LOW);
                    }
                }
            } else {
                shadowed_text(ui, "several matches - click one:", 15.0, FG_LOW);
                for (index, candidate) in self.candidates.iter().enumerate() {
                    let label = format!("{}  [{}]", candidate.label, candidate.score);
                    if ui.button(egui::RichText::new(label).size(13.0)).clicked() {
                        clicked = Some(index);
                    }
                }
            }

            ui.add_space(8.0);
            let hint = format!(
                "{}  ·  offset {:+#} ms  ·  drag to move  ·  ← → offset  ·  Esc close",
                self.status, self.user_offset_ms,
            );
            shadowed_text(ui, &hint, 11.0, FG_LOW);
        });

        if let Some(index) = clicked {
            self.choose(index);
        }
    }
}

impl eframe::App for OverlayApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        self.watch_folder();
        self.handle_keys(ui.ctx());
        self.draw(ui);
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

/// Cheap fingerprint of a folder's contents (paths, sizes and mtimes) used to
/// detect changes without a file-watching dependency.
fn folder_fingerprint(dir: &Path) -> u64 {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            path.hash(&mut hasher);
            if let Ok(metadata) = entry.metadata() {
                metadata.len().hash(&mut hasher);
                if let Ok(modified) = metadata.modified() {
                    let nanos = modified
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|age| age.as_nanos())
                        .unwrap_or(0);
                    nanos.hash(&mut hasher);
                }
            }
        }
    }
    hasher.finish()
}

/// Draws text with a dark 1px shadow so it stays readable over any backdrop,
/// which matters because the window background is mostly transparent.
fn shadowed_text(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) {
    let font = egui::FontId::proportional(size);
    let shadow = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), SHADOW);
    let main = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let (rect, _) = ui.allocate_exact_size(main.size(), egui::Sense::hover());
    let pos = rect.min;
    for delta in [
        egui::vec2(-1.0, 0.0),
        egui::vec2(1.0, 0.0),
        egui::vec2(0.0, -1.0),
        egui::vec2(0.0, 1.0),
    ] {
        ui.painter().galley(pos + delta, shadow.clone(), SHADOW);
    }
    ui.painter().galley(pos, main, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_changes_with_folder_contents() {
        let dir = std::env::temp_dir().join(format!("zerolrc-watch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let empty = folder_fingerprint(&dir);
        fs::write(dir.join("a.lrc"), "[00:01.00]x\n").unwrap();
        let added = folder_fingerprint(&dir);
        assert_ne!(empty, added);

        fs::write(dir.join("a.lrc"), "[00:02.00]much longer content\n").unwrap();
        let edited = folder_fingerprint(&dir);
        assert_ne!(added, edited);

        let _ = fs::remove_dir_all(&dir);
    }
}
