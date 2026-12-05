# Vendored: gantt-swarm-tracker

These files are a vendored copy of [gantt-swarm-tracker](https://github.com/bsommers/gantt-swarm-tracker)
at commit `f1d488f6e59a4e2e3eb4ac35179130ca496256f4` (2026-12-04), MIT licensed (see `LICENSE`).
It replaces the stock swarm-tracker dashboard with the Gantt timeline, Sound Studio and progress recorder.

| file | origin |
|---|---|
| `bin/serve.mjs` | gantt-swarm-tracker, unchanged |
| `bin/recorder.mjs` | gantt-swarm-tracker, unchanged |
| `bin/track.mjs` | gantt-swarm-tracker, unchanged |
| `dashboard/index.html` | gantt-swarm-tracker, unchanged |
| `dashboard/sound-studio.js` | gantt-swarm-tracker, unchanged |
| `dashboard/composer.mjs` | gantt-swarm-tracker, unchanged |
| `dashboard/handbook.js` | gantt-swarm-tracker, unchanged |
| `dashboard/session-tree-panel.js` | gantt-swarm-tracker, unchanged |
| `bin/song.mjs` | gantt-swarm-tracker, unchanged |
| `bin/claude-tokens.mjs` | gantt-swarm-tracker, unchanged |
| `lib/claude-usage.mjs` | gantt-swarm-tracker, unchanged |
| `lib/pricing.mjs` | gantt-swarm-tracker, unchanged |
| `lib/song-data.mjs` | gantt-swarm-tracker, unchanged |
| `lib/synth.mjs` | gantt-swarm-tracker, unchanged |
| `LICENSE` | gantt-swarm-tracker, unchanged |
| `PROTOCOL.md` | gantt-swarm-tracker, unchanged |
| `dashboard/server.mjs` | local shim: runs `bin/serve.mjs` with the old env defaults |

Unchanged entry points: `tools/swarm-tracker/dashboard/server.mjs` (same `TRACKER_ROOT` / `TRACKER_PORT` / `TRACKER_HOST` env as before, plus
optional `TRACKER_CODE_DIRS` and `TRACKER_ALLOW`). `track.mjs` keeps the old
`track.mjs <id> <state> [pct] "<msg>"` and `--check` forms and adds `--root`, `--init` and `--phase`.
One difference: a lone number after the state (`track.mjs a progress 40`) is now read as the percentage, not the message.

The old dashboard's extras are carried over: `.tracker/tokens.json` (written by `tokens.mjs`) feeds the token panel
and `/api/tokens`, `.tracker/media.json` adds gallery and media roots (`/api/media`), and WAVs get waveform previews
(`/api/wav-peaks`). `/files/` serves `out/`, `dist/` and the `media.json` directories, also when `out/` or `dist/` is a symlink.

To update: copy `bin/{serve,recorder,track,song,claude-tokens}.mjs`, `lib/*.mjs`,
`dashboard/{index.html,sound-studio.js,composer.mjs,handbook.js,session-tree-panel.js}`, `LICENSE` and `PROTOCOL.md` from a newer gantt-swarm-tracker checkout and update the commit above.
Do not edit the vendored files here; change them upstream.
