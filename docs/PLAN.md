# Project Plan

> Status: v0.1 planning. This document defines scope and structure; it will evolve.

## Vision

`zerolrc` is a tiny [MiniLyrics](https://www.crintsoft.com/)-like companion for synchronized
`.lrc` lyrics: it detects the song currently playing, finds its `.lrc` file locally and shows
the lyrics in sync in a floating overlay window.

## MVP (v0.1)

Three pillars, all required for v0.1:

1. **Full `.lrc` parser** (`zerolrc-core`)
   - Metadata tags: `[ti:]`, `[ar:]`, `[al:]`, `[by:]`, `[offset:]`, `[re:]`, `[ve:]`, `[length:]`, `[id:]` and unknown tags kept verbatim.
   - Timed lines `[mm:ss.xx]` / `[mm:ss.xxx]`, multiple timestamps per line (each expands into its own entry).
   - Enhanced LRC word-level timestamps `<mm:ss.xx>`.
   - Timestamp-only lines (instrumental gaps).
   - Global `offset` applied to timestamps.
   - Encoding detection: UTF-8/UTF-8 BOM, UTF-16 LE/BE BOM, and legacy fallbacks (GBK, Shift-JIS, CP1252) via `encoding_rs`, since real-world files (MiniLyrics, old rippers) are frequently not UTF-8.
   - Entries sorted by timestamp, stable for equal timestamps.
2. **Now playing detection** (Windows)
   - Read the active media session through GSMTC (`Windows.Media.Control` via the `windows` crate): title, artist, playback status and timeline position.
   - Initial target player for testing: **AIMP** (it registers a Windows SMTC session). Other players that register a GSMTC session are expected to work too.
   - Interpolate the position locally between polls to avoid drift.
   - Match against a local lyrics index built from a lyrics folder (default `C:\Lyrics`, configurable).
3. **Synchronized overlay**
   - Frameless, transparent, always-on-top, draggable window (egui/eframe).
   - Active line highlighted; previous/next lines dimmed; smooth scroll.
   - Offset adjustment (+/- ms) while playing.

### Acceptance criteria for v0.1

- Playing a track whose `.lrc` exists in the lyrics folder shows the correct line within ±200 ms of the audible lyrics, and stays in sync for a whole song.
- A `.lrc` with multi-timestamp lines and an `[offset:]` tag parses correctly (covered by tests).
- Files in UTF-8, UTF-16 and at least one legacy encoding (GBK) parse correctly.
- No panic on malformed `.lrc` files: the parser reports lenient errors and keeps the valid part.

### Non-goals for v0.1

- Lyrics editor / manual sync tool (planned for v0.3).
- Online lyrics search or download (planned for v0.4).
- Word-level karaoke rendering (parser supports it; the overlay shows it in v0.5).
- Platforms other than Windows (Linux/MPRIS later).
- Media players that don't register a GSMTC session.

## Architecture

Cargo workspace:

```
Cargo.toml            # workspace
crates/
  zerolrc-core/       # platform-independent: parser, model, matching, index
  zerolrc-app/        # eframe binary: overlay UI + Windows media session
  zerolrc-cli/        # dev aid: parse a file, print the active line, test matching
docs/
```

Design rules:

- `zerolrc-core` has no UI and no platform code → fully testable on any OS.
- Platform code (GSMTC) lives in `zerolrc-app` behind a small trait (`MediaSession`), so a Linux backend can be added later without touching the UI.
- The lyrics index is built once at startup by scanning the folder and cached in memory (persisted cache later).

### Key technical decisions

| Area | Decision | Why |
|------|----------|-----|
| GUI | `eframe`/`egui` | Lightweight, easy transparent always-on-top overlay, pure Rust |
| Media session | GSMTC via `windows` crate | Works with modern players without per-player plugins |
| Clock | Poll GSMTC + local interpolation | Timeline updates are coarse; interpolation keeps sync |
| Matching | Normalize artist/title, then score candidates | Filenames and tags disagree constantly (`AC_DC` vs `AC-DC`) |
| Encoding | `encoding_rs` with BOM first | Real-world `.lrc` files are often legacy-encoded |
| Errors | `thiserror` in libs, lenient parser | One bad line must not discard a whole file |

### Data model sketch (zerolrc-core)

```rust
pub struct LrcFile {
    pub metadata: Metadata,          // ti, ar, al, by, offset, raw tags
    pub lines: Vec<LyricLine>,        // sorted by timestamp
}

pub struct LyricLine {
    pub timestamp: Duration,
    pub text: String,
    pub words: Option<Vec<LyricWord>>, // enhanced LRC
}

pub struct LyricWord {
    pub timestamp: Duration,
    pub text: String,
}
```

## Roadmap

| Version | Scope |
|---------|-------|
| v0.1 | Parser + now playing + overlay (this plan) |
| v0.2 | Settings file, per-file offset persistence, folder watching, matching UI when several candidates exist |
| v0.3 | Visual editor / sync mode (tap-to-timestamp) |
| v0.4 | Online lyrics search/download (e.g. LRCLIB) |
| v0.5 | Word-level karaoke rendering, Linux (MPRIS) backend |

## Risks and notes

- **Lyrics copyright:** lyrics are copyrighted content. Test fixtures must be synthetic or public-domain snippets; never commit real lyrics from the local folder.
- **Clock drift:** the media session position and the actual audio output can differ by tens of ms; the manual offset exists precisely for this.
- **GSMTC coverage:** old players (e.g. classic Winamp) may not register a session; window-title sniffing could be a later fallback.
- **AIMP:** it does not publish an SMTC session natively. The official "Windows 10 Media Control" plugin (2023) makes it visible to GSMTC but reports **no timeline** (position 0), so it is not enough for synced lyrics. Planned v0.2 backend: read AIMP through the Winamp IPC emulation it exposes (`Winamp v1.x` window class, `AIMP2_RemoteInfo` for the native API) to get the playback position.
- **Encoding chaos:** expect GBK/Shift-JIS/UTF-16 mixed in the same folder.

## Development conventions

- Commits: [Conventional Commits](https://www.conventionalcommits.org/) and the `Assisted-by:` trailer when a substantial part of the change is AI-generated. AI tools never add `Signed-off-by:`.
- CI (GitHub Actions, `windows-latest`): `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`.
- Tests live next to the code; parser fixtures in `crates/zerolrc-core/tests/fixtures/` are synthetic.
