#!/usr/bin/env node
// Gantt Swarm Tracker — zero-dependency live dashboard server.
import http from 'node:http';
import { promises as fsp, createReadStream, realpathSync } from 'node:fs';
import { join, dirname, resolve, relative, sep, extname } from 'node:path';
import { homedir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { resolveModel, estimateCost, cacheWriteMultFromEnv, PRICING_AS_OF, PRICING_NOTE } from '../lib/pricing.mjs';
import { parseTranscriptUsage, summarize, readAgentMap, createCollector } from '../lib/claude-usage.mjs';

const execFileAsync = promisify(execFile);
const HERE = dirname(fileURLToPath(import.meta.url));
const DEFAULT_DASHBOARD_DIR = resolve(HERE, '..', 'dashboard');
const DEFAULT_CODE_DIRS = ['src', 'lib', 'app', 'web', 'android', 'ios', 'cmd', 'pkg', 'docs', 'scripts', 'test', 'tests', 'tracker'];
const SKIP_DIRS = new Set(['node_modules', 'build', '.gradle', 'dist', 'out', '.tracker', '.git', '.idea', '.next', 'target', '__pycache__']);
const TEXT_EXT = new Set([
  '.kt', '.kts', '.xml', '.js', '.mjs', '.cjs', '.ts', '.tsx', '.jsx', '.json',
  '.html', '.css', '.scss', '.md', '.sh', '.py', '.gradle', '.properties', '.pro',
  '.txt', '.yml', '.yaml', '.toml', '.svg', '.rs', '.go', '.java', '.rb', '.php',
  '.c', '.h', '.cpp', '.hpp', '.sql', '.vue', '.svelte',
]);
const MAX_LOC_BYTES = 4 * 1024 * 1024;

const MIME = {
  '.png': 'image/png', '.gif': 'image/gif', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg',
  '.webp': 'image/webp', '.json': 'application/json', '.txt': 'text/plain; charset=utf-8',
  '.html': 'text/html; charset=utf-8', '.js': 'application/javascript; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8', '.svg': 'image/svg+xml',
  '.zip': 'application/zip', '.apk': 'application/vnd.android.package-archive',
  '.gz': 'application/gzip', '.mp4': 'video/mp4', '.webm': 'video/webm',
  '.wav': 'audio/wav', '.mp3': 'audio/mpeg', '.ogg': 'audio/ogg', '.oga': 'audio/ogg',
  '.flac': 'audio/flac', '.m4a': 'audio/mp4', '.mov': 'video/quicktime', '.ogv': 'video/ogg', '.m4v': 'video/mp4',
};
const SONG_EXT = new Set(['.wav', '.mp3', '.ogg', '.webm']);
const MAX_SONG_UPLOAD = 50 * 1024 * 1024;
const MAX_WAV_PEAK_BYTES = 64 * 1024 * 1024;
const SONG_BIN = resolve(HERE, 'song.mjs');
const slugify = v => String(v || '').toLowerCase().normalize('NFKD').replace(/[^\w\s-]/g, ' ').trim().replace(/[\s_-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 48) || 'project';
const stamp = (d = new Date()) => d.toISOString().replace(/[-:]/g, '').replace(/\.\d+Z$/, 'Z');

const log = (...a) => console.log(new Date().toISOString(), ...a);
async function readText(p) { try { return await fsp.readFile(p, 'utf8'); } catch { return null; } }
async function readJSON(p) {
  const s = await readText(p);
  if (!s || !s.trim()) return null;
  try { return JSON.parse(s); } catch { return null; }
}
async function listDir(p) { try { return await fsp.readdir(p, { withFileTypes: true }); } catch { return []; } }
const str = (v, d = '') => (typeof v === 'string' ? v : v == null ? d : String(v));
const isoOk = s => typeof s === 'string' && !Number.isNaN(Date.parse(s));

// RIFF/WAVE header walk. Returns {tag, ch, rate, bits, dataOff, dataLen, declaredLen} or null.
// dataLen is clipped to the bytes actually present in buf.
export function parseWav(buf) {
  if (!buf || buf.length < 44 || buf.toString('latin1', 0, 4) !== 'RIFF' || buf.toString('latin1', 8, 12) !== 'WAVE') return null;
  let off = 12, fmt = null;
  while (off + 8 <= buf.length) {
    const id = buf.toString('latin1', off, off + 4);
    const len = buf.readUInt32LE(off + 4);
    const body = off + 8;
    if (id === 'fmt ' && body + 16 <= buf.length) {
      fmt = { tag: buf.readUInt16LE(body), ch: buf.readUInt16LE(body + 2), rate: buf.readUInt32LE(body + 4), bits: buf.readUInt16LE(body + 14) };
      if (fmt.tag === 0xFFFE && body + 26 <= buf.length) fmt.tag = buf.readUInt16LE(body + 24); // WAVE_FORMAT_EXTENSIBLE sub-format
    } else if (id === 'data' && fmt) {
      if (!fmt.ch || !fmt.rate || ![8, 16, 24, 32].includes(fmt.bits)) return null;
      return { ...fmt, dataOff: body, dataLen: Math.max(0, Math.min(len, buf.length - body)), declaredLen: len };
    }
    off = body + len + (len & 1);
  }
  return null;
}
export function wavDuration(w) { return w && w.rate && w.ch && w.bits ? w.dataLen / (w.rate * w.ch * (w.bits / 8)) : 0; }
// Peak envelope with n buckets in 0..1 (1/255 steps); samples at most 64 frames per bucket, all channels.
export function computePeaks(buf, n) {
  const w = parseWav(buf); if (!w) return null;
  const bps = w.bits / 8, frame = bps * w.ch, frames = Math.floor(w.dataLen / frame);
  const rd = o => (w.tag === 3 && w.bits === 32 ? buf.readFloatLE(o)
    : w.bits === 16 ? buf.readInt16LE(o) / 32768
    : w.bits === 8 ? (buf[o] - 128) / 128
    : w.bits === 24 ? buf.readIntLE(o, 3) / 8388608
    : buf.readInt32LE(o) / 2147483648);
  const peaks = new Array(n).fill(0);
  const meta = { duration: +wavDuration(w).toFixed(3), rate: w.rate, channels: w.ch, bits: w.bits };
  if (!frames) return { ...meta, peaks };
  for (let i = 0; i < n; i++) {
    const a = Math.floor(i * frames / n), b = Math.max(a + 1, Math.floor((i + 1) * frames / n));
    const step = Math.max(1, Math.floor((b - a) / 64));
    let m = 0;
    for (let f = a; f < b && f < frames; f += step) {
      for (let c = 0; c < w.ch; c++) { const v = Math.abs(rd(w.dataOff + f * frame + c * bps)); if (v > m) m = v; }
    }
    peaks[i] = +(Math.round(Math.min(1, Number.isFinite(m) ? m : 0) * 255) / 255).toFixed(3);
  }
  return { ...meta, peaks };
}

export function createTrackerServer(options = {}) {
  const ROOT = resolve(options.root || process.env.TRACKER_ROOT || process.cwd());
  const PORT = options.port !== undefined && !Number.isNaN(Number(options.port))
    ? Number(options.port)
    : Number(process.env.TRACKER_PORT ?? 4780);
  const HOST = options.host || process.env.TRACKER_HOST || '127.0.0.1';
  const DASHBOARD_DIR = resolve(options.dashboardDir || DEFAULT_DASHBOARD_DIR);
  const TRK = join(ROOT, '.tracker');
  const rawCodeDirs = options.codeDirs ?? process.env.TRACKER_CODE_DIRS;
  const explicitCodeDirs = Boolean(rawCodeDirs && String(rawCodeDirs).trim());
  const CODE_DIRS = explicitCodeDirs
    ? String(rawCodeDirs).split(',').map(x => x.trim()).filter(Boolean)
    : DEFAULT_CODE_DIRS;

  let lastGoodPlan = null;
  async function loadPlan() {
    const p = await readJSON(join(TRK, 'plan.json'));
    if (p && typeof p === 'object') lastGoodPlan = p;
    return lastGoodPlan || {};
  }

  const eventCache = new Map();
  async function loadEvents() {
    const dir = join(TRK, 'events');
    const out = {};
    const seen = new Set();
    for (const d of await listDir(dir)) {
      if (!d.isFile() || !d.name.endsWith('.jsonl')) continue;
      const f = join(dir, d.name);
      seen.add(f);
      let st; try { st = await fsp.stat(f); } catch { continue; }
      const c = eventCache.get(f);
      let events;
      if (c && c.size === st.size && c.mtimeMs === st.mtimeMs) {
        events = c.events;
      } else {
        const txt = (await readText(f)) || '';
        events = [];
        for (const line of txt.split('\n')) {
          const l = line.trim();
          if (!l) continue;
          try {
            const e = JSON.parse(l);
            if (e && typeof e === 'object') events.push(e);
          } catch { /* truncated line */ }
        }
        eventCache.set(f, { size: st.size, mtimeMs: st.mtimeMs, events });
      }
      const fileId = d.name.replace(/\.jsonl$/, '');
      for (const e of events) {
        const id = str(e.agent || fileId);
        (out[id] ||= []).push({
          t: isoOk(e.t) ? e.t : null,
          agent: id,
          state: ['start', 'progress', 'done', 'blocked', 'failed', 'note'].includes(e.state) ? e.state : 'note',
          pct: typeof e.pct === 'number' && Number.isFinite(e.pct) ? Math.max(0, Math.min(100, e.pct)) : null,
          msg: str(e.msg).slice(0, 2000),
        });
      }
    }
    for (const k of eventCache.keys()) if (!seen.has(k)) eventCache.delete(k);
    for (const k in out) out[k].sort((a, b) => (Date.parse(a.t) || 0) - (Date.parse(b.t) || 0));
    return out;
  }

  async function loadChecks() {
    const dir = join(TRK, 'checks');
    const out = [];
    for (const d of await listDir(dir)) {
      if (!d.isFile() || !d.name.endsWith('.json')) continue;
      const c = await readJSON(join(dir, d.name));
      if (!c || typeof c !== 'object') continue;
      const name = str(c.name || d.name.replace(/\.json$/, ''));
      out.push({
        name,
        status: ['pass', 'fail', 'running', 'skip'].includes(c.status) ? c.status : 'skip',
        detail: str(c.detail).slice(0, 1000),
        t: isoOk(c.t) ? c.t : null,
        group: (name.match(/^([a-z]+)-/) || [, 'other'])[1],
      });
    }
    out.sort((a, b) => a.name.localeCompare(b.name));
    return out;
  }

  async function walk(dir, rel, acc) {
    for (const d of await listDir(dir)) {
      if (d.name.startsWith('.') || SKIP_DIRS.has(d.name)) continue;
      const p = join(dir, d.name), r = rel ? rel + '/' + d.name : d.name;
      if (d.isDirectory()) await walk(p, r, acc);
      else if (d.isFile()) acc.push({ p, r });
    }
  }

  const locCache = new Map();
  async function countLines(p, st) {
    const c = locCache.get(p);
    if (c && c.mtimeMs === st.mtimeMs && c.size === st.size) return c.lines;
    let lines = 0;
    if (TEXT_EXT.has(extname(p).toLowerCase()) && st.size <= MAX_LOC_BYTES) {
      try {
        const buf = await fsp.readFile(p);
        for (let i = 0; i < buf.length; i++) if (buf[i] === 10) lines++;
        if (buf.length && buf[buf.length - 1] !== 10) lines++;
      } catch { lines = 0; }
    }
    locCache.set(p, { mtimeMs: st.mtimeMs, size: st.size, lines });
    return lines;
  }

  let scanCache = null, scanAt = 0, scanning = null;
  async function scanTree() {
    if (scanCache && Date.now() - scanAt < 4000) return scanCache;
    if (scanning) return scanning;
    scanning = (async () => {
      const acc = [];
      const activeDirs = [];
      for (const d of CODE_DIRS) {
        const dp = join(ROOT, d);
        let st; try { st = await fsp.stat(dp); } catch { st = null; }
        if (st && st.isDirectory()) {
          activeDirs.push(d);
          await walk(dp, d, acc);
        } else if (explicitCodeDirs) {
          activeDirs.push(d);
        }
      }
      const files = [];
      for (const f of acc) {
        let st; try { st = await fsp.stat(f.p); } catch { continue; }
        files.push({ path: f.r, mtime: st.mtimeMs, size: st.size, lines: await countLines(f.p, st) });
      }
      const top = [];
      for (const d of await listDir(ROOT)) {
        if (!d.isFile() || d.name.startsWith('.')) continue;
        const p = join(ROOT, d.name);
        let st; try { st = await fsp.stat(p); } catch { continue; }
        top.push({ path: d.name, mtime: st.mtimeMs, size: st.size, lines: await countLines(p, st) });
      }
      const byDir = {};
      for (const d of activeDirs) byDir[d] = { files: 0, loc: 0 };
      let loc = 0;
      for (const f of files) {
        loc += f.lines;
        const k = f.path.split('/')[0];
        if (byDir[k]) { byDir[k].files++; byDir[k].loc += f.lines; }
      }
      scanCache = { files, top, totals: { files: files.length, loc, byDir } };
      scanAt = Date.now();
      scanning = null;
      return scanCache;
    })().catch(e => {
      scanning = null;
      log('scan', e);
      return scanCache || { files: [], top: [], totals: { files: 0, loc: 0, byDir: {} } };
    });
    return scanning;
  }

  function ownedLoc(owns, scan) {
    if (!Array.isArray(owns)) return { loc: 0, files: 0 };
    let loc = 0, files = 0;
    const all = scan.files.concat(scan.top);
    const seen = new Set();
    for (const o of owns) {
      const own = str(o).replace(/^\.\//, '').replace(/\*\*$/, '').replace(/\*$/, '');
      if (!own) continue;
      for (const f of all) {
        if (seen.has(f.path)) continue;
        if (own.endsWith('/') ? f.path.startsWith(own) : (f.path === own || f.path.startsWith(own + '/'))) {
          seen.add(f.path); loc += f.lines; files++;
        }
      }
    }
    return { loc, files };
  }

  const HIST_FILE = join(TRK, 'loc-history.json');
  let history = [];
  async function loadHistory() {
    const h = await readJSON(HIST_FILE);
    if (Array.isArray(h)) history = h.filter(x => x && typeof x.t === 'number' && typeof x.loc === 'number');
  }
  async function sampleHistory() {
    try {
      const s = await scanTree();
      const last = history[history.length - 1];
      const pt = { t: Date.now(), loc: s.totals.loc, files: s.totals.files };
      if (last && history.length >= 2 && history[history.length - 2].loc === last.loc && last.loc === pt.loc && last.files === pt.files) {
        history[history.length - 1] = pt;
      } else {
        history.push(pt);
      }
      if (history.length > 5000) history = history.filter((_, i) => i % 2 === 0 || i > history.length - 500);
      try {
        await fsp.mkdir(TRK, { recursive: true });
        const tmp = HIST_FILE + '.tmp' + process.pid;
        await fsp.writeFile(tmp, JSON.stringify(history));
        await fsp.rename(tmp, HIST_FILE);
      } catch { /* ignore */ }
    } catch (e) { log('history', e); }
  }

  // ---- Media: images, videos and audio (.tracker/media.json adds extra confined roots) ----
  // {"shots":["docs/screens"],"chars":["assets/models"],"textures":["assets/textures"],
  //  "videos":["assets/video"],"audio":["assets/sfx"]}  (dirs relative to ROOT; "out"/"dist" are scanned top-level only)
  const MEDIA_FILE = join(TRK, 'media.json');
  const MEDIA_KEYS = [['shots', 'shot'], ['chars', 'char'], ['textures', 'tex'], ['videos', 'video'], ['audio', 'audio']];
  const IMG_RE = /\.(png|gif|jpe?g|webp|svg)$/i;
  const VIDEO_RE = /\.(mp4|webm|mov|ogv|m4v)$/i;
  const AUDIO_RE = /\.(wav|mp3|ogg|oga|flac|m4a)$/i;
  const MAX_MEDIA_DEPTH = 6;
  const MAX_GALLERY_PER_KIND = 300;
  let mediaCfgCache = { mtimeMs: -2, cfg: { dirs: [] } };
  // A media dir must be a plain relative path inside ROOT: no absolute paths, no "..", no dot-dirs (.git, .tracker).
  function safeMediaDir(d) {
    if (typeof d !== 'string') return null;
    const s = d.trim().replace(/\\/g, '/').replace(/^\.\/+/, '').replace(/\/+$/, '');
    if (!s || s.length > 200 || s.includes('\0') || s.startsWith('/') || /^[a-z]:/i.test(s)) return null;
    const parts = s.split('/');
    if (parts.some(p => !p || p === '.' || p === '..' || p.startsWith('.'))) return null;
    const abs = resolve(ROOT, s);
    if (!abs.startsWith(ROOT + sep)) return null;
    return parts.join('/');
  }
  async function loadMediaCfg() {
    let st; try { st = await fsp.stat(MEDIA_FILE); } catch { st = null; }
    const m = st ? st.mtimeMs : -1;
    if (m === mediaCfgCache.mtimeMs) return mediaCfgCache.cfg;
    const raw = st && st.size <= 65536 ? await readJSON(MEDIA_FILE) : null;
    const cfg = { dirs: [] };
    for (const [k] of MEDIA_KEYS) {
      const list = raw && typeof raw === 'object' && Array.isArray(raw[k]) ? raw[k] : [];
      cfg[k] = [...new Set(list.slice(0, 32).map(safeMediaDir).filter(Boolean))];
      for (const d of cfg[k]) if (!cfg.dirs.includes(d)) cfg.dirs.push(d);
    }
    mediaCfgCache = { mtimeMs: m, cfg };
    return cfg;
  }
  // Roots that /files and /api/wav-peaks may read from.
  async function fileRoots() {
    const cfg = await loadMediaCfg();
    return ['out', 'dist', ...cfg.dirs.filter(d => d !== 'out' && d !== 'dist')];
  }
  // Strict confinement: the request must name a path under one root (lexically), and the file's realpath
  // must stay inside that root's realpath (resolved once per request). A symlinked out/ or dist/ is fine;
  // a symlink inside a root that points outside it is not.
  async function resolveConfined(rel) {
    if (typeof rel !== 'string' || !rel || rel.includes('\0')) return { status: 403 };
    const abs = resolve(ROOT, rel);
    const roots = await fileRoots();
    const matches = roots.filter(b => abs.startsWith(join(ROOT, b) + sep)).sort((a, b) => b.length - a.length);
    if (!matches.length) return { status: 403 };
    let real;
    try { real = await fsp.realpath(abs); } catch { return { status: 404 }; }
    for (const b of matches) {
      let realRoot;
      try { realRoot = await fsp.realpath(join(ROOT, b)); } catch { continue; }
      if (real.startsWith(realRoot + sep)) {
        let st; try { st = await fsp.stat(real); } catch { return { status: 404 }; }
        if (!st.isFile()) return { status: 404 };
        return { status: 200, real, st, root: b };
      }
    }
    return { status: 403 };
  }

  async function walkMedia(base, re, kind, acc, maxDepth = MAX_MEDIA_DEPTH, limit = 2000) {
    const stack = [[base, 0]];
    while (stack.length && acc.length < limit) {
      const [dir, depth] = stack.pop();
      for (const d of await listDir(dir)) {
        if (d.name.startsWith('.')) continue;
        const p = join(dir, d.name);
        let st; try { st = await fsp.stat(p); } catch { continue; } // follows symlinks; /files re-checks confinement
        if (st.isDirectory()) { if (depth < maxDepth && !SKIP_DIRS.has(d.name) && d.name !== 'recording') stack.push([p, depth + 1]); }
        else if (st.isFile() && re.test(d.name) && st.size > 0) {
          acc.push({ kind, path: relative(ROOT, p).split(sep).join('/'), name: d.name, mtime: st.mtimeMs, size: st.size });
        }
      }
    }
  }
  const depthFor = d => (d === 'out' || d === 'dist' ? 0 : MAX_MEDIA_DEPTH);
  const dedupe = list => { const seen = new Set(); return list.filter(x => !seen.has(x.path) && seen.add(x.path)); };

  async function loadGallery() {
    const cfg = await loadMediaCfg();
    const acc = [];
    for (const [k, kind] of MEDIA_KEYS.slice(0, 3)) {
      for (const d of cfg[k]) {
        const part = [];
        await walkMedia(join(ROOT, d), IMG_RE, kind, part, depthFor(d));
        // textures: only the base colour maps, not normal/roughness/AO
        acc.push(...(kind === 'tex' ? part.filter(g => /_(color|diff|albedo|basecolor)\.(jpe?g|png|webp)$/i.test(g.name)) : part));
      }
    }
    await walkMedia(join(ROOT, 'out', 'previews'), IMG_RE, 'preview', acc);
    await walkMedia(join(ROOT, 'out', 'shots'), IMG_RE, 'shot', acc);
    acc.sort((a, b) => b.mtime - a.mtime);
    // Cap per kind (newest first) so a flood of screenshots cannot hide characters or textures.
    const perKind = new Map();
    return dedupe(acc).filter(g => { const n = (perKind.get(g.kind) || 0) + 1; perKind.set(g.kind, n); return n <= MAX_GALLERY_PER_KIND; });
  }

  // ---- WAV parsing + waveform peaks (PCM 8/16/24/32-bit and float32) ----
  const peakCache = new Map(); // abs -> {mtimeMs, size, dur, n, out}
  async function wavDurationOf(p, st) {
    let c = peakCache.get(p);
    if (c && c.mtimeMs === st.mtimeMs && c.size === st.size) return c.dur;
    let dur = 0;
    try {
      const fh = await fsp.open(p, 'r');
      try {
        const b = Buffer.alloc(Math.min(st.size, 8192));
        await fh.read(b, 0, b.length, 0);
        const w = parseWav(b);
        if (w) { w.dataLen = Math.max(0, Math.min(st.size - w.dataOff, w.declaredLen || Infinity)); dur = wavDuration(w); }
      } finally { await fh.close(); }
    } catch { dur = 0; }
    if (peakCache.size > 2000) peakCache.clear();
    peakCache.set(p, { mtimeMs: st.mtimeMs, size: st.size, dur, n: 0, out: null });
    return dur;
  }

  async function loadMedia(gallery) {
    const cfg = await loadMediaCfg();
    const audio = [], videos = [];
    for (const kind of ['music', 'sfx']) await walkMedia(join(ROOT, 'out', kind), AUDIO_RE, kind, audio);
    for (const d of cfg.audio) await walkMedia(join(ROOT, d), AUDIO_RE, 'audio', audio, depthFor(d));
    await walkMedia(join(ROOT, 'out', 'videos'), VIDEO_RE, 'video', videos);
    for (const d of cfg.videos) await walkMedia(join(ROOT, d), VIDEO_RE, 'video', videos, depthFor(d));
    const au = dedupe(audio).slice(0, 300);
    for (const a of au) {
      a.duration = /\.wav$/i.test(a.name) ? +(await wavDurationOf(join(ROOT, a.path), { mtimeMs: a.mtime, size: a.size })).toFixed(3) : null;
      a.waveform = /\.wav$/i.test(a.name);
    }
    au.sort((a, b) => (a.kind === b.kind ? a.name.localeCompare(b.name) : a.kind.localeCompare(b.kind)));
    const vids = dedupe(videos).sort((a, b) => b.mtime - a.mtime).slice(0, 120);
    const count = k => gallery.filter(g => g.kind === k).length;
    return {
      dirs: cfg.dirs,
      audio: au,
      videos: vids,
      counts: {
        images: gallery.length, shots: count('shot'), previews: count('preview'), chars: count('char'), textures: count('tex'),
        audio: au.length, music: au.filter(a => a.kind === 'music').length, sfx: au.filter(a => a.kind === 'sfx').length,
        videos: vids.length,
      },
    };
  }
  async function loadArtifacts() {
    const acc = [];
    const stack = [[join(ROOT, 'dist'), 0]];
    while (stack.length) {
      const [dir, depth] = stack.pop();
      for (const d of await listDir(dir)) {
        if (d.name.startsWith('.')) continue;
        const p = join(dir, d.name);
        let st; try { st = await fsp.stat(p); } catch { continue; }
        if (d.isDirectory()) {
          if (depth < 3) stack.push([p, depth + 1]);
        } else if (d.isFile()) {
          acc.push({ path: relative(ROOT, p).split(sep).join('/'), name: d.name, size: st.size, mtime: st.mtimeMs });
        }
      }
    }
    acc.sort((a, b) => b.mtime - a.mtime);
    return acc.slice(0, 100);
  }

  const BRAIN_DIR = resolve(options.brainDir || process.env.TRACKER_BRAIN_DIR || join(homedir(), '.gemini', 'antigravity-cli', 'brain'));
  // ---- Pricing (lib/pricing.mjs) with optional .tracker/pricing.json override ----
  const PRICING_FILE = join(TRK, 'pricing.json');
  let pricingCache = { mtimeMs: -1, data: null };
  async function loadPricingOverrides() {
    let st; try { st = await fsp.stat(PRICING_FILE); } catch { pricingCache = { mtimeMs: -1, data: null }; return null; }
    if (st.mtimeMs === pricingCache.mtimeMs) return pricingCache.data;
    const raw = st.size <= 262144 ? await readJSON(PRICING_FILE) : null;
    const data = raw && typeof raw === 'object' && !Array.isArray(raw) ? {
      models: raw.models && typeof raw.models === 'object' ? raw.models : {},
      cacheWriteMultiplier: raw.cacheWriteMultiplier ?? raw.cacheWriteMult,
      asOf: isoOk(raw.asOf) || /^\d{4}-\d{2}-\d{2}$/.test(str(raw.asOf)) ? str(raw.asOf) : null,
    } : null;
    pricingCache = { mtimeMs: st.mtimeMs, data };
    return data;
  }
  function pricingContext(ov) {
    return {
      overrides: ov,
      cacheWriteMult: cacheWriteMultFromEnv(process.env, ov?.cacheWriteMultiplier),
      asOf: ov?.asOf || PRICING_AS_OF,
      overridden: !!(ov && Object.keys(ov.models || {}).length),
    };
  }

  const transcriptCache = new Map();
  function resolveTranscriptPath(item, agentMap) {
    if (item?.transcript && typeof item.transcript === 'string') {
      return resolve(ROOT, item.transcript);
    }
    const cid = str(item?.conversationId).trim();
    if (cid && /^[a-zA-Z0-9._-]+$/.test(cid)) return join(BRAIN_DIR, cid, '.system_generated', 'logs', 'transcript.jsonl');
    if (agentMap && item?.id && agentMap.has(str(item.id))) return agentMap.get(str(item.id));
    return null;
  }

  // Parses both Claude Code (message.usage, deduped by message id) and flat Antigravity transcripts.
  async function parseTranscript(filePath) {
    if (!filePath) return null;
    let parsed;
    try { parsed = await parseTranscriptUsage(filePath, transcriptCache); } catch { return null; }
    if (!parsed || !parsed.recs.length) return null;
    const d = summarize('', parsed.recs);
    return {
      input: d.input, cacheWrite: d.cacheWrite, cacheWrite5m: d.cacheWrite5m || 0, cacheWrite1h: d.cacheWrite1h || 0,
      cacheRead: d.cacheRead, output: d.output, turns: d.turns,
      contextCurrent: d.contextUsed, contextPeak: d.contextPeak, actualModel: d.model,
      firstT: d.firstT, lastT: d.lastT, recs: parsed.recs,
    };
  }

  async function loadManualTokens() {
    const dir = join(TRK, 'tokens');
    const out = new Map();
    for (const d of await listDir(dir)) {
      if (!d.isFile() || !d.name.endsWith('.json')) continue;
      const c = await readJSON(join(dir, d.name));
      if (!c || typeof c !== 'object') continue;
      const id = str(c.agent || d.name.replace(/\.json$/, ''));
      if (!id) continue;
      const nn = v => (Number.isFinite(Number(v)) && Number(v) > 0 ? Number(v) : 0);
      const input = nn(c.input);
      const cacheWrite = Math.min(input, nn(c.cacheWrite));
      const cacheRead = nn(c.cacheRead);
      const output = nn(c.output);
      const contextUsed = Number.isFinite(Number(c.contextUsed)) ? Number(c.contextUsed) : (input + cacheRead);
      out.set(id, {
        input,
        cacheWrite,
        cacheWrite5m: nn(c.cacheWrite5m),
        cacheWrite1h: nn(c.cacheWrite1h),
        cacheRead,
        output,
        turns: Number(c.turns) > 0 ? Number(c.turns) : 1,
        contextCurrent: contextUsed,
        contextPeak: Number.isFinite(Number(c.contextPeak)) ? Math.max(contextUsed, Number(c.contextPeak)) : contextUsed,
        actualModel: str(c.model).trim(),
        firstT: isoOk(c.firstT) ? c.firstT : null,
        lastT: isoOk(c.lastT) ? c.lastT : (isoOk(c.t) ? c.t : null),
      });
    }
    return out;
  }

  // ---- Legacy aggregate .tracker/tokens.json (written by the older per-repo tools/swarm-tracker/bin/tokens.mjs) ----
  // {"updatedAt","estimate":true,"agents":{"<id>":{"input","output","cacheRead","cacheWrite","model","turns","tokens","cost"}},
  //  "byTier":{...},"total":{...}}. Its "input" EXCLUDES cache writes, so it is converted to this protocol's convention.
  // Per-agent .tracker/tokens/<id>.json files win over entries here.
  const LEGACY_TOKENS_FILE = join(TRK, 'tokens.json');
  let legacyTokCache = { mtimeMs: -2, data: null };
  async function loadLegacyTokens() {
    let st; try { st = await fsp.stat(LEGACY_TOKENS_FILE); } catch { st = null; }
    if (!st || !st.isFile()) { legacyTokCache = { mtimeMs: -1, data: null }; return null; }
    if (st.mtimeMs === legacyTokCache.mtimeMs) return legacyTokCache.data;
    const raw = st.size <= 8 * 1024 * 1024 ? await readJSON(LEGACY_TOKENS_FILE) : null;
    let data = null;
    if (raw && typeof raw === 'object' && raw.agents && typeof raw.agents === 'object' && !Array.isArray(raw.agents)) {
      const nn = v => (Number.isFinite(Number(v)) && Number(v) > 0 ? Math.round(Number(v)) : 0);
      const agents = new Map();
      for (const [id0, a] of Object.entries(raw.agents).slice(0, 2000)) {
        const id = str(id0).slice(0, 120);
        if (!id || !a || typeof a !== 'object') continue;
        const cacheWrite = nn(a.cacheWrite), input = nn(a.input) + cacheWrite, cacheRead = nn(a.cacheRead);
        agents.set(id, {
          input, cacheWrite, cacheWrite5m: 0, cacheWrite1h: 0, cacheRead, output: nn(a.output),
          turns: nn(a.turns) || 1, contextCurrent: 0, contextPeak: 0,
          actualModel: str(a.model).trim().slice(0, 120), firstT: null, lastT: isoOk(raw.updatedAt) ? raw.updatedAt : null,
          legacyCostUsd: Number.isFinite(Number(a.cost)) ? +Number(a.cost).toFixed(4) : null,
        });
      }
      const t = raw.total && typeof raw.total === 'object' ? raw.total : {};
      data = {
        updatedAt: isoOk(raw.updatedAt) ? raw.updatedAt : null,
        estimate: raw.estimate !== false,
        agents,
        reportedTotal: { tokens: nn(t.tokens), cost: Number.isFinite(Number(t.cost)) ? +Number(t.cost).toFixed(4) : 0 },
      };
    }
    legacyTokCache = { mtimeMs: st.mtimeMs, data };
    return data;
  }

  // ---- Token timeline (.tracker/token-timeline.jsonl), cached by size+mtime ----
  const TIMELINE_FILE = join(TRK, 'token-timeline.jsonl');
  const MAX_TIMELINE_BYTES = 64 * 1024 * 1024;
  let timelineCache = { size: -1, mtimeMs: -1, recs: [] };
  function normTimelineRec(e) {
    if (!e || typeof e !== 'object' || !isoOk(e.t)) return null;
    const n = v => (Number.isFinite(Number(v)) && Number(v) > 0 ? Math.round(Number(v)) : 0);
    return { t: e.t, ms: Date.parse(e.t), agent: str(e.agent).slice(0, 120), in: n(e.in), cacheWrite: n(e.cacheWrite), cacheRead: n(e.cacheRead), out: n(e.out), model: str(e.model).slice(0, 120) };
  }
  async function loadTokenTimelineFile() {
    let st; try { st = await fsp.stat(TIMELINE_FILE); } catch { timelineCache = { size: -1, mtimeMs: -1, recs: [] }; return null; }
    if (!st.isFile()) return null;
    if (st.size === timelineCache.size && st.mtimeMs === timelineCache.mtimeMs) return timelineCache.recs;
    let txt = '';
    try {
      if (st.size > MAX_TIMELINE_BYTES) {
        const fh = await fsp.open(TIMELINE_FILE, 'r');
        try {
          const buf = Buffer.alloc(MAX_TIMELINE_BYTES);
          await fh.read(buf, 0, MAX_TIMELINE_BYTES, st.size - MAX_TIMELINE_BYTES);
          txt = buf.toString('utf8');
          txt = txt.slice(txt.indexOf('\n') + 1);
        } finally { await fh.close(); }
      } else txt = await fsp.readFile(TIMELINE_FILE, 'utf8');
    } catch { return timelineCache.recs; }
    const recs = [];
    for (const line of txt.split('\n')) {
      if (!line.trim()) continue;
      let e; try { e = JSON.parse(line); } catch { continue; }
      const r = normTimelineRec(e);
      if (r) recs.push(r);
    }
    recs.sort((a, b) => a.ms - b.ms);
    timelineCache = { size: st.size, mtimeMs: st.mtimeMs, recs };
    return recs;
  }
  let lastTimeline = [];
  async function getTokenTimeline() {
    const fromFile = await loadTokenTimelineFile();
    return fromFile || lastTimeline;
  }

  function tokenRates(recs, nowMs) {
    const r = { in1m: 0, out1m: 0, cacheRead1m: 0, in5m: 0, out5m: 0, cacheRead5m: 0, series: [], lastT: null };
    if (!recs.length) return r;
    r.lastT = recs[recs.length - 1].t;
    const MIN = 60000, N = 30;
    const series = new Array(N).fill(0).map(() => ({ in: 0, out: 0 }));
    const base = nowMs - N * MIN;
    for (let i = recs.length - 1; i >= 0; i--) {
      const x = recs[i];
      if (x.ms < base) break;
      if (x.ms > nowMs + 5000) continue;
      const fin = x.in + x.cacheWrite;
      const age = nowMs - x.ms;
      if (age <= MIN) { r.in1m += fin; r.out1m += x.out; r.cacheRead1m += x.cacheRead; }
      if (age <= 5 * MIN) { r.in5m += fin; r.out5m += x.out; r.cacheRead5m += x.cacheRead; }
      const b = Math.min(N - 1, Math.max(0, Math.floor((x.ms - base) / MIN)));
      series[b].in += fin; series[b].out += x.out;
    }
    r.in5m = Math.round(r.in5m / 5); r.out5m = Math.round(r.out5m / 5); r.cacheRead5m = Math.round(r.cacheRead5m / 5);
    r.series = series;
    return r;
  }

  function computeTokenStats(raw, planModel, pc) {
    const input = raw?.input || 0;
    const cacheWrite = Math.min(input, raw?.cacheWrite || 0);
    const cacheRead = raw?.cacheRead || 0;
    const output = raw?.output || 0;
    const turns = raw?.turns || 0;
    const contextCurrent = raw?.contextCurrent || 0;
    const contextPeak = raw?.contextPeak || 0;
    const actualModel = str(raw?.actualModel).trim();
    const total = input + cacheRead + output;
    const res = resolveModel(actualModel, planModel, pc?.overrides);
    const contextWindow = res.contextWindow;
    const contextPct = Math.min(100, +(contextPeak / contextWindow * 100).toFixed(1));
    const currentContextPct = Math.min(100, +(contextCurrent / contextWindow * 100).toFixed(1));
    const cacheHitPct = (input + cacheRead) > 0 ? +(cacheRead / (input + cacheRead) * 100).toFixed(1) : 0;
    const estCostUsd = +estimateCost({ input, cacheWrite, cacheWrite5m: raw?.cacheWrite5m, cacheWrite1h: raw?.cacheWrite1h, cacheRead, output }, res.price, pc?.cacheWriteMult).toFixed(4);
    return {
      input, cacheWrite, cacheRead, output, total, turns,
      contextCurrent, contextPeak, contextWindow, contextPct, currentContextPct,
      cacheHitPct, actualModel, tier: res.tier, priceKey: res.priceKey,
      priceUnverified: !!(res.priceUnverified && total > 0), estCostUsd,
      firstT: raw?.firstT || null, lastT: raw?.lastT || null,
    };
  }

  function aggregateTokenGroups(rows, keyFn) {
    const map = new Map();
    for (const r of rows) {
      const key = keyFn(r) || 'unknown';
      let g = map.get(key);
      if (!g) {
        g = {
          key,
          tier: r.tier,
          tasks: 0,
          turns: 0,
          input: 0,
          cacheWrite: 0,
          cacheRead: 0,
          output: 0,
          total: 0,
          contextPeak: 0,
          contextWindow: r.contextWindow || 1000000,
          estCostUsd: 0,
        };
        map.set(key, g);
      }
      g.tasks++;
      g.turns += r.turns;
      g.input += r.input;
      g.cacheWrite += r.cacheWrite || 0;
      g.cacheRead += r.cacheRead;
      if (r.priceUnverified) g.priceUnverified = true;
      if (r.priceKey && r.total > 0) g.priceKey = g.priceKey && g.priceKey !== r.priceKey ? 'mixed' : r.priceKey;
      g.output += r.output;
      g.total += r.total;
      if (r.contextPeak > g.contextPeak) {
        g.contextPeak = r.contextPeak;
        g.contextWindow = r.contextWindow || g.contextWindow;
      }
      g.estCostUsd = +(g.estCostUsd + r.estCostUsd).toFixed(4);
    }
    const arr = [];
    for (const g of map.values()) {
      g.contextPct = Math.min(100, +(g.contextPeak / g.contextWindow * 100).toFixed(1));
      g.cacheHitPct = (g.input + g.cacheRead) > 0 ? +(g.cacheRead / (g.input + g.cacheRead) * 100).toFixed(1) : 0;
      arr.push(g);
    }
    arr.sort((a, b) => b.total - a.total || a.key.localeCompare(b.key));
    return arr;
  }

  async function buildState() {
    const [plan, evs, checks, scan, gallery, artifacts, manualTokens, agentMap, pricingOv, legacyTokens] = await Promise.all([
      loadPlan(), loadEvents(), loadChecks(), scanTree(), loadGallery(), loadArtifacts(), loadManualTokens(),
      readAgentMap(ROOT), loadPricingOverrides(), loadLegacyTokens(),
    ]);
    const media = await loadMedia(gallery);
    let legacyUsed = 0;
    if (legacyTokens) {
      for (const [id, raw] of legacyTokens.agents) if (!manualTokens.has(id)) { manualTokens.set(id, raw); legacyUsed++; }
    }
    const pc = pricingContext(pricingOv);
    const transcriptRecs = [];
    const fromTranscript = async (item) => {
      const p = await parseTranscript(resolveTranscriptPath(item, agentMap));
      if (p) for (const r of p.recs) if (r.t) transcriptRecs.push({ t: r.t, ms: Date.parse(r.t), agent: str(item.id), in: r.in, cacheWrite: r.cacheWrite, cacheRead: r.cacheRead, out: r.out, model: r.model });
      return p;
    };
    const planAgents = Array.isArray(plan.agents) ? plan.agents.filter(a => a && a.id) : [];
    const ids = new Set(planAgents.map(a => str(a.id)));
    const agentsIn = planAgents.map(a => ({ ...a, id: str(a.id), inPlan: true }));
    for (const id of Object.keys(evs)) if (!ids.has(id)) agentsIn.push({ id, name: id, role: 'unplanned', model: '', owns: [], inPlan: false });

    const agentParsed = await Promise.all(agentsIn.map(async a => {
      const manual = manualTokens.get(a.id);
      if (manual) return manual;
      return fromTranscript(a);
    }));

    const feed = [];
    const agents = agentsIn.map((a, idx) => {
      const list = evs[a.id] || [];
      let state = 'queued', pct = null, lastMsg = '', lastT = null, startedAt = null, endedAt = null;
      const segs = [];
      for (const e of list) {
        if (e.t && !startedAt) startedAt = e.t;
        if (e.state !== 'note') {
          const s = e.state === 'start' || e.state === 'progress' ? 'running' : e.state;
          if (s !== state && e.t) {
            if (segs.length) segs[segs.length - 1].to = e.t;
            segs.push({ state: s, from: e.t, to: null });
          }
          state = s;
          endedAt = (s === 'done' || s === 'failed') ? e.t : null;
        }
        if (e.pct != null) pct = e.pct;
        if (e.msg) lastMsg = e.msg;
        if (e.t) lastT = e.t;
      }
      if (list.length && state === 'queued') state = 'running';
      if (segs.length && endedAt) segs[segs.length - 1].to = endedAt;
      for (const e of list.slice(-120)) feed.push(e);
      const own = ownedLoc(a.owns, scan);
      const tokens = computeTokenStats(agentParsed[idx], a.model, pc);
      return {
        id: a.id, name: str(a.name, a.id), role: str(a.role, 'misc') || 'misc', model: str(a.model).toLowerCase(),
        phase: str(a.phase), wave: a.wave ?? null, desc: str(a.desc),
        owns: Array.isArray(a.owns) ? a.owns.map(x => str(x)) : [],
        inPlan: a.inPlan, order: idx,
        state, pct: state === 'done' ? 100 : pct, lastMsg, lastT, startedAt, endedAt,
        eventCount: list.length, loc: own.loc, ownedFiles: own.files, segments: segs,
        marks: list.filter(e => e.t && e.state !== 'start').slice(-60).map(e => [e.t, e.state]),
        tokens,
      };
    });

    let coordinator = null;
    if (plan.coordinator && typeof plan.coordinator === 'object') {
      const c = plan.coordinator;
      const cid = str(c.id, 'coordinator') || 'coordinator';
      const manual = manualTokens.get(cid);
      const parsed = manual || await fromTranscript({ ...c, id: cid });
      const tokens = computeTokenStats(parsed, c.model, pc);
      coordinator = {
        id: cid,
        name: str(c.name, 'Main Coordinator'),
        role: str(c.role, 'coordinator') || 'coordinator',
        model: str(c.model).toLowerCase(),
        phase: str(c.phase, 'coordinator') || 'coordinator',
        state: 'running',
        tokens,
      };
    }

    const allTasks = [];
    if (coordinator) {
      allTasks.push({
        id: coordinator.id,
        name: coordinator.name,
        role: coordinator.role,
        phase: coordinator.phase === 'all' ? 'coordinator' : coordinator.phase,
        model: coordinator.model,
        state: coordinator.state,
        ...coordinator.tokens,
      });
    }
    for (const a of agents) {
      allTasks.push({
        id: a.id,
        name: a.name,
        role: a.role,
        phase: a.phase || 'unassigned',
        model: a.model,
        state: a.state,
        ...a.tokens,
      });
    }
    // Token files for ids that are neither plan agents nor the coordinator (e.g. sub-xxxxxxxx subagents).
    const knownIds = new Set(allTasks.map(t => t.id));
    for (const [id, raw] of manualTokens) {
      if (knownIds.has(id)) continue;
      allTasks.push({ id, name: id, role: 'subagent', phase: 'unassigned', model: '', state: 'unplanned', ...computeTokenStats(raw, '', pc) });
    }

    // Live rates from token-timeline.jsonl (or, without it, from directly parsed transcripts).
    if (transcriptRecs.length) { transcriptRecs.sort((a, b) => a.ms - b.ms); lastTimeline = transcriptRecs; }
    const timeline = await getTokenTimeline();
    const nowMs = Date.now();
    const rates = tokenRates(timeline, nowMs);
    const perAgentOut5 = new Map();
    for (let i = timeline.length - 1; i >= 0; i--) {
      const x = timeline[i];
      if (nowMs - x.ms > 300000) break;
      perAgentOut5.set(x.agent, (perAgentOut5.get(x.agent) || 0) + x.out);
    }
    for (const a of agents) a.tokens.outRate5m = Math.round((perAgentOut5.get(a.id) || 0) / 5);
    if (coordinator) coordinator.tokens.outRate5m = Math.round((perAgentOut5.get(coordinator.id) || 0) / 5);

    const byTask = allTasks.slice().sort((a, b) => b.total - a.total || a.id.localeCompare(b.id));
    const byModel = aggregateTokenGroups(allTasks.filter(r => r.total > 0), r => r.actualModel || r.model || 'unknown');
    const byPhase = aggregateTokenGroups(allTasks, r => r.phase || 'unassigned');
    const byRole = aggregateTokenGroups(allTasks, r => r.role || 'misc');

    let totIn = 0, totCw = 0, totCache = 0, totOut = 0, totTurns = 0, maxCtxPeak = 0, maxCtxPct = 0, totCost = 0, unverified = false;
    for (const r of allTasks) {
      totIn += r.input;
      totCw += r.cacheWrite || 0;
      if (r.priceUnverified) unverified = true;
      totCache += r.cacheRead;
      totOut += r.output;
      totTurns += r.turns;
      if (r.contextPeak > maxCtxPeak) maxCtxPeak = r.contextPeak;
      if (r.contextPct > maxCtxPct) maxCtxPct = r.contextPct;
      totCost += r.estCostUsd;
    }
    const totAll = totIn + totCache + totOut;
    const tokenSummary = {
      totals: {
        input: totIn,
        cacheWrite: totCw,
        cacheRead: totCache,
        output: totOut,
        total: totAll,
        turns: totTurns,
        contextPeak: maxCtxPeak,
        maxContextPct: maxCtxPct,
        cacheHitPct: (totIn + totCache) > 0 ? +(totCache / (totIn + totCache) * 100).toFixed(1) : 0,
        estCostUsd: +totCost.toFixed(4),
        priceUnverified: unverified,
      },
      rates,
      pricing: { asOf: pc.asOf, note: PRICING_NOTE, cacheWriteMult: pc.cacheWriteMult, overridden: pc.overridden },
      legacy: legacyTokens ? {
        file: '.tracker/tokens.json', updatedAt: legacyTokens.updatedAt, estimate: legacyTokens.estimate,
        agents: legacyTokens.agents.size, used: legacyUsed, reportedTotal: legacyTokens.reportedTotal,
      } : null,
      byModel,
      byTask,
      byPhase,
      byRole,
    };

    feed.sort((a, b) => (Date.parse(b.t) || 0) - (Date.parse(a.t) || 0));
    const counts = { queued: 0, running: 0, done: 0, blocked: 0, failed: 0 };
    for (const a of agents) counts[a.state]++;
    const progress = agents.length ? agents.reduce((s, a) => s + (a.state === 'done' ? 100 : a.pct || 0), 0) / agents.length : 0;
    const recent = scan.files.slice().sort((a, b) => b.mtime - a.mtime).slice(0, 30);
    let firstEvent = null;
    for (const a of agents) if (a.startedAt && (!firstEvent || a.startedAt < firstEvent)) firstEvent = a.startedAt;

    const phases = Array.isArray(plan.phases) ? plan.phases.filter(Boolean).map(p => ({
      id: str(p.id),
      name: str(p.name, p.id),
      status: ['pending', 'active', 'done'].includes(p.status) ? p.status : 'pending',
      startedAt: isoOk(p.startedAt) ? p.startedAt : null,
      endedAt: isoOk(p.endedAt) ? p.endedAt : null,
    })) : [];

    return {
      project: str(plan.project, 'Gantt Swarm Tracker'),
      tagline: str(plan.tagline),
      appUrl: str(plan.appUrl).trim() || null,
      appLabel: str(plan.appLabel).trim() || null,
      targets: Array.isArray(plan.targets) ? plan.targets : null,
      startedAt: isoOk(plan.startedAt) ? plan.startedAt : firstEvent,
      firstEvent,
      coordinator,
      phases,
      agents, counts, progress,
      tokenSummary,
      feed: feed.slice(0, 120),
      checks, gallery, artifacts, media,
      totals: scan.totals,
      loc: history.slice(-1500),
      recent,
      hasPlan: !!lastGoodPlan,
    };
  }

  let current = null, currentJSON = 'null', currentHash = '';
  const clients = new Set();
  const SNAPSHOTS_FILE = join(TRK, 'recording-snapshots.jsonl');
  async function recordSnapshot(s) {
    try {
      await fsp.mkdir(TRK, { recursive: true });
      const snap = {
        serverTime: new Date().toISOString(),
        project: s.project, tagline: s.tagline, appUrl: s.appUrl, appLabel: s.appLabel, targets: s.targets,
        startedAt: s.startedAt, firstEvent: s.firstEvent,
        phases: s.phases, agents: s.agents, counts: s.counts, progress: s.progress,
        tokenSummary: s.tokenSummary,
        feed: s.feed.slice(0, 40), checks: s.checks, totals: s.totals,
        loc: s.loc.slice(-120), recent: s.recent.slice(0, 12), gallery: s.gallery.slice(0, 24), artifacts: s.artifacts,
      };
      await fsp.appendFile(SNAPSHOTS_FILE, JSON.stringify(snap) + '\n');
    } catch { /* ignore snapshot write errors */ }
  }
  async function refresh() {
    try {
      const s = await buildState();
      try { checkAutoSongs(s); } catch (e) { log('auto-song', e?.message || e); }
      const body = JSON.stringify(s);
      const h = createHash('sha1').update(body).digest('hex');
      current = s;
      if (h !== currentHash) {
        currentHash = h;
        currentJSON = body;
        broadcast();
        await recordSnapshot(s);
      }
    } catch (e) { log('refresh', e?.stack || e); }
  }
  function payload() {
    return currentJSON.replace(/^\{/, '{"serverTime":' + JSON.stringify(new Date().toISOString()) + ',"hash":"' + currentHash + '",');
  }
  function broadcast() {
    const data = 'event: state\ndata: ' + payload() + '\n\n';
    for (const res of clients) { try { res.write(data); } catch { clients.delete(res); } }
  }

  const REC_DIR = join(ROOT, 'out', 'recording');
  const FRAMES_DIR = join(REC_DIR, 'frames');
  const VIDEO_PATH = join(REC_DIR, 'progress-replay.mp4');
  const PRESETS_FILE = join(TRK, 'sound-presets.json');

  async function loadSoundPresets() {
    const data = await readJSON(PRESETS_FILE);
    if (Array.isArray(data)) return { presets: data };
    if (data && Array.isArray(data.presets)) return data;
    return { presets: [] };
  }
  async function saveSoundPresets(payloadObj) {
    await fsp.mkdir(TRK, { recursive: true });
    const tmp = PRESETS_FILE + '.tmp' + process.pid;
    await fsp.writeFile(tmp, JSON.stringify(payloadObj, null, 2));
    await fsp.rename(tmp, PRESETS_FILE);
  }
  function readBodyBuffer(req, limit) {
    return new Promise((resolveBody, rejectBody) => {
      let size = 0, done = false;
      const chunks = [];
      req.on('data', c => {
        if (done) return;
        size += c.length;
        if (size > limit) { done = true; rejectBody(new Error('payload too large')); req.resume(); return; }
        chunks.push(c);
      });
      req.on('end', () => { if (!done) { done = true; resolveBody(Buffer.concat(chunks)); } });
      req.on('error', e => { if (!done) { done = true; rejectBody(e); } });
    });
  }
  function readBody(req, limit = 262144) {
    return new Promise((resolveBody, rejectBody) => {
      let size = 0;
      const chunks = [];
      req.on('data', c => {
        size += c.length;
        if (size > limit) { rejectBody(new Error('payload too large')); req.destroy(); return; }
        chunks.push(c);
      });
      req.on('end', () => resolveBody(Buffer.concat(chunks).toString('utf8')));
      req.on('error', rejectBody);
    });
  }

  async function getRecordingStatus() {
    const frames = (await listDir(FRAMES_DIR)).filter(d => d.isFile() && /^frame_\d+\.png$/.test(d.name));
    const statusJson = await readJSON(join(REC_DIR, 'status.json'));
    let video = null;
    try {
      const st = await fsp.stat(VIDEO_PATH);
      if (st.isFile() && st.size > 0) video = { url: '/files/out/recording/progress-replay.mp4', size: st.size, mtime: st.mtimeMs };
    } catch { /* no video yet */ }
    const snapTxt = (await readText(SNAPSHOTS_FILE)) || '';
    const snapshotCount = snapTxt ? snapTxt.trim().split('\n').filter(Boolean).length : 0;
    return {
      recording: !!statusJson?.active,
      frameCount: frames.length,
      snapshotCount,
      lastCapturedAt: statusJson?.lastCapturedAt || null,
      video,
    };
  }

  let renderingVideo = null;
  async function renderProgressVideo() {
    if (renderingVideo) return renderingVideo;
    renderingVideo = (async () => {
      const frames = (await listDir(FRAMES_DIR)).filter(d => d.isFile() && /^frame_\d+\.png$/.test(d.name));
      if (!frames.length) return { ok: false, error: 'No frames captured yet', frameCount: 0 };
      await fsp.mkdir(REC_DIR, { recursive: true });
      const tmpOut = VIDEO_PATH + '.tmp.mp4';
      await execFileAsync('ffmpeg', [
        '-y', '-framerate', '4',
        '-i', join(FRAMES_DIR, 'frame_%05d.png'),
        '-vf', 'scale=trunc(iw/2)*2:trunc(ih/2)*2',
        '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-movflags', '+faststart',
        tmpOut,
      ], { timeout: 60000 });
      await fsp.rename(tmpOut, VIDEO_PATH);
      const st = await fsp.stat(VIDEO_PATH);
      return { ok: true, frameCount: frames.length, size: st.size, videoUrl: '/files/out/recording/progress-replay.mp4?v=' + Math.round(st.mtimeMs) };
    })().finally(() => { renderingVideo = null; });
    return renderingVideo;
  }

  function isLocalOrLanHost(h) {
    if (!h) return false;
    const host = h.replace(/^\[|\]$/g, '').toLowerCase();
    if (host === 'localhost' || host === '127.0.0.1' || host === '::1') return true;
    if (/^10\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host)) return true;
    if (/^192\.168\.\d{1,3}\.\d{1,3}$/.test(host)) return true;
    const m172 = /^172\.(\d{1,3})\.\d{1,3}\.\d{1,3}$/.exec(host);
    if (m172 && Number(m172[1]) >= 16 && Number(m172[1]) <= 31) return true;
    return false;
  }

  function isAllowedOrigin(req) {
    const sfs = str(req.headers['sec-fetch-site']).toLowerCase();
    if (sfs === 'cross-site') return false;
    const origin = req.headers.origin;
    if (!origin) return true;
    let u;
    try { u = new URL(origin); } catch { return false; }
    if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
    if (req.headers.host && u.host === req.headers.host) return true;
    return isLocalOrLanHost(u.hostname);
  }

  async function listDocEntries() {
    const entries = [];
    const topAllow = ['README.md', 'PROTOCOL.md', 'PLAYBOOK.md'];
    for (const name of topAllow) {
      const p = join(ROOT, name);
      try {
        const st = await fsp.stat(p);
        if (st.isFile() && st.size <= 1048576) {
          const txt = await readText(p);
          const h1 = txt?.match(/^#\s+(.+)$/m)?.[1]?.trim() || name;
          entries.push({ id: name, title: h1, path: name, category: 'Overview', size: st.size });
        }
      } catch { /* missing optional file */ }
    }
    const docsDir = join(ROOT, 'docs');
    for (const d of (await listDir(docsDir)).sort((a, b) => a.name.localeCompare(b.name))) {
      if (!d.isFile() || !d.name.endsWith('.md')) continue;
      const p = join(docsDir, d.name);
      try {
        const st = await fsp.stat(p);
        if (st.size <= 1048576) {
          const txt = await readText(p);
          const h1 = txt?.match(/^#\s+(.+)$/m)?.[1]?.trim() || d.name.replace(/\.md$/, '');
          entries.push({ id: 'docs/' + d.name, title: h1, path: 'docs/' + d.name, category: 'Docs', size: st.size });
        }
      } catch { /* */ }
    }
    return entries;
  }

  const AGY_DB_PATH = resolve(options.agyDbPath || process.env.TRACKER_AGY_DB || join(homedir(), '.gemini', 'antigravity-cli', 'conversation_summaries.db'));
  const AGY_SESSIONS_PY = `
import json, os, sqlite3, sys
from urllib.parse import unquote

db_path = sys.argv[1]
if not os.path.exists(db_path):
    print(json.dumps({"sessions": []}))
    sys.exit(0)

def parse_workspace(raw):
    if not raw:
        return ""
    val = raw.strip()
    if val.startswith("["):
        try:
            arr = json.loads(val)
            val = next((x for x in arr if isinstance(x, str) and x.strip()), "")
        except Exception:
            pass
    if val.startswith("file://"):
        val = unquote(val[7:])
    return val

def make_dir_label(ws):
    if not ws:
        return "(no workspace)"
    marker = "/src/"
    if marker in ws:
        return ws.split(marker, 1)[1].strip("/") or ws
    home = os.path.expanduser("~")
    if ws.startswith(home + "/"):
        return "~/" + ws[len(home) + 1:].strip("/")
    parts = [p for p in ws.strip("/").split("/") if p]
    return "/".join(parts[-2:]) if len(parts) >= 2 else (parts[0] if parts else ws)

try:
    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True, timeout=2.0)
    rows = conn.execute("""
        SELECT
            s.conversation_id,
            s.title,
            s.preview,
            s.step_count,
            s.last_modified_time,
            s.workspace_uris,
            s.status,
            s.agent_name,
            COALESCE(NULLIF(s.parent_conversation_id, ''), p.parent_id, '') AS parent_id,
            s.nesting_depth,
            s.not_fully_idle,
            s.group_id
        FROM conversation_summaries s
        LEFT JOIN conversation_parents p ON s.conversation_id = p.conversation_id
        ORDER BY s.last_modified_time DESC
        LIMIT 150
    """).fetchall()
    conn.close()
    sessions = []
    for r in rows:
        ws = parse_workspace(r[5])
        status = r[6] or ""
        sessions.append({
            "conversationId": r[0] or "",
            "title": r[1] or "",
            "preview": r[2] or "",
            "stepCount": int(r[3] or 0),
            "lastModifiedTime": r[4] or "",
            "workspaceUris": r[5] or "",
            "workspace": ws,
            "dirLabel": make_dir_label(ws),
            "status": status,
            "active": status == "CASCADE_RUN_STATUS_RUNNING",
            "agentName": r[7] or "",
            "parentId": r[8] or "",
            "nestingDepth": int(r[9] or 0),
            "notFullyIdle": bool(r[10]),
            "groupId": r[11] or "",
        })
    print(json.dumps({"sessions": sessions}))
except Exception:
    print(json.dumps({"sessions": []}))
`;

  async function loadAgySessions() {
    const updatedAt = new Date().toISOString();
    try {
      await fsp.access(AGY_DB_PATH);
    } catch {
      return { sessions: [], updatedAt };
    }
    try {
      const { stdout } = await execFileAsync('python3', ['-c', AGY_SESSIONS_PY, AGY_DB_PATH], {
        timeout: 5000,
        maxBuffer: 4 * 1024 * 1024,
      });
      const parsed = JSON.parse(stdout || '{}');
      return {
        sessions: Array.isArray(parsed.sessions) ? parsed.sessions : [],
        updatedAt,
      };
    } catch {
      return { sessions: [], updatedAt };
    }
  }

  // ---- Songs: out/songs (live uploads + offline renders) ----
  const SONGS_DIR = join(ROOT, 'out', 'songs');
  const RENDER_MIN_INTERVAL_MS = options.renderMinIntervalMs ?? Number(process.env.TRACKER_SONG_DEBOUNCE_MS ?? 30000);
  const AUTO_SONGS = options.autoSongs ?? !/^(0|false|no|off)$/i.test(String(process.env.TRACKER_AUTO_SONGS ?? '1'));
  const songRender = { busy: null, lastStartAt: 0, pending: null, last: null };

  async function listSongs() {
    const out = [];
    for (const d of await listDir(SONGS_DIR)) {
      if (!d.isFile()) continue;
      const ext = extname(d.name).toLowerCase();
      if (!SONG_EXT.has(ext)) continue;
      let st; try { st = await fsp.stat(join(SONGS_DIR, d.name)); } catch { continue; }
      if (!st.size) continue;
      const meta = await readJSON(join(SONGS_DIR, d.name.slice(0, -ext.length) + '.json'));
      out.push({
        name: d.name, size: st.size, mtime: st.mtimeMs,
        url: '/files/out/songs/' + encodeURIComponent(d.name) + '?v=' + Math.round(st.mtimeMs),
        kind: str(meta?.kind) || (ext === '.webm' || ext === '.ogg' ? 'live' : 'render'),
        meta: meta && typeof meta === 'object' ? meta : null,
      });
    }
    out.sort((a, b) => b.mtime - a.mtime);
    return out.slice(0, 200);
  }

  function startSongRender(kind = 'session', opts = {}) {
    const now = Date.now();
    if (songRender.busy) {
      songRender.pending = { kind, opts };
      return { ok: false, busy: true, queued: true, error: 'A render is already running' };
    }
    if (!opts.force && now - songRender.lastStartAt < RENDER_MIN_INTERVAL_MS) {
      return { ok: false, debounced: true, retryAfterMs: RENDER_MIN_INTERVAL_MS - (now - songRender.lastStartAt), error: 'Render debounced' };
    }
    songRender.lastStartAt = now;
    const project = slugify(current?.project || lastGoodPlan?.project || 'project');
    const safeKind = slugify(kind).slice(0, 24) || 'session';
    const file = `${project}-${safeKind}-${stamp()}.wav`;
    const outPath = join(SONGS_DIR, file);
    const args = [SONG_BIN, '--root', ROOT, '--out', outPath, '--kind', safeKind, '--minutes', String(opts.minutes || 4)];
    if (opts.preset) args.push('--preset', String(opts.preset).slice(0, 64));
    songRender.busy = (async () => {
      try {
        await fsp.mkdir(SONGS_DIR, { recursive: true });
        await execFileAsync(process.execPath, args, { timeout: 15 * 60 * 1000, maxBuffer: 4 * 1024 * 1024 });
        songRender.last = { ok: true, file, at: new Date().toISOString() };
        log('song rendered', file);
      } catch (e) {
        songRender.last = { ok: false, file, error: String(e?.message || e).slice(0, 300), at: new Date().toISOString() };
        log('song render failed', e?.message || e);
      } finally {
        songRender.busy = null;
        const p = songRender.pending; songRender.pending = null;
        if (p) startSongRender(p.kind, { ...p.opts, force: true });
      }
    })();
    return { ok: true, started: true, file, url: '/files/out/songs/' + encodeURIComponent(file) };
  }

  // Auto-render when a phase completes or all agents finish (transitions seen after startup only).
  let prevPhaseStatus = null, prevAllDone = null;
  function checkAutoSongs(s) {
    const ph = new Map((s.phases || []).map(p => [p.id, p.status]));
    const allDone = s.agents.length > 0 && s.agents.every(a => a.state === 'done');
    if (prevPhaseStatus && AUTO_SONGS) {
      for (const [id, st] of ph) if (st === 'done' && prevPhaseStatus.get(id) !== 'done' && prevPhaseStatus.has(id)) startSongRender(id, { force: true });
      if (allDone && prevAllDone === false) startSongRender('final', { force: true });
    }
    prevPhaseStatus = ph; prevAllDone = allDone;
  }

  async function handleSongUpload(req, res, url) {
    const ctype = str(req.headers['content-type']).toLowerCase().split(';')[0].trim();
    const ext = ctype === 'audio/webm' ? '.webm' : ctype === 'audio/ogg' ? '.ogg' : null;
    if (!ext) { res.writeHead(415, { 'Content-Type': 'application/json' }); return res.end(JSON.stringify({ ok: false, error: 'Only audio/webm or audio/ogg accepted' })); }
    const clen = Number(req.headers['content-length']);
    if (Number.isFinite(clen) && clen > MAX_SONG_UPLOAD) {
      res.writeHead(413, { 'Content-Type': 'application/json', Connection: 'close' });
      res.end(JSON.stringify({ ok: false, error: 'Too large (max 50 MB)' }));
      req.resume();
      return;
    }
    let buf;
    try { buf = await readBodyBuffer(req, MAX_SONG_UPLOAD); } catch (e) {
      res.writeHead(413, { 'Content-Type': 'application/json', Connection: 'close' });
      return res.end(JSON.stringify({ ok: false, error: 'Too large (max 50 MB)' }));
    }
    if (!buf.length) { res.writeHead(400, { 'Content-Type': 'application/json' }); return res.end(JSON.stringify({ ok: false, error: 'Empty body' })); }
    // Filename is server-generated; client may only pass a session token matching [a-z0-9]{6,32}.
    const sess = /^[a-z0-9]{6,32}$/.test(str(url.searchParams.get('session'))) ? url.searchParams.get('session') : stamp().toLowerCase() + Math.random().toString(36).slice(2, 8);
    const project = slugify(current?.project || lastGoodPlan?.project || 'project');
    const base = `${project}-live-${sess}`;
    const meta = {
      project: str(current?.project || lastGoodPlan?.project).slice(0, 200),
      from: isoOk(url.searchParams.get('from')) ? new Date(url.searchParams.get('from')).toISOString() : null,
      to: isoOk(url.searchParams.get('to')) ? new Date(url.searchParams.get('to')).toISOString() : new Date().toISOString(),
      preset: str(url.searchParams.get('preset')).replace(/[\u0000-\u001f]/g, '').slice(0, 80),
      kind: 'live',
      mime: ctype,
      bytes: buf.length,
    };
    await fsp.mkdir(SONGS_DIR, { recursive: true });
    const target = join(SONGS_DIR, base + ext);
    const tmp = target + '.tmp.' + process.pid;
    await fsp.writeFile(tmp, buf);
    await fsp.rename(tmp, target);
    await fsp.writeFile(join(SONGS_DIR, base + '.json'), JSON.stringify(meta, null, 2) + '\n');
    res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
    return res.end(JSON.stringify({ ok: true, name: base + ext, url: '/files/out/songs/' + encodeURIComponent(base + ext), bytes: buf.length }));
  }

  const server = http.createServer(async (req, res) => {
    try {
      const rawReq = req.url || '/';
      const rawPath = rawReq.split('?')[0];
      const url = new URL(rawReq, 'http://x');
      const path = url.pathname;

      if (rawPath.startsWith('/files/')) {
        let rel = '';
        try { rel = decodeURIComponent(rawPath.slice(7)); } catch { rel = ''; }
        const hit = await resolveConfined(rel);
        if (hit.status !== 200) {
          res.writeHead(hit.status, { 'Content-Type': 'text/plain' });
          return res.end(hit.status === 404 ? 'not found' : 'forbidden');
        }
        const { real, st } = hit;
        const ext = extname(real).toLowerCase();
        const mime = MIME[ext] || 'application/octet-stream';
        const secHeaders = { 'X-Content-Type-Options': 'nosniff' };
        if (ext === '.html' || ext === '.htm' || ext === '.svg') secHeaders['Content-Security-Policy'] = 'sandbox';
        const range = req.headers.range;
        if (range) {
          const m = /^bytes=(\d*)-(\d*)$/.exec(range);
          if (m && (m[1] || m[2])) {
            // "bytes=-N" is a suffix range (last N bytes)
            const start = m[1] ? Number(m[1]) : Math.max(0, st.size - Number(m[2]));
            const end = m[1] && m[2] ? Math.min(Number(m[2]), st.size - 1) : st.size - 1;
            if (start >= st.size || start > end) {
              res.writeHead(416, { 'Content-Range': `bytes */${st.size}` });
              return res.end();
            }
            res.writeHead(206, {
              ...secHeaders,
              'Content-Type': mime,
              'Accept-Ranges': 'bytes',
              'Content-Range': `bytes ${start}-${end}/${st.size}`,
              'Content-Length': end - start + 1,
              'Cache-Control': 'no-cache',
            });
            const s = createReadStream(real, { start, end });
            s.on('error', () => res.destroy());
            return s.pipe(res);
          }
        }
        res.writeHead(200, {
          ...secHeaders,
          'Content-Type': mime,
          'Accept-Ranges': 'bytes',
          'Content-Length': st.size,
          'Cache-Control': url.searchParams.has('v') ? 'public, max-age=31536000, immutable' : 'no-cache',
        });
        const s = createReadStream(real);
        s.on('error', () => res.destroy());
        return s.pipe(res);
      }

      if (path === '/' || path === '/index.html') {
        const html = await readText(join(DASHBOARD_DIR, 'index.html'));
        res.writeHead(html ? 200 : 503, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
        return res.end(html || '<h1>index.html missing</h1>');
      }
      if (path === '/sound-studio.js') {
        const js = await readText(join(DASHBOARD_DIR, 'sound-studio.js'));
        res.writeHead(js ? 200 : 404, { 'Content-Type': 'application/javascript; charset=utf-8', 'Cache-Control': 'no-store' });
        return res.end(js || '// sound-studio.js missing');
      }
      if (path === '/handbook.js') {
        const js = await readText(join(DASHBOARD_DIR, 'handbook.js'));
        res.writeHead(js ? 200 : 404, { 'Content-Type': 'application/javascript; charset=utf-8', 'Cache-Control': 'no-store' });
        return res.end(js || '// handbook.js missing');
      }
      if (path === '/composer.mjs') {
        const js = await readText(join(DASHBOARD_DIR, 'composer.mjs'));
        res.writeHead(js ? 200 : 404, { 'Content-Type': 'application/javascript; charset=utf-8', 'Cache-Control': 'no-store' });
        return res.end(js || '// composer.mjs missing');
      }
      if (path === '/api/tokens') {
        const s = current || await buildState();
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify({ available: !!(s.tokenSummary && s.tokenSummary.totals.total > 0), ...s.tokenSummary }));
      }
      if (path === '/api/media') {
        const gallery = await loadGallery();
        const media = await loadMedia(gallery);
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify({ ...media, images: gallery }));
      }
      if (path === '/api/wav-peaks') {
        const rel = str(url.searchParams.get('f'));
        const n = Math.max(8, Math.min(512, parseInt(url.searchParams.get('n') || '96', 10) || 96));
        if (!/\.wav$/i.test(rel)) { res.writeHead(403, { 'Content-Type': 'text/plain' }); return res.end('forbidden'); }
        const hit = await resolveConfined(rel);
        if (hit.status !== 200) { res.writeHead(hit.status, { 'Content-Type': 'text/plain' }); return res.end(hit.status === 404 ? 'not found' : 'forbidden'); }
        if (hit.st.size > MAX_WAV_PEAK_BYTES) { res.writeHead(413, { 'Content-Type': 'text/plain' }); return res.end('too large'); }
        let c = peakCache.get(hit.real);
        if (!c || !c.out || c.mtimeMs !== hit.st.mtimeMs || c.size !== hit.st.size || c.n !== n) {
          const r = computePeaks(await fsp.readFile(hit.real), n);
          if (!r) { res.writeHead(422, { 'Content-Type': 'text/plain' }); return res.end('not a PCM wav'); }
          c = { mtimeMs: hit.st.mtimeMs, size: hit.st.size, n, out: r, dur: r.duration };
          if (peakCache.size > 2000) peakCache.clear();
          peakCache.set(hit.real, c);
        }
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-cache' });
        return res.end(JSON.stringify(c.out));
      }
      if (path === '/api/token-timeline') {
        const sinceRaw = url.searchParams.get('since');
        const limitRaw = url.searchParams.get('limit');
        let since = -Infinity, limit = 1000;
        if (sinceRaw != null && sinceRaw !== '') {
          if (!isoOk(sinceRaw)) { res.writeHead(400, { 'Content-Type': 'application/json' }); return res.end(JSON.stringify({ error: 'since must be an ISO timestamp' })); }
          since = Date.parse(sinceRaw);
        }
        if (limitRaw != null) {
          if (!/^\d{1,7}$/.test(limitRaw) || Number(limitRaw) < 1 || Number(limitRaw) > 5000) {
            res.writeHead(400, { 'Content-Type': 'application/json' });
            return res.end(JSON.stringify({ error: 'limit must be an integer in 1..5000' }));
          }
          limit = Number(limitRaw);
        }
        if (!current) await refresh();
        const all = await getTokenTimeline();
        let lo = 0, hi = all.length;
        while (lo < hi) { const mid = (lo + hi) >> 1; if (all[mid].ms > since) hi = mid; else lo = mid + 1; }
        const slice = all.slice(lo, lo + limit).map(({ ms: _ms, ...r }) => r);
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify({ records: slice, count: slice.length, total: all.length - lo, truncated: all.length - lo > slice.length, next: slice.length ? slice[slice.length - 1].t : null }));
      }
      if (path === '/api/songs' && req.method === 'GET') {
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify({ songs: await listSongs(), rendering: !!songRender.busy, last: songRender.last }));
      }
      if (path === '/api/songs' && req.method === 'POST') {
        if (!isAllowedOrigin(req)) { res.writeHead(403, { 'Content-Type': 'application/json' }); return res.end(JSON.stringify({ ok: false, error: 'Forbidden origin' })); }
        return handleSongUpload(req, res, url);
      }
      if (path === '/api/songs/render' && req.method === 'POST') {
        if (!isAllowedOrigin(req)) { res.writeHead(403, { 'Content-Type': 'application/json' }); return res.end(JSON.stringify({ ok: false, error: 'Forbidden origin' })); }
        let body = {};
        try { body = JSON.parse((await readBody(req, 8192)) || '{}') || {}; } catch { body = {}; }
        const minutes = Number(body.minutes);
        const r = startSongRender('session', {
          preset: typeof body.preset === 'string' ? body.preset : undefined,
          minutes: Number.isFinite(minutes) && minutes >= 0.25 && minutes <= 30 ? minutes : 4,
        });
        res.writeHead(r.ok ? 202 : 429, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify(r));
      }
      if (path === '/session-tree-panel.js') {
        const js = await readText(join(DASHBOARD_DIR, 'session-tree-panel.js'));
        res.writeHead(js ? 200 : 404, { 'Content-Type': 'application/javascript; charset=utf-8', 'Cache-Control': 'no-store' });
        return res.end(js || '// session-tree-panel.js missing');
      }
      if (path === '/api/agy-sessions') {
        const data = await loadAgySessions();
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify(data));
      }
      if (path === '/api/docs') {
        const docs = await listDocEntries();
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify({ docs }));
      }
      if (rawPath.startsWith('/api/docs/')) {
        let rel = '';
        try { rel = decodeURIComponent(rawPath.slice(10)); } catch { rel = ''; }
        const allowedTop = ['README.md', 'PROTOCOL.md', 'PLAYBOOK.md'];
        const isAllowedRel = allowedTop.includes(rel) || (/^docs\/[a-zA-Z0-9._-]+\.md$/.test(rel) && !rel.includes('..'));
        if (!isAllowedRel || rel.includes('\0')) {
          res.writeHead(403, { 'Content-Type': 'application/json' });
          return res.end(JSON.stringify({ error: 'forbidden' }));
        }
        const abs = resolve(ROOT, rel);
        let real, rr;
        try { [real, rr] = await Promise.all([fsp.realpath(abs), fsp.realpath(ROOT)]); }
        catch { res.writeHead(404, { 'Content-Type': 'application/json' }); return res.end(JSON.stringify({ error: 'not found' })); }
        if (!(real === join(rr, rel) || real.startsWith(join(rr, 'docs') + sep))) {
          res.writeHead(403, { 'Content-Type': 'application/json' });
          return res.end(JSON.stringify({ error: 'forbidden' }));
        }
        const st = await fsp.stat(real).catch(() => null);
        if (!st || !st.isFile() || st.size > 1048576) {
          res.writeHead(404, { 'Content-Type': 'application/json' });
          return res.end(JSON.stringify({ error: 'not found' }));
        }
        const content = await readText(real);
        const title = content?.match(/^#\s+(.+)$/m)?.[1]?.trim() || rel;
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify({ path: rel, title, content }));
      }
      if (path === '/api/sound-presets') {
        if (req.method === 'GET') {
          const data = await loadSoundPresets();
          res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
          return res.end(JSON.stringify(data));
        }
        if (req.method === 'POST') {
          if (!isAllowedOrigin(req)) {
            res.writeHead(403, { 'Content-Type': 'application/json' });
            return res.end(JSON.stringify({ ok: false, error: 'Forbidden origin' }));
          }
          try {
            const raw = await readBody(req);
            const body = JSON.parse(raw || '{}');
            const cur = await loadSoundPresets();
            let presets = Array.isArray(cur.presets) ? cur.presets : [];
            if (Array.isArray(body.presets)) {
              presets = body.presets
                .filter(p => p && typeof p === 'object' && typeof p.name === 'string' && p.name.trim())
                .slice(0, 100);
            } else if (body.preset && typeof body.preset === 'object' && typeof body.preset.name === 'string') {
              const name = body.preset.name.trim();
              presets = presets.filter(p => p.name !== name).concat([{ ...body.preset, name }]);
            } else {
              res.writeHead(400, { 'Content-Type': 'application/json' });
              return res.end(JSON.stringify({ ok: false, error: 'Expected presets array or preset object' }));
            }
            const next = { presets, updatedAt: new Date().toISOString() };
            await saveSoundPresets(next);
            res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
            return res.end(JSON.stringify({ ok: true, ...next }));
          } catch (e) {
            res.writeHead(400, { 'Content-Type': 'application/json' });
            return res.end(JSON.stringify({ ok: false, error: e?.message || 'invalid json' }));
          }
        }
        res.writeHead(405, { 'Content-Type': 'application/json' });
        return res.end(JSON.stringify({ ok: false, error: 'Method not allowed' }));
      }
      if (path === '/api/state') {
        await refresh();
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(payload());
      }
      if (path === '/api/stream') {
        res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store', Connection: 'keep-alive', 'X-Accel-Buffering': 'no' });
        res.write('retry: 2000\n\n');
        if (!current) await refresh();
        res.write('event: state\ndata: ' + payload() + '\n\n');
        clients.add(res);
        req.on('close', () => clients.delete(res));
        return;
      }
      if (path === '/api/recording/status') {
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify(await getRecordingStatus()));
      }
      if (path === '/api/recording/render' && req.method === 'POST') {
        if (!isAllowedOrigin(req)) {
          res.writeHead(403, { 'Content-Type': 'application/json' });
          return res.end(JSON.stringify({ ok: false, error: 'Forbidden origin' }));
        }
        const result = await renderProgressVideo();
        res.writeHead(result.ok ? 200 : 400, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify(result));
      }
      if (path === '/api/recording/snapshots') {
        const txt = (await readText(SNAPSHOTS_FILE)) || '';
        const lines = txt.split('\n').filter(Boolean).slice(-400);
        const snapshots = [];
        for (const l of lines) { try { snapshots.push(JSON.parse(l)); } catch { /* */ } }
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify({ snapshots }));
      }
      if (path.startsWith('/api/agent/')) {
        let id = ''; try { id = decodeURIComponent(path.slice(11)); } catch { /* */ }
        const evs = await loadEvents();
        const events = Object.hasOwn(evs, id) ? evs[id] : [];
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        return res.end(JSON.stringify({ id, events: events.slice(-2000) }));
      }
      if (path === '/healthz') { res.writeHead(200, { 'Content-Type': 'text/plain' }); return res.end('ok'); }
      res.writeHead(404, { 'Content-Type': 'text/plain' }); res.end('not found');
    } catch (e) {
      log('req', e?.stack || e);
      try { res.writeHead(500); res.end('error'); } catch { /* */ }
    }
  });

  const timers = [];
  let busy = false;

  async function start() {
    await loadHistory();
    await refresh();
    await sampleHistory();
    timers.push(setInterval(async () => {
      if (busy) return;
      busy = true;
      try { await refresh(); } finally { busy = false; }
    }, 1000));
    timers.push(setInterval(sampleHistory, 10000));
    if (options.claudeTokens) {
      const col = createCollector({ root: ROOT, sessionDirs: options.sessionDirs || [] });
      let colBusy = false;
      const runCol = async () => {
        if (colBusy) return; colBusy = true;
        try { await col.sync(); } catch (e) { log('claude-tokens', e?.message || e); } finally { colBusy = false; }
      };
      await runCol();
      timers.push(setInterval(runCol, Math.max(1000, Number(options.claudeTokensIntervalMs) || 5000)));
    }
    timers.push(setInterval(() => {
      for (const res of clients) { try { res.write(': ping\n\n'); } catch { clients.delete(res); } }
    }, 15000));
    return new Promise((resolveStart, rejectStart) => {
      server.once('error', rejectStart);
      server.listen(PORT, HOST, () => {
        server.removeListener('error', rejectStart);
        const addr = server.address();
        const boundPort = typeof addr === 'object' && addr ? addr.port : PORT;
        resolveStart({ port: boundPort, host: HOST, root: ROOT });
      });
    });
  }

  async function stop() {
    for (const t of timers) clearInterval(t);
    timers.length = 0;
    for (const res of clients) { try { res.end(); } catch { /* ignore */ } }
    clients.clear();
    return new Promise(res => server.close(() => res()));
  }

  return { server, start, stop, refresh, buildState, root: ROOT, startSongRender, songRender };
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--root' && i + 1 < argv.length) out.root = argv[++i];
    else if (a.startsWith('--root=')) out.root = a.slice(7);
    else if (a === '--port' && i + 1 < argv.length) out.port = Number(argv[++i]);
    else if (a.startsWith('--port=')) out.port = Number(a.slice(7));
    else if (a === '--host' && i + 1 < argv.length) out.host = argv[++i];
    else if (a.startsWith('--host=')) out.host = a.slice(7);
    else if (a === '--code-dirs' && i + 1 < argv.length) out.codeDirs = argv[++i];
    else if (a.startsWith('--code-dirs=')) out.codeDirs = a.slice(12);
    else if (a === '--claude-tokens') out.claudeTokens = true;
    else if (a === '--session-dir' && i + 1 < argv.length) (out.sessionDirs ||= []).push(argv[++i]);
    else if (a.startsWith('--session-dir=')) (out.sessionDirs ||= []).push(a.slice(14));
    else if (a === '--no-auto-songs') out.autoSongs = false;
    else if (a === '--help' || a === '-h') out.help = true;
  }
  return out;
}

