//! Floating, always-on-top lyrics overlay.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Color32, RichText};

use zerolrc_core::{LrcFile, LyricsIndex, decode, parse};

use crate::media_session::{MediaSession, PositionTracker};
use crate::windows_session::WindowsMediaSession;

const POLL_INTERVAL: Duration = Duration::from_millis(500);

const BG: Color32 = Color32::from_rgba_premultiplied(24, 60, 123, 150);
const FG: Color32 = Color32::from_rgb(0xEC, 0xEC, 0xEC);
const FG_LOW: Color32 = Color32::from_rgb(0x82, 0x97, 0xBD);

/// What identifies the current song.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SongKey {
    title: String,
    artist: String,
}

pub struct OverlayApp {
    session: WindowsMediaSession,
    index: LyricsIndex,
    tracker: PositionTracker,
    last_poll: Option<Instant>,
    song: Option<SongKey>,
    lyrics: Option<LrcFile>,
    lyrics_path: Option<PathBuf>,
    status: String,
    /// User adjustment in ms: positive shows the lyrics later.
    user_offset_ms: i64,
}

impl OverlayApp {
    pub fn new(session: WindowsMediaSession, index: LyricsIndex) -> Self {
        Self {
            session,
            index,
            tracker: PositionTracker::default(),
            last_poll: None,
            song: None,
            lyrics: None,
            lyrics_path: None,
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
            self.song = Some(key);
            self.user_offset_ms = 0;
        }
    }

    fn load_lyrics(&mut self, key: &SongKey) {
        self.lyrics = None;
        self.lyrics_path = None;

        let Some(found) = self.index.find(&key.title, &key.artist) else {
            self.status = format!("no lyrics for {} - {}", key.artist, key.title);
            return;
        };

        let path = found.entry.path.clone();
        let Some(bytes) = fs::read(&path).ok() else {
            self.status = format!("could not read {}", path.display());
            return;
        };
        let (text, _encoding) = decode(&bytes);
        self.lyrics = Some(parse(&text).file);
        self.status = format!("{} - {}", key.artist, key.title);
        self.lyrics_path = Some(path);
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
    }

    fn draw(&self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, BG);

        // Frameless window: dragging anywhere moves it.
        let response = ui.interact(rect, egui::Id::unique("overlay-drag"), egui::Sense::drag());
        if response.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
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
                            ui.label(RichText::new(&line.text).size(30.0).strong().color(FG));
                        } else {
                            ui.label(RichText::new(&line.text).size(15.0).color(FG_LOW));
                        }
                    }
                }
                (None, _) => {
                    ui.label(RichText::new(&self.status).size(18.0).color(FG_LOW));
                }
                (Some(_), None) => {
                    ui.label(
                        RichText::new("waiting for playback...")
                            .size(18.0)
                            .color(FG_LOW),
                    );
                }
            }

            ui.add_space(8.0);
            let hint = format!(
                "{}  ·  offset {:+#} ms  ·  drag to move  ·  ← → offset  ·  Esc close",
                self.status, self.user_offset_ms,
            );
            ui.label(RichText::new(hint).size(11.0).color(FG_LOW));
        });
    }
}

impl eframe::App for OverlayApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        self.handle_keys(ui.ctx());
        self.draw(ui);
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}
