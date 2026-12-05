#!/usr/bin/env node
// gantt-song — render a project's agent-activity history into a deterministic 16-bit stereo WAV.
//   gantt-song [--root <dir>] [--minutes N] [--from <iso>] [--to <iso>] [--seed <s>]
//              [--preset <name|episode>] [--out <file.wav>] [--mp3] [--ogg] [--json]
import { promises as fsp, realpathSync } from 'node:fs';
import { join, resolve, dirname, basename } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { compose, normalizeTimeline, resolveConfig, noteStats } from '../dashboard/composer.mjs';
import { renderSong, softLimit, encodeWav16, analyzeWav } from '../lib/synth.mjs';
import { loadSongTimeline } from '../lib/song-data.mjs';

const execFileAsync = promisify(execFile);
const MAX_MINUTES = 15;

function usage(code = 0) {
  (code ? console.error : console.log)(`gantt-song - render agent activity into a song (16-bit stereo WAV)

Usage:
  gantt-song [--root <dir>] [--minutes N] [--from <iso>] [--to <iso>] [--seed <s>]
             [--preset <name|episode>] [--out <file.wav>] [--mp3] [--ogg] [--json]

Options:
  --root <dir>      Project root containing .tracker/ (env TRACKER_ROOT, default cwd)
  --minutes N       Fit the selected history into N minutes (default 4, max ${MAX_MINUTES})
  --from/--to <iso> Limit the history window (default: whole history)
  --seed <s>        PRNG seed (default 1). Same inputs + seed -> identical bytes
  --preset <name>   Sound Studio preset name (built-in or .tracker/sound-presets.json) or episode id
  --out <file>      Output WAV (default out/songs/<project>-session-<timestamp>.wav)
  --kind <k>        Label stored in the JSON sidecar (default session)
  --mp3 / --ogg     Also encode via ffmpeg when it is on PATH (skipped with a warning otherwise)
  --json            Print a JSON report (duration, peak/RMS, note counts per voice)`);
  process.exit(code);
}

export function parseArgs(argv) {
  const o = { root: null, minutes: 4, from: null, to: null, seed: '1', preset: null, out: null, mp3: false, ogg: false, json: false, kind: 'session' };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const val = () => (i + 1 < argv.length ? argv[++i] : usage(2));
    const eq = a.indexOf('=');
    const key = a.startsWith('--') && eq > 0 ? a.slice(0, eq) : a;
    const inline = a.startsWith('--') && eq > 0 ? a.slice(eq + 1) : null;
    const v = () => (inline != null ? inline : val());
    switch (key) {
      case '--root': o.root = v(); break;
      case '--minutes': o.minutes = Number(v()); break;
      case '--from': o.from = v(); break;
      case '--to': o.to = v(); break;
      case '--seed': o.seed = String(v()); break;
      case '--preset': o.preset = v(); break;
      case '--out': o.out = v(); break;
      case '--kind': o.kind = String(v()).replace(/[^\w.-]/g, '_').slice(0, 32); break;
      case '--mp3': o.mp3 = true; break;
      case '--ogg': o.ogg = true; break;
      case '--json': o.json = true; break;
      case '--help': case '-h': usage(0); break;
      default: console.error('unknown argument: ' + a); usage(2);
    }
  }
  if (!(o.minutes > 0) || o.minutes > MAX_MINUTES) { console.error(`--minutes must be in (0, ${MAX_MINUTES}]`); process.exit(2); }
  for (const k of ['from', 'to']) if (o[k] != null && Number.isNaN(Date.parse(o[k]))) { console.error(`--${k} must be an ISO timestamp`); process.exit(2); }
  return o;
}

