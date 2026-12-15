# Shortwright

Local-first desktop tool that helps creators produce narrated short-form videos
(YouTube Shorts) with a human approving every step: Claude writes the script,
Shortwright narrates, illustrates, renders and uploads, and nothing is published
without your approval.

> Status: early development (M2: video pipeline). Not usable yet.

- Architecture: [docs/architecture.md](docs/architecture.md)
- License: [MIT](LICENSE)

### Third-party licenses to know about

- **Remotion** (video rendering) has its own license: free for individuals and
  companies with up to 3 employees; larger companies need a
  [Remotion company license](https://www.remotion.dev/license).
- **Images** come from Wikimedia Commons under free licenses (CC0, CC BY,
  CC BY-SA, public domain). Shortwright generates the attribution lines; keep
  them in the video description.
- **Narration** uses Microsoft Edge's online read-aloud voices, an unofficial
  service that may change without notice.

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

Rendering uses headless Chrome. Remotion downloads its own, but it hangs on some
macOS versions, so Shortwright uses the installed Google Chrome when present.
Preview the video template with `pnpm --filter @shortwright/renderer studio`.
