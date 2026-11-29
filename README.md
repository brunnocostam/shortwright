# Shortwright

Local-first desktop tool that helps creators produce narrated short-form videos
(YouTube Shorts) with a human approving every step: Claude writes the script,
Shortwright narrates, illustrates, renders and uploads, and nothing is published
without your approval.

> Status: early development (M0). Not usable yet.

- Architecture: [docs/architecture.md](docs/architecture.md)
- License: [MIT](LICENSE)

## Stack

Tauri v2 · Rust (core) · React + TypeScript (UI) · Remotion (rendering sidecar) · SQLite

## Development

Requirements: macOS, Rust (stable), Node 24+, pnpm 10+.

```sh
pnpm install
pnpm dev     # run the desktop app
pnpm test    # Rust + TS tests
pnpm lint    # fmt, clippy, linters
```
