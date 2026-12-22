//! Winamp-IPC media session.
//!
//! Many players (AIMP among them) emulate the classic Winamp window API: a
//! window with class `Winamp v1.x` that answers `WM_WA_IPC` messages. This
//! gives the playback position in milliseconds, which AIMP's SMTC plugin
//! does not report.

use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW,
};
use windows::core::{PCWSTR, w};

/// `WM_WA_IPC` is plain `WM_USER` in the Winamp API.
const WM_WA_IPC: u32 = 0x0400;
/// Returns 1 playing, 3 paused, 0 stopped (wa_ipc.h).
const IPC_ISPLAYING: usize = 104;
/// With mode 0 returns the position in ms, or -1 when not playing.
const IPC_GETOUTPUTTIME: usize = 105;

/// Playback state read through the Winamp API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinampState {
    pub position: Duration,
    pub is_playing: bool,
}

/// A Winamp-API-compatible player found through its `Winamp v1.x` window.
pub struct WinampSession {
    window: HWND,
}

impl WinampSession {
    /// Finds a running Winamp-API-compatible player, if any.
    pub fn find() -> Option<Self> {
        let window = unsafe { FindWindowW(w!("Winamp v1.x"), PCWSTR::null()) }.ok()?;
        Some(Self { window })
    }

    /// Process id owning the player window.
    pub fn process_id(&self) -> Option<u32> {
        let mut pid = 0u32;
        let thread = unsafe { GetWindowThreadProcessId(self.window, Some(&mut pid)) };
        (thread != 0 && pid != 0).then_some(pid)
    }

    /// Current position and playback state.
    pub fn state(&self) -> Option<WinampState> {
        let playing = send(self.window, 0, IPC_ISPLAYING)?;
        let position_ms = send(self.window, 0, IPC_GETOUTPUTTIME)?;
        let position = if position_ms > 0 {
            Duration::from_millis(position_ms as u64)
        } else {
            Duration::ZERO
        };
        Some(WinampState {
            position,
            is_playing: playing == 1,
        })
    }
}

/// Sends one `WM_WA_IPC` message and returns its result.
fn send(window: HWND, wparam: usize, lparam: usize) -> Option<isize> {
    let mut result = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            window,
            WM_WA_IPC,
            WPARAM(wparam),
            LPARAM(lparam as isize),
            SMTO_BLOCK | SMTO_ABORTIFHUNG,
            500,
            Some(&mut result),
        )
    };
    (sent.0 != 0).then_some(result as isize)
}
