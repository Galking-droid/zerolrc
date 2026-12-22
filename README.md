# zerolrc

[![CI](https://github.com/Galking-droid/zerolrc/actions/workflows/ci.yml/badge.svg)](https://github.com/Galking-droid/zerolrc/actions/workflows/ci.yml)

A tiny [MiniLyrics](https://www.crintsoft.com/)-like lyrics companion for synchronized `.lrc` files, written in Rust.

> **Status:** v0.1 MVP working on Windows: floating overlay synced with the playing song. See [docs/PLAN.md](docs/PLAN.md) for scope and roadmap.

## Goals

- Read, display and follow synchronized `.lrc` lyrics in time with the music.
- Handle the `.lrc` files already on disk (e.g. a local lyrics folder), including multi-timestamp lines and metadata tags (`[ti:]`, `[ar:]`, `[al:]`, `[by:]`, `[offset:]`).
- Stay small and fast: a single lightweight binary.

## Usage

Settings are stored in `%APPDATA%\zerolrc\settings.toml`.

```sh
# first run: start the overlay and remember the lyrics folder
zerolrc-app --lyrics C:\Lyrics

# later runs
zerolrc-app --overlay

# optionally follow one player when several are active (GSMTC app id)
zerolrc-app --prefer AIMP.exe

# diagnostics
zerolrc-app --now-playing
zerolrc-app --sessions

# command-line tools for .lrc files
zerolrc-cli scan <dir>
zerolrc-cli parse <file>
zerolrc-cli match <dir> <artist> <title>
```

Overlay keys: drag to move, `←`/`→` adjust the offset (±100 ms, saved per song), `Esc` closes.

## AI assistance

Parts of this project are written with the help of AI coding tools (currently [opencode](https://opencode.ai) running a SubQ model). The human maintainer reviews every change, runs the tests and takes full responsibility for the code.

Commits with substantial AI-generated content carry an `Assisted-by:` trailer, following the convention used by the Linux kernel, the Apache Software Foundation and OpenTelemetry. AI tools never add `Signed-off-by:` and hold no copyright over the project.

## License

[MIT](LICENSE)
