//! Desktop overlay application for zerolrc.
//!
//! Planned: egui/eframe overlay + GSMTC media session on Windows.
//! See `docs/PLAN.md`.

mod media_session;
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
        [] => println!("zerolrc-app: overlay not implemented yet (see docs/PLAN.md)"),
        _ => eprintln!("usage: zerolrc-app [--now-playing | --sessions]"),
    }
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