const slugify = v => String(v || '').toLowerCase().normalize('NFKD').replace(/[^\w\s-]/g, ' ').trim().replace(/[\s_-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 48) || 'project';

/** Pure-ish render: returns { wav (Buffer), notes, stats, from, to, cfg, analysis }. */
export async function renderProjectSong({ root, minutes = 4, from = null, to = null, seed = '1', preset = null, sampleRate = 44100 }) {
  const data = await loadSongTimeline(root);
  const T = normalizeTimeline(data.timeline);
  let a = from ? Date.parse(from) : T.from, b = to ? Date.parse(to) : T.to;
  if (!Number.isFinite(a) || !Number.isFinite(b)) throw new Error('no tracker history to render (.tracker/events, token-timeline.jsonl)');
  if (b <= a) b = a + 60000;
  b += 1; // include the final event
  const durSec = minutes * 60;
  const speed = (b - a) / durSec;
  const savedCfg = preset ? preset : (data.userPresets[0]?.config || null);
  const cfg = resolveConfig(savedCfg, data.userPresets);
  const notes = compose(T, cfg, { from: a, to: b, seed, speed });
  const { L, R, sampleRate: sr } = renderSong(notes, { sampleRate, duration: durSec, mix: cfg.mix, tailSec: 3 });
  softLimit(L, R);
  const wav = encodeWav16(L, R, sr);
  return { wav, notes, stats: noteStats(notes), from: new Date(a).toISOString(), to: new Date(b - 1).toISOString(), cfg, project: data.project, presetName: typeof preset === 'string' ? preset : (data.userPresets[0]?.name || cfg.episode), analysis: analyzeWav(wav) };
}

async function hasFfmpeg() {
  try { await execFileAsync('ffmpeg', ['-version'], { timeout: 5000 }); return true; } catch { return false; }
}

let isMain = false;
try { isMain = !!process.argv[1] && realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url)); } catch { isMain = false; }

if (isMain) {
  const o = parseArgs(process.argv.slice(2));
  const root = resolve(o.root || process.env.TRACKER_ROOT || process.cwd());
  let r;
  try {
    r = await renderProjectSong({ root, minutes: o.minutes, from: o.from, to: o.to, seed: o.seed, preset: o.preset });
  } catch (e) { console.error('gantt-song:', e?.message || e); process.exit(1); }
  const stamp = new Date().toISOString().replace(/[-:]/g, '').replace(/\.\d+Z$/, 'Z');
  const out = resolve(o.out || join(root, 'out', 'songs', `${slugify(r.project)}-${o.kind}-${stamp}.wav`));
  await fsp.mkdir(dirname(out), { recursive: true });
  const tmp = out + '.tmp.' + process.pid;
  await fsp.writeFile(tmp, r.wav);
  await fsp.rename(tmp, out);
  const files = [out];
  const enc = [];
  if (o.mp3) enc.push(['.mp3', ['-codec:a', 'libmp3lame', '-q:a', '2']]);
  if (o.ogg) enc.push(['.ogg', ['-codec:a', 'libvorbis', '-q:a', '5']]);
  if (enc.length) {
    if (await hasFfmpeg()) {
      for (const [ext, args] of enc) {
        const dst = out.replace(/\.wav$/i, '') + ext;
        try {
          await execFileAsync('ffmpeg', ['-y', '-loglevel', 'error', '-i', out, ...args, dst], { timeout: 300000 });
          files.push(dst);
        } catch (e) { console.error(`gantt-song: ffmpeg ${ext} failed: ${e?.message || e}`); }
      }
    } else console.error('gantt-song: ffmpeg not found on PATH; skipped ' + enc.map(e => e[0]).join(', '));
  }
  const meta = { project: r.project, from: r.from, to: r.to, preset: r.presetName, kind: o.kind, minutes: o.minutes, seed: o.seed, files: files.map(f => basename(f)), notes: r.stats.total, durationSec: +r.analysis.durationSec.toFixed(2) };
  await fsp.writeFile(out.replace(/\.wav$/i, '') + '.json', JSON.stringify(meta, null, 2) + '\n');
  const report = { files, durationSec: +r.analysis.durationSec.toFixed(3), peakDb: r.analysis.peakDb, rmsDb: r.analysis.rmsDb, sampleRate: r.analysis.sampleRate, notes: r.stats, window: { from: r.from, to: r.to }, preset: r.presetName, scale: r.cfg.scale, root: r.cfg.root, episode: r.cfg.episode };
  if (o.json) console.log(JSON.stringify(report, null, 2));
  else {
    console.log(`wrote ${files.join(', ')}`);
    console.log(`duration ${report.durationSec}s  peak ${report.peakDb} dBFS  rms ${report.rmsDb} dBFS  notes ${r.stats.total}`);
    console.log('voices ' + Object.entries(r.stats.byVoice).map(([k, v]) => `${k}=${v}`).join(' '));
  }
}