function printHelp() {
  console.log(`gantt-tracker - Live parallel Gantt & swarm dashboard server

Usage:
  gantt-tracker [--root <dir>] [--port <n>] [--host <ip>] [--code-dirs <d1,d2>]
                [--claude-tokens [--session-dir <dir>]...] [--no-auto-songs]

Options:
  --root <dir>       Repository root containing .tracker/ (env: TRACKER_ROOT, default: cwd)
  --port <n>         HTTP port (env: TRACKER_PORT, default: 4780; 0 for ephemeral)
  --host <ip>        Bind address (env: TRACKER_HOST, default: 127.0.0.1)
  --code-dirs <list> Comma-separated dirs for LOC scan (env: TRACKER_CODE_DIRS)
  --claude-tokens    Poll Claude Code transcripts in-process (agents.map.json + --session-dir)
                     and write .tracker/tokens/*.json + token-timeline.jsonl (best-effort)
  --session-dir <d>  Claude Code session dir to auto-discover subagent transcripts (repeatable)
  --no-auto-songs    Do not auto-render out/songs/*.wav on phase/final completion
                     (env: TRACKER_AUTO_SONGS=0)
Env: TRACKER_CACHE_TTL=5m|1h (cache-write x1.25|x2.0), TRACKER_CACHE_WRITE_MULT=<n>,
     TRACKER_SONG_DEBOUNCE_MS (default 30000)
  -h, --help         Show this help`);
}

let isMain = false;
try {
  if (process.argv[1]) {
    isMain = realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url));
  }
} catch { isMain = false; }

if (isMain) {
  const cli = parseArgs(process.argv.slice(2));
  if (cli.help) {
    printHelp();
    process.exit(0);
  }
  process.on('uncaughtException', e => log('uncaught', e?.stack || e));
  process.on('unhandledRejection', e => log('unhandled', e?.stack || e));
  const instance = createTrackerServer(cli);
  instance.server.on('error', e => { log('server error', e.message); process.exit(1); });
  const bound = await instance.start();
  log(`gantt-swarm-tracker listening on http://${bound.host}:${bound.port}/ root=${bound.root}`);
}
