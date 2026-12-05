# Vendored: gantt-swarm-tracker

These files are a vendored copy of [gantt-swarm-tracker](https://github.com/bsommers/gantt-swarm-tracker)
at commit `d917f2aa34373c1d74b1219d4ec08b06899551a5` (2026-11-24), MIT licensed (see `LICENSE`).
It replaces the stock swarm-tracker dashboard with the Gantt timeline, Sound Studio and progress recorder.

| file | origin |
|---|---|
| `bin/serve.mjs` | gantt-swarm-tracker, unchanged |
| `bin/recorder.mjs` | gantt-swarm-tracker, unchanged |
| `bin/track.mjs` | gantt-swarm-tracker, unchanged |
| `dashboard/index.html` | gantt-swarm-tracker, unchanged |
| `dashboard/sound-studio.js` | gantt-swarm-tracker, unchanged |
| `LICENSE` | gantt-swarm-tracker, unchanged |
| `PROTOCOL.md` | gantt-swarm-tracker, unchanged |
| `dashboard/server.mjs` | local shim: runs `bin/serve.mjs` with the old env defaults |

Unchanged entry points: `tools/swarm-tracker/dashboard/server.mjs` (same `TRACKER_ROOT` / `TRACKER_PORT` / `TRACKER_HOST` env as before, plus
optional `TRACKER_CODE_DIRS` and `TRACKER_ALLOW`). `track.mjs` keeps the old
`track.mjs <id> <state> [pct] "<msg>"` and `--check` forms and adds `--root`, `--init` and `--phase`.
One difference: a lone number after the state (`track.mjs a progress 40`) is now read as the percentage, not the message.

Not carried over from the stock dashboard: the token-cost panel (`.tracker/tokens.json` is still written by
`tokens.mjs`, but not shown), extra galleries from `.tracker/media.json`, and WAV waveform previews (`/api/wav-peaks`).
`/files/` serves only `out/` and `dist/`.

To update: copy `bin/serve.mjs`, `bin/recorder.mjs`, `bin/track.mjs`, `dashboard/index.html`,
`dashboard/sound-studio.js`, `LICENSE` and `PROTOCOL.md` from a newer gantt-swarm-tracker checkout and update the commit above.
Do not edit the vendored files here; change them upstream.
