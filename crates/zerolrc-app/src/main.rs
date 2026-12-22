//! Desktop overlay application for zerolrc.
//!
//! See `docs/PLAN.md`.

mod media_session;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod winamp_session;
#[cfg(windows)]
mod windows_session;

use std::env;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [flag] if flag == "--now-playing" => probe_now_playing(),
        [flag] if flag == "--sessions" => list_sessions(),
        [flag, dir] if flag == "--lyrics" => run_overlay(dir),
        _ => eprintln!("usage: zerolrc-app --lyrics <dir> | --now-playing | --sessions"),
    }
}

/// Starts the floating lyrics overlay against `lyrics_dir`.
#[cfg(windows)]
fn run_overlay(lyrics_dir: &str) {
    use std::path::PathBuf;

    use eframe::egui;
    use zerolrc_core::LyricsIndex;

    use crate::overlay::OverlayApp;
    use crate::windows_session::WindowsMediaSession;

    let lyrics_dir = PathBuf::from(lyrics_dir);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_inner_size([760.0, 220.0])
            .with_min_inner_size([320.0, 120.0]),
        ..Default::default()
    };

    let result = eframe::run_native(
        "zerolrc",
        options,
        Box::new(move |cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = egui::Color32::TRANSPARENT;
            visuals.window_fill = egui::Color32::TRANSPARENT;
            cc.egui_ctx.set_visuals(visuals);

            let session = WindowsMediaSession::new().map_err(|error| error.to_string())?;
            let index = LyricsIndex::scan(&lyrics_dir).map_err(|error| error.to_string())?;
            Ok(Box::new(OverlayApp::new(session, index)))
        }),
    );
    if let Err(error) = result {
        eprintln!("could not run the overlay: {error}");
    }
}

#[cfg(not(windows))]
fn run_overlay(_lyrics_dir: &str) {
    eprintln!("the overlay is only supported on Windows for now");
}

/// Prints what the system reports playing for a few seconds (debug aid).
#[cfg(windows)]
fn probe_now_playing() {
    use std::thread;
    use std::time::{Duration, Instant};

    use media_session::PositionTracker;

    let mut session = match windows_session::WindowsMediaSession::new() {
        Ok(session) => session,
        Err(error) => {
            eprintln!("could not open the media session manager: {error}");
            return;
        }
    };

    let mut tracker = PositionTracker::default();
    for _ in 0..20 {
        let now = Instant::now();
        match media_session::MediaSession::now_playing(&mut session) {
            Some(info) => {
                tracker.update(info.position, info.is_playing, now);
                let position = tracker.position(now).unwrap_or_default();
                println!(
                    "{} {}",
                    if info.is_playing {
                        "playing"
                    } else {
                        "paused "
                    },
                    format_duration(position)
                );
                println!("  title:  {}", info.title);
                println!("  artist: {}", info.artist);
                println!("  album:  {}", info.album.as_deref().unwrap_or("-"));
            }
            None => println!("no active media session"),
        }
        thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(not(windows))]
fn probe_now_playing() {
    eprintln!("--now-playing is only supported on Windows for now");
}

/// Lists every GSMTC session with its source app (debug aid).
#[cfg(windows)]
fn list_sessions() {
    let session = match windows_session::WindowsMediaSession::new() {
        Ok(session) => session,
        Err(error) => {
            eprintln!("could not open the media session manager: {error}");
            return;
        }
    };

    let sessions = session.list_sessions();
    if sessions.is_empty() {
        println!("no media sessions");
        return;
    }
    for session in sessions {
        println!(
            "{} [{}] {} - {}",
            if session.is_playing {
                "playing"
            } else {
                "paused "
            },
            session.app_id,
            session.artist,
            session.title,
        );
        println!(
            "  position: {:?}  last_updated: {}",
            session.position, session.last_updated
        );
    }
}

#[cfg(not(windows))]
fn list_sessions() {
    eprintln!("--sessions is only supported on Windows for now");
}

#[cfg(windows)]
fn format_duration(duration: std::time::Duration) -> String {
    let total = duration.as_millis();
    let minutes = total / 60_000;
    let seconds = (total % 60_000) / 1000;
    let millis = total % 1000;
    format!("{minutes:02}:{seconds:02}.{millis:03}")
}
