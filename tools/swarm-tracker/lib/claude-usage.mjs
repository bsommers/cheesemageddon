// Claude Code transcript usage collector (zero-dep).
// Reads ONLY usage numbers + model + timestamp + message id from JSONL transcripts. Message
// content is never copied into any output: each line is parsed and only whitelisted fields kept.
import { promises as fsp } from 'node:fs';
import { join, resolve } from 'node:path';

const MAX_LINE = 8 * 1024 * 1024;
const num = v => (typeof v === 'number' && Number.isFinite(v) && v > 0 ? Math.round(v) : 0);

/** Extract a usage record from one parsed JSONL entry, or null. Whitelist only. */
export function usageRecord(e) {
  if (!e || typeof e !== 'object') return null;
  const m = e.message;
  // Claude Code format: { timestamp, uuid, message: { id, model, usage: {...} } }
  if (m && typeof m === 'object' && m.usage && typeof m.usage === 'object') {
    const u = m.usage;
    const cc = u.cache_creation && typeof u.cache_creation === 'object' ? u.cache_creation : {};
    const t = typeof e.timestamp === 'string' && !Number.isNaN(Date.parse(e.timestamp)) ? new Date(Date.parse(e.timestamp)).toISOString() : null;
    const id = typeof m.id === 'string' ? m.id : (typeof e.uuid === 'string' ? e.uuid : null);
    const model = typeof m.model === 'string' && !m.model.startsWith('<') ? m.model.slice(0, 120) : '';
    return {
      id, t,
      in: num(u.input_tokens),
      cacheWrite: num(u.cache_creation_input_tokens),
      cacheWrite5m: num(cc.ephemeral_5m_input_tokens),
      cacheWrite1h: num(cc.ephemeral_1h_input_tokens),
      cacheRead: num(u.cache_read_input_tokens),
      out: num(u.output_tokens),
      model,
    };
  }
  // Flat (Antigravity-style) format: { input_tokens, cache_read_tokens, output_tokens, model }
  if (typeof e.input_tokens === 'number' || typeof e.output_tokens === 'number' || typeof e.cache_read_tokens === 'number') {
    const t = typeof e.timestamp === 'string' && !Number.isNaN(Date.parse(e.timestamp)) ? new Date(Date.parse(e.timestamp)).toISOString()
      : typeof e.t === 'string' && !Number.isNaN(Date.parse(e.t)) ? new Date(Date.parse(e.t)).toISOString() : null;
    return {
      id: null, t,
      in: num(e.input_tokens), cacheWrite: num(e.cache_creation_input_tokens), cacheWrite5m: 0, cacheWrite1h: 0,
      cacheRead: num(e.cache_read_tokens ?? e.cache_read_input_tokens), out: num(e.output_tokens),
      model: typeof e.model === 'string' ? e.model.slice(0, 120) : '',
    };
  }
  return null;
}

/**
 * Incremental parser. cache: Map(path -> state). Appended bytes are read from the previous
 * offset; a shrunk/replaced file is re-read from zero. Returns { recs, model } where recs are
 * deduped by message id (last occurrence wins: split content blocks repeat the usage).
 */
export async function parseTranscriptUsage(path, cache = new Map()) {
  let st;
  try { st = await fsp.stat(path); } catch { return null; }
  if (!st.isFile()) return null;
  let s = cache.get(path);
  if (!s || st.size < s.offset || (st.ino && s.ino && st.ino !== s.ino)) {
    s = { offset: 0, ino: st.ino, byId: new Map(), anon: [], lastModel: '', seq: 0, version: 0 };
    cache.set(path, s);
  }
  if (st.size > s.offset) {
    const fh = await fsp.open(path, 'r');
    try {
      const len = st.size - s.offset;
      const buf = Buffer.allocUnsafe(len);
      const { bytesRead } = await fh.read(buf, 0, len, s.offset);
      const data = buf.subarray(0, bytesRead);
      const lastNl = data.lastIndexOf(10);
      if (lastNl >= 0) {
        const chunk = data.subarray(0, lastNl + 1).toString('utf8');
        s.offset += lastNl + 1;
        for (const line of chunk.split('\n')) {
          if (!line || line.length > MAX_LINE) continue;
          if (!line.includes('usage') && !line.includes('input_tokens') && !line.includes('output_tokens')) continue;
          let e;
          try { e = JSON.parse(line); } catch { continue; }
          const r = usageRecord(e);
          e = null;
          if (!r) continue;
          r.seq = s.seq++;
          if (r.id) {
            const prev = s.byId.get(r.id);
            if (prev) r.seq = prev.seq;
            s.byId.set(r.id, r);
          } else s.anon.push(r);
          if (r.model) s.lastModel = r.model;
        }
        s.version++;
      }
    } finally { await fh.close(); }
  }
  if (s.cachedVersion !== s.version) {
    s.recs = [...s.byId.values(), ...s.anon].sort((a, b) => a.seq - b.seq);
    s.cachedVersion = s.version;
  }
  return { recs: s.recs, model: s.lastModel };
}

