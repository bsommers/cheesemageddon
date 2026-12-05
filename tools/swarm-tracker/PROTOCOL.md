# Gantt Swarm Tracker Protocol

`gantt-swarm-tracker` is file-backed under `.tracker/` in the target repository root, with build/media outputs in `out/` and `dist/`.

## Directory Layout

```text
<repo-root>/
├── .tracker/
│   ├── plan.json                  # Project metadata, phases, and planned agents
│   ├── events/<agentId>.jsonl     # Append-only JSONL agent lifecycle events
│   ├── checks/<name>.json         # Latest verification check status per check
│   ├── tokens/<agentId>.json      # Per-agent token totals (manual, collector, or gantt-track --tokens)
│   ├── token-timeline.jsonl       # One line per model API message (drives rates + music)
│   ├── agents.map.json            # {agentId: transcriptPath} for Claude Code transcripts (local only)
│   ├── pricing.json               # Optional price overrides
│   ├── tokens.json                # Legacy aggregate token file (older tokens.mjs); optional
│   ├── media.json                 # Extra media directories for galleries / audio / video; optional
│   ├── sound-presets.json         # Saved Sound Studio presets
│   ├── loc-history.json           # Periodic LOC/file count samples
│   └── recording-snapshots.jsonl  # State snapshots captured on each state hash change
├── out/
│   ├── shots/                     # Screenshots displayed in Visual QA gallery
│   ├── previews/                  # Preview images displayed in Visual QA gallery
│   ├── songs/                     # Live recordings (.webm/.ogg) and renders (.wav/.mp3/.ogg) + .json sidecars
│   ├── music/, sfx/               # Audio shown in the Media panel (WAVs get waveform previews)
│   ├── videos/                    # MP4/WebM shown in the Media panel
│   └── recording/
│       ├── frames/frame_00001.png # Headless Chrome timelapse frames
│       ├── status.json            # Recorder active status & frame count
│       └── progress-replay.mp4    # Encoded H.264 timelapse video
└── dist/                          # Packaged release artifacts exposed in dashboard
```

## `.tracker/plan.json`

```json
{
  "project": "My Project",
  "tagline": "Parallel multi-agent swarm execution tracker",
  "startedAt": "2026-01-01T00:00:00.000Z",
  "appUrl": "http://127.0.0.1:3000",
  "appLabel": "OPEN WEB APP",
  "targets": [["core", "Core"], ["web", "Web"], ["security", "Security"]],
  "phases": [
    { "id": "plan", "name": "Planning", "status": "done", "startedAt": "...", "endedAt": "..." },
    { "id": "build", "name": "Build", "status": "active", "startedAt": "..." }
  ],
  "agents": [
    {
      "id": "architect",
      "name": "System Architect",
      "role": "tooling",
      "model": "opus",
      "phase": "plan",
      "wave": 1,
      "desc": "Define module contracts",
      "owns": ["src"]
    }
  ]
}
```

- `appUrl` / `appLabel` (optional): When `appUrl` is set (`http://`, `https://`, or `/`), the dashboard renders an external launch button in the header.
- `model` (optional): Supports Gemini (`pro`, `flash`, `flash_lite`) and Claude (`opus`, `sonnet`, `haiku`, `fable`) badges, or custom model names.
- `targets` (optional): Columns for the Target Matrix (`build-*`, `test-*`, `smoke-*` checks).

## `.tracker/events/<agentId>.jsonl`

One JSON object per line:

```json
{"t":"2026-01-01T00:00:05.000Z","agent":"architect","state":"start","pct":0,"msg":"Designing schema"}
{"t":"2026-01-01T00:00:15.000Z","agent":"architect","state":"progress","pct":60,"msg":"Drafting API"}
{"t":"2026-01-01T00:00:30.000Z","agent":"architect","state":"done","pct":100,"msg":"Complete"}
```

Valid `state` values: `start`, `progress`, `done`, `blocked`, `failed`, `note`.

## `.tracker/checks/<name>.json`

```json
{"name":"build-core","status":"pass","detail":"0 errors","t":"2026-01-01T00:01:00.000Z"}
```

Valid `status` values: `pass`, `fail`, `running`, `skip`.

## `.tracker/tokens/<agentId>.json`

