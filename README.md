# zerolrc

[![CI](https://github.com/Galking-droid/zerolrc/actions/workflows/ci.yml/badge.svg)](https://github.com/Galking-droid/zerolrc/actions/workflows/ci.yml)

A tiny [MiniLyrics](https://www.crintsoft.com/)-like lyrics companion for synchronized `.lrc` files, written in Rust.

> **Status:** early planning. Nothing usable yet. See [docs/PLAN.md](docs/PLAN.md) for scope and roadmap.

## Goals

- Read, display and follow synchronized `.lrc` lyrics in time with the music.
- Handle the `.lrc` files already on disk (e.g. a local lyrics folder), including multi-timestamp lines and metadata tags (`[ti:]`, `[ar:]`, `[al:]`, `[by:]`, `[offset:]`).
- Stay small and fast: a single lightweight binary.

## AI assistance

Parts of this project are written with the help of AI coding tools (currently [opencode](https://opencode.ai) running a SubQ model). The human maintainer reviews every change, runs the tests and takes full responsibility for the code.

Commits with substantial AI-generated content carry an `Assisted-by:` trailer, following the convention used by the Linux kernel, the Apache Software Foundation and OpenTelemetry. AI tools never add `Signed-off-by:` and hold no copyright over the project.

## License

[MIT](LICENSE)