/** Totals in the tokens/<agent>.json format (input includes cacheWrite). */
export function summarize(agent, recs) {
  let i = 0, cw = 0, cw5 = 0, cw1 = 0, cr = 0, o = 0, peak = 0, last = 0, model = '';
  let firstT = null, lastT = null;
  for (const r of recs) {
    i += r.in; cw += r.cacheWrite; cw5 += r.cacheWrite5m || 0; cw1 += r.cacheWrite1h || 0; cr += r.cacheRead; o += r.out;
    const ctx = r.in + r.cacheWrite + r.cacheRead;
    last = ctx; if (ctx > peak) peak = ctx;
    if (r.model) model = r.model;
    if (r.t) { if (!firstT || r.t < firstT) firstT = r.t; if (!lastT || r.t > lastT) lastT = r.t; }
  }
  const doc = {
    agent, input: i + cw, cacheWrite: cw, cacheRead: cr, output: o, turns: recs.length,
    contextUsed: last, contextPeak: peak, model, firstT, lastT,
  };
  if (cw5 || cw1) { doc.cacheWrite5m = cw5; doc.cacheWrite1h = cw1; }
  return doc;
}

export const safeId = id => String(id).replace(/[^\w.-]/g, '_').slice(0, 120) || '_';

/** Read .tracker/agents.map.json -> Map(agentId -> absolute transcript path). */
export async function readAgentMap(root) {
  const out = new Map();
  let raw;
  try { raw = JSON.parse(await fsp.readFile(join(root, '.tracker', 'agents.map.json'), 'utf8')); } catch { return out; }
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return out;
  for (const [id, v] of Object.entries(raw)) {
    const p = typeof v === 'string' ? v : v && typeof v === 'object' && typeof v.transcript === 'string' ? v.transcript : null;
    if (id && p) out.set(String(id), resolve(root, p));
  }
  return out;
}

/** Discover subagent transcripts in a Claude Code session dir (tasks/*.output, subagents/agent-*.jsonl). */
export async function discoverSessionTranscripts(sessionDir) {
  const found = [];
  const add = async (dir, re) => {
    let ents; try { ents = await fsp.readdir(dir); } catch { return; }
    for (const name of ents.sort()) {
      const m = re.exec(name);
      if (!m) continue;
      found.push({ key: m[1], path: join(dir, name) });
    }
  };
  await add(join(sessionDir, 'tasks'), /^([A-Za-z0-9_-]+)\.output$/);
  await add(join(sessionDir, 'subagents'), /^agent-([A-Za-z0-9_-]+)\.jsonl$/);
  return found;
}

async function realOr(p) { try { return await fsp.realpath(p); } catch { return resolve(p); } }

async function writeIfChanged(file, text, lastWritten) {
  if (lastWritten.get(file) === text) return false;
  try { if ((await fsp.readFile(file, 'utf8')) === text) { lastWritten.set(file, text); return false; } } catch { /* new */ }
  const tmp = file + '.tmp.' + process.pid;
  await fsp.writeFile(tmp, text);
  await fsp.rename(tmp, file);
  lastWritten.set(file, text);
  return true;
}

/**
 * Create a collector bound to a project root. sync() writes tokens/<agent>.json and
 * token-timeline.jsonl and returns a summary. Safe to call repeatedly (incremental).
 */
export function createCollector({ root, sessionDirs = [] } = {}) {
  const ROOT = resolve(root || process.cwd());
  const TRK = join(ROOT, '.tracker');
  const cache = new Map();
  const lastWritten = new Map();

  async function sources() {
    const map = await readAgentMap(ROOT);
    const byReal = new Map();
    const list = [];
    for (const [agent, p] of map) {
      const real = await realOr(p);
      byReal.set(real, agent);
      list.push({ agent, path: p });
    }
    const used = new Set(map.keys());
    for (const dir of sessionDirs) {
      for (const f of await discoverSessionTranscripts(resolve(dir))) {
        const real = await realOr(f.path);
        if (byReal.has(real)) continue;
        const base = 'sub-' + f.key.slice(0, 8);
        let agent = base;
        let n = 2;
        while (used.has(agent)) agent = base + '-' + n++;
        used.add(agent);
        byReal.set(real, agent);
        list.push({ agent, path: f.path });
      }
    }
    return list;
  }

  async function sync() {
    const list = await sources();
    const timeline = [];
    const agents = [];
    await fsp.mkdir(join(TRK, 'tokens'), { recursive: true });
    for (const { agent, path } of list) {
      const parsed = await parseTranscriptUsage(path, cache);
      if (!parsed || !parsed.recs.length) continue;
      const doc = summarize(agent, parsed.recs);
      await writeIfChanged(join(TRK, 'tokens', safeId(agent) + '.json'), JSON.stringify(doc) + '\n', lastWritten);
      agents.push(doc);
      for (const r of parsed.recs) {
        if (!r.t) continue;
        timeline.push({ t: r.t, in: r.in, cacheWrite: r.cacheWrite, cacheRead: r.cacheRead, out: r.out, model: r.model, agent });
      }
    }
    timeline.sort((a, b) => (a.t < b.t ? -1 : a.t > b.t ? 1 : a.agent < b.agent ? -1 : a.agent > b.agent ? 1 : 0));
    if (list.length) {
      await writeIfChanged(join(TRK, 'token-timeline.jsonl'), timeline.map(r => JSON.stringify(r)).join('\n') + (timeline.length ? '\n' : ''), lastWritten);
    }
    return { agents, records: timeline.length, sources: list.length };
  }

  return { sync, root: ROOT, sources };
}