```json
{"agent":"T1","input":88352,"cacheWrite":88324,"cacheRead":835761,"output":34967,"turns":14,
 "contextUsed":88326,"contextPeak":88326,"model":"claude-sonnet-5-5",
 "firstT":"2026-12-04T04:08:53.207Z","lastT":"2026-12-04T04:13:11.578Z",
 "cacheWrite5m":88324,"cacheWrite1h":0}
```

- `input` **includes** `cacheWrite` (cache-creation tokens). Uncached input = `input - cacheWrite`.
- Cost = `(input - cacheWrite) × in + cacheWrite × in × mult + cacheRead × cacheRead price + output × out` per 1M tokens, where `mult` is 2.0 (1-hour TTL, default), 1.25 (`TRACKER_CACHE_TTL=5m`), `TRACKER_CACHE_WRITE_MULT`, or `cacheWriteMultiplier` from `pricing.json`. Optional `cacheWrite5m` / `cacheWrite1h` split the writes by TTL and are priced at ×1.25 / ×2.0 exactly.
- `contextUsed` / `contextPeak` = `in + cacheWrite + cacheRead` of the last / largest message. Context windows: 1,000,000 for Claude 5-family and opus/sonnet 4.6+, 200,000 for haiku-4-5 and older, 128,000 for gpt-oss.
- Files whose id is not a plan agent (e.g. `sub-a1b2c3d4`) still count in the totals.

## `.tracker/tokens.json` (legacy, optional)

The aggregate file written by the older per-repo `tools/swarm-tracker/bin/tokens.mjs`:

```json
{"updatedAt":"2026-11-01T10:00:00.000Z","estimate":true,
 "agents":{"engine":{"input":1000,"output":5000,"cacheRead":200000,"cacheWrite":30000,"model":"claude-sonnet-4-6","turns":12,"cost":0.5}},
 "byTier":{},"total":{"tokens":236000,"cost":0.5}}
```

- Here `input` **excludes** cache writes; the server adds `cacheWrite` to it to match the `tokens/<id>.json` convention.
- Each agent is priced with the current pricing table (the file's own `cost` is kept only as `legacy.reportedTotal`).
- A `tokens/<id>.json` file for the same id wins over the entry here. Ids that are not plan agents still count in the totals.

## `.tracker/media.json` (optional)

```json
{"shots":["docs/screens"],"chars":["assets/models"],"textures":["assets/textures"],
 "videos":["assets/video"],"audio":["assets/sfx"]}
```

- Each value is a list of directories relative to the repo root. Entries that are absolute, contain `..`, or have a segment starting with `.` (`.git`, `.tracker`) are ignored.
- `shots` / `chars` / `textures` add images to the gallery as kinds `shot` / `char` / `tex`; `textures` keeps only base-colour maps (`*_color`, `*_diff`, `*_albedo`, `*_basecolor`).
- `videos` (`.mp4 .webm .mov .ogv .m4v`) and `audio` (`.wav .mp3 .ogg .oga .flac .m4a`) feed the Media panel. `out/music`, `out/sfx` and `out/videos` are always scanned.
- The gallery keeps the newest 300 images per kind. `out` or `dist` listed here are scanned top-level only; other directories up to 6 levels deep. `recording/` and build directories are skipped.
- Every listed directory becomes an extra confined root for `/files/` and `/api/wav-peaks`.

## `.tracker/token-timeline.jsonl`

One line per API message, sorted by time:

```json
{"t":"2026-12-04T04:04:13.614Z","in":2,"cacheWrite":28904,"cacheRead":22545,"out":266,"model":"claude-sonnet-5-5","agent":"ORCH"}
```

Used for the live in/out tokens-per-minute KPIs (1 and 5 minutes, 30-minute sparkline), per-agent output rates, and the composer.

## `.tracker/agents.map.json`

```json
{"T1": "/path/to/session/tasks/a85748b1699278166.output", "ORCH": "~/.claude/projects/<proj>/<session>.jsonl"}
```

Maps agent ids to Claude Code JSONL transcripts (absolute or relative to the repo root). The server reads these directly (usage fields only) when no `tokens/<id>.json` exists; `gantt-claude-tokens` turns them into `tokens/*.json` + `token-timeline.jsonl`. Keep it out of version control (paths are machine-local).

## `.tracker/pricing.json` (optional)

```json
{"asOf":"2026-11-03","cacheWriteMultiplier":2.0,
 "models":{"sonnet-5-5":{"in":2,"cacheRead":0.10,"out":10},"claude-opus-5-5":{"in":4,"cache":0.20,"out":20}}}
```

Keys may be a full model id, a version key (`opus-4-6`), a family (`haiku`) or a non-Claude tier (`pro`, `flash`, `flash_lite`, `gpt_oss`). Prices are USD per 1M tokens.

## Songs (`out/songs/`)

- Live recordings: `<project>-live-<session>.webm|.ogg`, uploaded by the dashboard every 5 minutes, on stop, and on page hide. The same session token overwrites its file.
- Renders: `<project>-<session|phaseId|final>-<YYYYMMDDTHHMMSSZ>.wav` (+ `.mp3`/`.ogg` with `--mp3`/`--ogg`).
- Sidecar `<same-name>.json`: `{"project","from","to","preset","kind":"live"|"session"|<phaseId>|"final", ...}`.
- Played back through the confined `/files/out/songs/...` route.

## HTTP & SSE API

| Method & Path | Description |
| --- | --- |
| `GET /` | Live HTML dashboard |
| `GET /healthz` | Plaintext `ok` healthcheck |
| `GET /api/state` | Current aggregated JSON state snapshot |
| `GET /api/stream` | Server-Sent Events (`event: state`) live stream |
| `GET /api/agent/:id` | Full event log (up to 2000 events) for an agent |
| `GET /api/recording/status` | Frame count, snapshot count, recording flag, MP4 metadata |
| `POST /api/recording/render` | Renders `out/recording/frames/frame_%05d.png` into `progress-replay.mp4` via `ffmpeg` |
| `GET /api/recording/snapshots` | Historical state snapshots (up to last 400) for time-travel scrubbing |
| `GET /files/<relpath>` | Byte-range (`206 Partial Content`, including suffix ranges `bytes=-N`) file server confined to `out/`, `dist/` and `.tracker/media.json` directories. Each root's realpath is resolved and the file's realpath must stay inside it: symlinked roots are served, `..`, absolute paths and symlinks out of a root get `403` |
| `GET /api/tokens` | Token summary: `{available, totals, rates, pricing, legacy, byModel, byTask, byPhase, byRole}`. `legacy` describes `.tracker/tokens.json` when present (`file`, `updatedAt`, `agents`, `used`, `reportedTotal`) |
| `GET /api/media` | `{dirs, images, audio, videos, counts}`. Images carry `kind` (`shot`, `preview`, `char`, `tex`); audio items carry `kind` (`music`, `sfx`, `audio`), `duration` (WAV only) and `waveform` |
| `GET /api/wav-peaks?f=<relpath>&n=<buckets>` | Waveform peaks for a WAV under a confined root: `{duration, rate, channels, bits, peaks[n]}` with peaks in 0..1; `n` is clamped to 8..512 (default 96). `403` outside the roots or for non-`.wav` names, `404` missing, `413` over 64 MB, `422` not a PCM/float WAV |
| `GET /composer.mjs` | Isomorphic composer module used by the Sound Studio |
| `GET /api/token-timeline?since=<iso>&limit=<n>` | Token-timeline records with `t > since` (oldest first), `limit` 1..5000 (default 1000); `400` on a bad `since` or `limit`. Returns `{records, count, total, truncated, next}` |
| `GET /api/songs` | Lists `out/songs` audio files with sidecar metadata and render status |
| `POST /api/songs` | Upload a live recording. `Content-Type` must be `audio/webm` or `audio/ogg` (else `415`), body ≤ 50 MB (else `413`). Query: `session` (`[a-z0-9]{6,32}`, optional), `from`, `to`, `preset`. The filename is always server-generated |
| `POST /api/songs/render` | Starts an offline render (`{"minutes":4,"preset":"…"}` optional). `202` when started; `429` with `busy` (one render at a time; the request is queued) or `debounced` + `retryAfterMs` |

POST routes reject cross-site `Origin` / `Sec-Fetch-Site: cross-site` with `403`.
