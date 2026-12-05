// composer.mjs — pure, isomorphic agent-activity composer (no DOM, no Web Audio, zero deps).
// compose(timeline, config, { from, to, seed, speed, origin }) -> sorted note events
//   [{ t, dur, midi, vel, voice, pan, motif, ch, agent, bright, rev, cutoff }]
// t / dur are in music seconds relative to `origin` (default `from`); `speed` is real ms per
// music second (1000 = real time; larger compresses history into a shorter song).
// Shared by the browser Sound Studio (live sliding window) and bin/song.mjs (offline render).

export const ROOT_NOTES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];

export const SCALES = {
  // Western
  major: { name: 'Major (Ionian)', group: 'Western', intervals: [0, 2, 4, 5, 7, 9, 11] },
  minor: { name: 'Natural Minor (Aeolian)', group: 'Western', intervals: [0, 2, 3, 5, 7, 8, 10] },
  dorian: { name: 'Dorian', group: 'Western', intervals: [0, 2, 3, 5, 7, 9, 10] },
  lydian: { name: 'Lydian', group: 'Western', intervals: [0, 2, 4, 6, 7, 9, 11] },
  mixolydian: { name: 'Mixolydian', group: 'Western', intervals: [0, 2, 4, 5, 7, 9, 10] },
  harmonic_minor: { name: 'Harmonic Minor', group: 'Western', intervals: [0, 2, 3, 5, 7, 8, 11] },
  pentatonic_major: { name: 'Pentatonic Major', group: 'Western', intervals: [0, 2, 4, 7, 9] },
  pentatonic_minor: { name: 'Pentatonic Minor', group: 'Western', intervals: [0, 3, 5, 7, 10] },

  // East Asian
  hirajoshi: { name: 'Hirajoshi (Japan)', group: 'East Asian', intervals: [0, 2, 3, 7, 8] },
  in_sen: { name: 'In Sen (Japan)', group: 'East Asian', intervals: [0, 1, 5, 7, 10] },
  yo: { name: 'Yo Scale (Japan)', group: 'East Asian', intervals: [0, 2, 5, 7, 9] },
  gong: { name: 'Gong Pentatonic (China)', group: 'East Asian', intervals: [0, 2, 4, 7, 9] },
  pelog: { name: 'Pelog (Indonesia)', group: 'East Asian', intervals: [0, 1, 3, 7, 8] },

  // Middle Eastern (supports microtonal float semitones)
  hijaz: { name: 'Hijaz', group: 'Middle Eastern', intervals: [0, 1, 4, 5, 7, 8, 11] },
  maqam_bayati: { name: 'Maqam Bayati (Microtonal)', group: 'Middle Eastern', intervals: [0, 1.5, 3, 5, 7, 8.5, 10] },
  maqam_rast: { name: 'Maqam Rast (Microtonal)', group: 'Middle Eastern', intervals: [0, 2, 3.5, 5, 7, 9, 10.5] },
  double_harmonic: { name: 'Double Harmonic (Byzantine)', group: 'Middle Eastern', intervals: [0, 1, 4, 5, 7, 8, 11] },

  // Rich / Exotic / Eastern European
  hungarian_minor: { name: 'Hungarian Minor', group: 'Rich & Exotic', intervals: [0, 2, 3, 6, 7, 8, 11] },
  enigmatic: { name: 'Enigmatic', group: 'Rich & Exotic', intervals: [0, 1, 4, 6, 8, 10, 11] },
  prometheus: { name: 'Prometheus (Scriabin)', group: 'Rich & Exotic', intervals: [0, 2, 4, 6, 9, 10] },
  whole_tone: { name: 'Whole Tone', group: 'Rich & Exotic', intervals: [0, 2, 4, 6, 8, 10] },
  octatonic: { name: 'Octatonic (Half-Whole Dim)', group: 'Rich & Exotic', intervals: [0, 2, 3, 5, 6, 8, 9, 11] },
};

export const EPISODES = {
  magnetosphere: {
    id: 'magnetosphere',
    name: 'Earth Magnetosphere / VLF Chorus',
    badge: '1970s VLF',
    desc: 'Descending whistler sweeps, dawn chorus chirps, 7.83 Hz Schumann pulse & cosmic hiss.',
    scale: 'prometheus',
    root: 'D',
    octave: 4,
    tempo: 72,
    mix: { melody: 0.25, bubbles: 0.12, magnetosphere: 0.85, drone: 0.58 },
    reactivity: 0.78,
  },
  glass_minimal: {
    id: 'glass_minimal',
    name: '1970s Minimalist Glass Arpeggios',
    badge: '3+3+2 / 4+3',
    desc: 'Additive rhythmic cells per active agent tier: pro/opus bass, flash/sonnet mid, flash_lite/haiku shimmer.',
    scale: 'lydian',
    root: 'C',
    octave: 4,
    tempo: 116,
    mix: { melody: 0.86, bubbles: 0.08, magnetosphere: 0.14, drone: 0.45 },
    reactivity: 0.82,
  },
  asmr_bubbles: {
    id: 'asmr_bubbles',
    name: 'ASMR Water & Bubbles',
    badge: 'HYDRO BED',
    desc: 'LFO-filtered brown/pink water bed with stereo-panned bubble & gurgle drops.',
    scale: 'pentatonic_major',
    root: 'G',
    octave: 4,
    tempo: 68,
    mix: { melody: 0.22, bubbles: 0.90, magnetosphere: 0.06, drone: 0.32 },
    reactivity: 0.72,
  },
  tron_1977: {
    id: 'tron_1977',
    name: 'Tron 1977 Analog Synth Grid',
    badge: 'ANALOG ARP',
    desc: 'Warm detuned saw/triangle arpeggiator through resonant lowpass + sub-bass fifth drone.',
    scale: 'dorian',
    root: 'A',
    octave: 3,
    tempo: 108,
    mix: { melody: 0.82, bubbles: 0.06, magnetosphere: 0.22, drone: 0.68 },
    reactivity: 0.80,
  },
  zen_garden: {
    id: 'zen_garden',
    name: 'East Asian Zen & Rain',
    badge: 'KOTO / RAIN',
    desc: 'Hirajoshi / In Sen plucked koto & kalimba partials over soft filtered rain hiss.',
    scale: 'hirajoshi',
    root: 'E',
    octave: 4,
    tempo: 64,
    mix: { melody: 0.76, bubbles: 0.42, magnetosphere: 0.08, drone: 0.42 },
    reactivity: 0.65,
  },
  desert_oud: {
    id: 'desert_oud',
    name: 'Middle Eastern Oud & Drone',
    badge: 'MAQAMAT',
    desc: 'Hijaz / Bayati microtonal plucked resonant strings over a warm root + fifth drone.',
    scale: 'maqam_bayati',
    root: 'D',
    octave: 3,
    tempo: 78,
    mix: { melody: 0.80, bubbles: 0.10, magnetosphere: 0.12, drone: 0.72 },
    reactivity: 0.75,
  },
};

export const BUILTIN_PRESETS = [
  ...Object.values(EPISODES).map(ep => ({
    name: `Episode · ${ep.name}`,
    builtin: true,
    config: {
      episode: ep.id,
      scale: ep.scale,
      root: ep.root,
      octave: ep.octave,
      tempo: ep.tempo,
      reactivity: ep.reactivity,
      mix: { ...ep.mix },
    },
  })),
  {
    name: 'Schumann Deep Space',
    builtin: true,
    config: {
      episode: 'magnetosphere',
      scale: 'whole_tone',
      root: 'F#',
      octave: 3,
      tempo: 56,
      reactivity: 0.85,
      mix: { melody: 0.18, bubbles: 0.05, magnetosphere: 0.95, drone: 0.74 },
    },
  },
  {
    name: 'Maqam Rast Twilight',
    builtin: true,
    config: {
      episode: 'desert_oud',
      scale: 'maqam_rast',
      root: 'C',
      octave: 4,
      tempo: 82,
      reactivity: 0.7,
      mix: { melody: 0.78, bubbles: 0.15, magnetosphere: 0.14, drone: 0.65 },
    },
  },
  {
    name: 'In Sen Rain Meditation',
    builtin: true,
    config: {
      episode: 'zen_garden',
      scale: 'in_sen',
      root: 'A',
      octave: 4,
      tempo: 60,
      reactivity: 0.6,
      mix: { melody: 0.68, bubbles: 0.56, magnetosphere: 0.05, drone: 0.48 },
    },
  },
];

export const DEFAULT_CONFIG = {
  episode: 'glass_minimal', scale: 'lydian', root: 'C', octave: 4, tempo: 116, reactivity: 0.82,
  mix: { melody: 0.86, bubbles: 0.08, magnetosphere: 0.14, drone: 0.45 },
};

/** Resolve a preset name / episode id / partial config into a full composer config. */
export function resolveConfig(cfgOrName, userPresets = []) {
  let c = cfgOrName;
  if (typeof c === 'string') {
    const name = c.trim();
    const lc = name.toLowerCase();
    const p = [...userPresets, ...BUILTIN_PRESETS].find(x => x && x.name && (x.name === name || x.name.toLowerCase() === lc));
    if (p) c = p.config;
    else if (EPISODES[name]) c = { episode: name };
    else c = {};
  }
  c = c && typeof c === 'object' ? c : {};
  const ep = EPISODES[c.episode] || EPISODES[DEFAULT_CONFIG.episode];
  const base = { episode: ep.id, scale: ep.scale, root: ep.root, octave: ep.octave, tempo: ep.tempo, reactivity: ep.reactivity, mix: { ...ep.mix } };
  return {
    ...base,
    scale: SCALES[c.scale] ? c.scale : base.scale,
    root: ROOT_NOTES.includes(c.root) ? c.root : base.root,
    octave: [2, 3, 4, 5].includes(Number(c.octave)) ? Number(c.octave) : base.octave,
    tempo: clampN(Number(c.tempo) || base.tempo, 40, 180),
    reactivity: clampN(Number(c.reactivity ?? base.reactivity), 0, 1),
    mix: { ...base.mix, ...(c.mix && typeof c.mix === 'object' ? c.mix : {}) },
  };
}

// ---------------------------------------------------------------- helpers
function clampN(v, lo, hi) { return Math.max(lo, Math.min(hi, v)); }

/** mulberry32 seeded PRNG -> () => float in [0, 1). */
export function mulberry32(a) {
  let s = a >>> 0;
  return function () {
    s = (s + 0x6D2B79F5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** FNV-1a 32-bit string hash. */
export function hashStr(s) {
  let h = 0x811c9dc5;
  const str = String(s);
  for (let i = 0; i < str.length; i++) { h ^= str.charCodeAt(i); h = Math.imul(h, 0x01000193); }
  return h >>> 0;
}
const mix32 = (a, b) => (Math.imul((a ^ (b + 0x9E3779B9 + (a << 6) + (a >>> 2))) >>> 0, 0x85EBCA6B) ^ b) >>> 0;
const rngFor = (seedH, ...keys) => { let h = seedH; for (const k of keys) h = mix32(h, typeof k === 'number' ? (k | 0) >>> 0 : hashStr(k)); return mulberry32(h); };

/** MIDI number (float for microtonal scales) of a scale degree. */
export function scaleMidi(cfg, degree = 0, octOffset = 0) {
  const sc = SCALES[cfg.scale] || SCALES.lydian;
  const iv = sc.intervals, len = iv.length;
  const rootIdx = Math.max(0, ROOT_NOTES.indexOf(cfg.root));
  const d = Math.round(degree);
  const octShift = Math.floor(d / len);
  const idx = ((d % len) + len) % len;
  return (Number(cfg.octave) + 1 + octOffset + octShift) * 12 + rootIdx + iv[idx];
}
export const midiToHz = m => 440 * Math.pow(2, (m - 69) / 12);

export function modelTier(model) {
  const m = String(model || '').toLowerCase();
  if (/gpt[-_]?oss/.test(m)) return 'gpt_oss';
  for (const f of ['opus', 'sonnet', 'haiku', 'fable', 'mythos']) if (m.includes(f)) return f;
  if (/flash[_-]?lite|\blite\b/.test(m)) return 'flash_lite';
  if (/flash/.test(m)) return 'flash';
  if (/\bpro\b/.test(m)) return 'pro';
  return 'default';
}

// Timbre by model tier (each agent picks a variant from its tier's list by id hash);
// the episode chooses which timbre leads each list.
export const TIER_VOICES = {
  opus: ['fm-brass', 'saw'], sonnet: ['pluck', 'glass', 'fm-bell', 'tri'], haiku: ['bell', 'glass'],
  fable: ['fm-bell', 'fm-brass'], mythos: ['fm-bell', 'bell'], pro: ['saw', 'fm-brass'], flash: ['tri', 'pluck'],
  flash_lite: ['bell', 'glass'], gpt_oss: ['square', 'tri'], default: ['tri', 'pluck'],
};
const EPISODE_LEAD = {
  tron_1977: 'saw', glass_minimal: 'glass', desert_oud: 'pluck', zen_garden: 'pluck', asmr_bubbles: 'glass', magnetosphere: 'fm-bell',
};
function tierVoices(tier, episode) {
  const list = (TIER_VOICES[tier] || TIER_VOICES.default).slice();
  const lead = EPISODE_LEAD[episode];
  if (lead && (tier === 'sonnet' || tier === 'flash' || tier === 'default')) { const i = list.indexOf(lead); if (i > 0) list.splice(i, 1); if (i !== 0) list.unshift(lead); }
  return list;
}
const TIER_OCT = { opus: -1, pro: -1, haiku: 1, flash_lite: 1 };

// Melodic motif cells by role (scale degrees); unknown roles hash into this list.
const ROLE_CELLS = {
  core: [0, 2, 4, 2, 0, 2, 4, 5],
  backend: [0, 2, 4, 2, 0, 2, 4, 5],
  server: [0, 4, 2, 4, 1, 4, 2, 0],
  web: [0, 1, 2, 4, 2, 1, 2, 3],
  ui: [0, 1, 2, 4, 2, 1, 2, 3],
  graphics: [4, 2, 0, 2, 4, 5, 4, 2],
  native: [0, 3, 1, 4, 2, 5, 3, 1],
  desktop: [2, 0, 4, 2, 5, 4, 2, 1],
  tooling: [0, 0, 2, 2, 4, 4, 2, 0],
  qa: [0, 2, 1, 3, 2, 4, 3, 1],
  docs: [4, 3, 2, 1, 2, 3, 4, 2],
  security: [0, 1, 0, 3, 0, 1, 0, 4],
  orchestrator: [0, 4, 7, 4, 2, 4, 0, 4],
  coordinator: [0, 4, 7, 4, 2, 4, 0, 4],
};
const EXTRA_CELLS = [[0, 2, 4, 5, 4, 2, 1, 3], [0, 3, 2, 4, 3, 5, 4, 2], [2, 4, 1, 3, 0, 2, 4, 6], [0, 1, 3, 4, 0, 2, 3, 5]];
const GLASS_CELLS = [[0, 2, 4, 0, 2, 4, 1, 3], [0, 1, 3, 4, 0, 2, 3, 0]];
function roleCell(role, episode, k) {
  if (episode === 'glass_minimal') return GLASS_CELLS[Math.floor(k / 16) % 2];
  return ROLE_CELLS[role] || EXTRA_CELLS[hashStr(role || 'misc') % EXTRA_CELLS.length];
}
const BASS_PROG = [0, 0, 3, 4, 5, 3, 4, 4];

export const MOTIF_NAMES = ['melody', 'bass', 'pad', 'start', 'progress', 'done', 'failed', 'blocked', 'note', 'check-pass', 'check-fail', 'phase', 'texture'];

// ---------------------------------------------------------------- timeline normalization
const tms = t => (typeof t === 'number' ? t : Date.parse(t));
const okMs = v => Number.isFinite(v);

/**
 * Normalize inputs: { events:[{t,agent,state,pct}], checks:[{t,name,status}],
 * phases:[{t,id,status}] or plan-style [{id,status,startedAt,endedAt}], tokens:[{t,agent,in,cacheWrite,cacheRead,out,model}],
 * agents:[{id,model,role}] }.
 */
export function normalizeTimeline(tl = {}) {
  const agents = (Array.isArray(tl.agents) ? tl.agents : []).filter(a => a && a.id != null).map((a, i) => ({ id: String(a.id), model: String(a.model || ''), role: String(a.role || 'misc'), lane: i }));
  const byId = new Map(agents.map(a => [a.id, a]));
  const ensure = (id, model) => {
    id = String(id || 'unknown');
    let a = byId.get(id);
    if (!a) { a = { id, model: String(model || ''), role: 'misc', lane: agents.length }; agents.push(a); byId.set(id, a); }
    else if (!a.model && model) a.model = String(model);
    return a;
  };
  const events = [];
  for (const e of Array.isArray(tl.events) ? tl.events : []) {
    const ms = tms(e?.t);
    if (!okMs(ms)) continue;
    ensure(e.agent);
    events.push({ ms, agent: String(e.agent || 'unknown'), state: String(e.state || 'note'), pct: typeof e.pct === 'number' ? e.pct : null });
  }
  const checks = [];
  for (const c of Array.isArray(tl.checks) ? tl.checks : []) {
    const ms = tms(c?.t);
    if (okMs(ms) && (c.status === 'pass' || c.status === 'fail')) checks.push({ ms, name: String(c.name || ''), status: c.status });
  }
  const phases = [];
  for (const p of Array.isArray(tl.phases) ? tl.phases : []) {
    if (!p) continue;
    if (p.t != null) { const ms = tms(p.t); if (okMs(ms)) phases.push({ ms, id: String(p.id || ''), status: String(p.status || 'active') }); continue; }
    const a = tms(p.startedAt), b = tms(p.endedAt);
    if (okMs(a)) phases.push({ ms: a, id: String(p.id || ''), status: 'active' });
    if (okMs(b)) phases.push({ ms: b, id: String(p.id || ''), status: 'done' });
  }
  const tokens = [];
  for (const r of Array.isArray(tl.tokens) ? tl.tokens : []) {
    const ms = tms(r?.t);
    if (!okMs(ms)) continue;
    const n = v => (Number.isFinite(Number(v)) && Number(v) > 0 ? Number(v) : 0);
    ensure(r.agent, r.model);
    tokens.push({ ms, agent: String(r.agent || 'unknown'), fin: n(r.in) + n(r.cacheWrite), cr: n(r.cacheRead), out: n(r.out) });
  }
  const byMs = (a, b) => a.ms - b.ms;
  events.sort(byMs); checks.sort(byMs); phases.sort(byMs); tokens.sort(byMs);
  // Prefix sums for O(log n) window rates.
  const pOut = new Float64Array(tokens.length + 1), pIn = new Float64Array(tokens.length + 1), pCr = new Float64Array(tokens.length + 1);
  tokens.forEach((r, i) => { pOut[i + 1] = pOut[i] + r.out; pIn[i + 1] = pIn[i] + r.fin; pCr[i + 1] = pCr[i] + r.cr; });
  const tokMs = Float64Array.from(tokens.map(r => r.ms));
  // Per-agent activity intervals (start/progress -> running until done/failed/blocked).
  const states = new Map();
  for (const e of events) {
    if (e.state === 'note') continue;
    if (!states.has(e.agent)) states.set(e.agent, []);
    states.get(e.agent).push([e.ms, e.state === 'start' || e.state === 'progress']);
  }
  const extent = [...events, ...checks, ...phases, ...tokens].reduce((acc, x) => [Math.min(acc[0], x.ms), Math.max(acc[1], x.ms)], [Infinity, -Infinity]);
  return { agents, byId, events, checks, phases, tokens, pOut, pIn, pCr, tokMs, states, from: extent[0], to: extent[1], _norm: true };
}

function upper(arr, v) { let lo = 0, hi = arr.length; while (lo < hi) { const m = (lo + hi) >> 1; if (arr[m] <= v) lo = m + 1; else hi = m; } return lo; }
function windowSums(T, a, b) { const i = upper(T.tokMs, a), j = upper(T.tokMs, b); return { out: T.pOut[j] - T.pOut[i], fin: T.pIn[j] - T.pIn[i], cr: T.pCr[j] - T.pCr[i], i, j }; }
function isActive(T, agent, ms) {
  const s = T.states.get(agent); if (!s) return false;
  let lo = 0, hi = s.length; while (lo < hi) { const m = (lo + hi) >> 1; if (s[m][0] <= ms) lo = m + 1; else hi = m; }
  return lo > 0 && s[lo - 1][1];
}
function transposeAt(T, ms) {
  let c = 0;
  for (const p of T.phases) { if (p.ms > ms) break; c++; }
  const x = (c * 5) % 12;
  return x > 6 ? x - 12 : x;
}
function foldMidi(m, lo = 33, hi = 98) { while (m < lo) m += 12; while (m > hi) m -= 12; return m; }

// ---------------------------------------------------------------- compose
/**
 * @param timeline raw or normalized timeline (see normalizeTimeline)
 * @param config   sound-studio config {episode, scale, root, octave, tempo, reactivity, mix}
 * @param opts     {from, to (ms or ISO), seed, speed=1000 (real ms per music s), origin=from,
 *                  refOutPerMin=12000, refInPerMin=80000, textures=true, maxNotes=200000}
 */
export function compose(timeline, config = {}, opts = {}) {
  const T = timeline && timeline._norm ? timeline : normalizeTimeline(timeline);
  const cfg = resolveConfig(config);
  const from = tms(opts.from ?? T.from), to = tms(opts.to ?? T.to);
  if (!okMs(from) || !okMs(to) || to <= from) return [];
  const speed = Number(opts.speed) > 0 ? Number(opts.speed) : 1000;
  const origin = okMs(tms(opts.origin)) ? tms(opts.origin) : from;
  const seedH = hashStr(String(opts.seed ?? 1));
  const refOut = Number(opts.refOutPerMin) > 0 ? Number(opts.refOutPerMin) : 12000;
  const refIn = Number(opts.refInPerMin) > 0 ? Number(opts.refInPerMin) : 80000;
  const maxNotes = Number(opts.maxNotes) > 0 ? Number(opts.maxNotes) : 200000;
  const textures = opts.textures !== false;
  const react = cfg.reactivity;
  const step = 60 / cfg.tempo / 2; // eighth notes, music seconds
  const stepReal = step * speed;
  const W = Math.max(60000, 4 * stepReal);
  const toMusic = ms => (ms - origin) / speed;
  const len = (SCALES[cfg.scale] || SCALES.lydian).intervals.length;
  const nLanes = Math.max(1, T.agents.length);
  const laneOf = id => (T.byId.get(id)?.lane ?? (hashStr(id) % nLanes));
  const panOf = id => (nLanes <= 1 ? 0 : +(-0.8 + 1.6 * laneOf(id) / (nLanes - 1)).toFixed(3));
  const agentOf = id => T.byId.get(id) || { id, model: '', role: 'misc', lane: laneOf(id) };
  const voiceOf = a => { const list = tierVoices(modelTier(a.model), cfg.episode); return a.id ? list[hashStr(a.id) % list.length] : list[0]; };
  const baseDegOf = id => hashStr(id) % len;
  const notes = [];
  const push = n => { if (notes.length < maxNotes) notes.push(n); };
  const rateCtx = ms => {
    const w = windowSums(T, ms - W, ms);
    const perMin = 60000 / W;
    const outRate = w.out * perMin, inRate = w.fin * perMin;
    const prev = windowSums(T, ms - 2 * W, ms - W);
    const prevOut = prev.out * perMin;
    const nOut = clampN(Math.log1p(outRate) / Math.log1p(refOut), 0, 1);
    const nIn = clampN(Math.log1p(inRate) / Math.log1p(refIn), 0, 1);
    const ratio = (w.cr + w.fin) > 0 ? w.cr / (w.cr + w.fin) : 0;
    const slope = outRate > prevOut * 1.15 + 50 ? 1 : outRate < prevOut * 0.85 - 50 ? -1 : 0;
    return { w, outRate, inRate, nOut, nIn, ratio, slope };
  };

  // ---- grid-driven layers: melody (output rate), bass/pad (input rate), textures
  const k0 = Math.ceil((from - origin) / stepReal - 1e-9);
  for (let k = k0; ; k++) {
    const ms = origin + k * stepReal;
    if (ms >= to) break;
    if (ms < from) continue;
    const t = +(toMusic(ms)).toFixed(6);
    const R = rngFor(seedH, 'grid', k);
    const rGate = R(), rDeg = R(), rVoice = R(), rVel = R(), rOrn = R(), rTex = R(), rTex2 = R();
    const rc = rateCtx(ms);
    const tr = transposeAt(T, ms);
    const bright = +(0.25 + 0.75 * rc.ratio).toFixed(3);
    const rev = +(0.12 + 0.6 * rc.ratio).toFixed(3);
    // Melody: density + register follow output-token rate; contour follows its slope.
    const p = Math.min(1, 0.04 + 0.9 * rc.nOut * (0.55 + 0.45 * react) + (k % 8 === 0 && rc.nOut > 0 ? 0.05 : 0));
    if (rGate < p) {
      // Voice: weighted by each agent's output in the window, else any running agent.
      let agentId = null;
      if (rc.w.out > 0) {
        let target = rVoice * rc.w.out;
        for (let i = rc.w.i; i < rc.w.j; i++) { target -= T.tokens[i].out; if (target <= 0) { agentId = T.tokens[i].agent; break; } }
        if (!agentId && rc.w.j > rc.w.i) agentId = T.tokens[rc.w.j - 1].agent;
      }
      if (!agentId) {
        const act = T.agents.filter(a => isActive(T, a.id, ms));
        if (act.length) agentId = act[Math.floor(rVoice * act.length)].id;
      }
      const a = agentId ? agentOf(agentId) : { id: '_ambient', model: '', role: 'misc', lane: 0 };
      const tier = modelTier(a.model);
      const cell = roleCell(a.role, cfg.episode, k);
      const register = Math.floor(rc.nOut * len * 1.5);
      const contour = rc.slope * (k % 4);
      const deg = register + cell[k % cell.length] + contour + (rDeg < 0.12 ? 1 : 0);
      const midi = foldMidi(scaleMidi(cfg, deg, TIER_OCT[tier] || 0) + tr, 45, 96);
      push({ t, dur: +(step * (rOrn < 0.25 ? 2 : 1) * 0.92).toFixed(4), midi, vel: +(0.42 + 0.38 * rc.nOut + 0.15 * rVel).toFixed(3), voice: a.id === '_ambient' ? voiceOf({ id: '', model: '' }) : voiceOf(a), pan: a.id === '_ambient' ? 0 : panOf(a.id), motif: 'melody', ch: 'melody', agent: a.id === '_ambient' ? null : a.id, bright, rev });
    }
    const anyActivity = rc.nIn > 0.02 || rc.nOut > 0.02 || T.agents.some(a => isActive(T, a.id, ms));
    // Bass: every half bar; register + cutoff from input+cacheWrite rate.
    if (k % 4 === 0 && (anyActivity || k % 8 === 0)) {
      const prog = BASS_PROG[Math.floor(k / 8) % BASS_PROG.length];
      const midi = foldMidi(scaleMidi(cfg, prog + (rc.nIn > 0.66 ? 2 : 0), -2 + (rc.nIn > 0.5 ? 1 : 0)) + tr, 28, 60);
      push({ t, dur: +(step * 3.6).toFixed(4), midi, vel: +(anyActivity ? 0.45 + 0.4 * rc.nIn : 0.25).toFixed(3), voice: 'bass', pan: 0, motif: 'bass', ch: 'drone', agent: null, bright, rev: +(rev * 0.4).toFixed(3), cutoff: Math.round(160 + 2600 * rc.nIn) });
    }
    // Pad: every two bars, chord voiced by input rate, filter opens with it.
    if (k % 16 === 0) {
      const prog = BASS_PROG[Math.floor(k / 8) % BASS_PROG.length];
      const oct = -1 + (rc.nIn > 0.55 ? 1 : 0);
      for (const d of [0, 2, 4]) {
        push({ t, dur: +(step * 16).toFixed(4), midi: foldMidi(scaleMidi(cfg, prog + d, oct) + tr, 40, 84), vel: +(0.22 + 0.25 * rc.nIn).toFixed(3), voice: 'pad', pan: d === 0 ? 0 : d === 2 ? -0.35 : 0.35, motif: 'pad', ch: 'drone', agent: null, bright, rev: +(0.3 + rev * 0.6).toFixed(3), cutoff: Math.round(300 + 3200 * rc.nIn) });
      }
    }
    // Episode textures (offline renders; live mode keeps its own texture loops).
    if (textures) {
      const act = Math.max(rc.nOut, rc.nIn);
      if (cfg.mix.magnetosphere > 0.02 && rTex < (0.01 + 0.05 * act) * (cfg.mix.magnetosphere + 0.2)) {
        push({ t, dur: +(0.8 + rTex2 * 1.0).toFixed(3), midi: 100 + Math.round(rTex2 * 6), vel: 0.35, voice: 'whistler', pan: +((rTex2 - 0.5) * 1.2).toFixed(3), motif: 'texture', ch: 'magnetosphere', agent: null, bright, rev: 0.6 });
      }
      if (cfg.mix.bubbles > 0.02 && rTex2 < (0.015 + 0.12 * act) * (cfg.mix.bubbles + 0.15)) {
        push({ t, dur: +(0.07 + rTex * 0.05).toFixed(3), midi: 60 + Math.round(rTex * 10), vel: 0.4, voice: 'bubble', pan: +((rTex - 0.5) * 1.4).toFixed(3), motif: 'texture', ch: 'bubbles', agent: null, bright, rev: 0.25 });
      }
    }
  }

  // ---- event motifs
  const evNote = (base, o) => push({ agent: null, bright: 0.6, rev: 0.35, ...base, ...o });
  T.events.forEach((e, idx) => {
    if (e.ms < from || e.ms >= to) return;
    const t = +toMusic(e.ms).toFixed(6);
    const a = agentOf(e.agent);
    const tier = modelTier(a.model);
    const oct = TIER_OCT[tier] || 0;
    const tr = transposeAt(T, e.ms);
    const deg = baseDegOf(a.id);
    const v = voiceOf(a);
    const R = rngFor(seedH, 'ev', `${e.ms}|${e.agent}|${e.state}`);
    const jitter = R() * 0.02;
    const base = { voice: v, pan: panOf(a.id), agent: a.id, ch: 'melody' };
    const s = Math.max(step / 2, 0.06);
    if (e.state === 'start') {
      [0, 1, 2].forEach(i => evNote(base, { t: +(t + jitter + i * s).toFixed(6), dur: +(s * 1.6).toFixed(4), midi: foldMidi(scaleMidi(cfg, deg + i * 2, oct) + tr), vel: 0.6 + i * 0.08, motif: 'start' }));
    } else if (e.state === 'progress') {
      const stepDeg = e.pct != null ? Math.floor(e.pct / 25) : 1;
      evNote(base, { t: +(t + jitter).toFixed(6), dur: +(s * 1.5).toFixed(4), midi: foldMidi(scaleMidi(cfg, deg + 1 + stepDeg, oct) + tr), vel: 0.5, motif: 'progress' });
    } else if (e.state === 'done') {
      [4, 2, 0, len].forEach((d, i) => evNote(base, { t: +(t + jitter + i * s).toFixed(6), dur: +(s * (i === 3 ? 4 : 1.8)).toFixed(4), midi: foldMidi(scaleMidi(cfg, d, oct) + tr), vel: 0.65, motif: 'done', rev: 0.5 }));
    } else if (e.state === 'failed') {
      const m = foldMidi(scaleMidi(cfg, 1, -1) + tr, 45, 80);
      evNote(base, { t: +(t + jitter).toFixed(6), dur: +(s * 2).toFixed(4), midi: m, vel: 0.75, motif: 'failed' });
      evNote(base, { t: +(t + jitter + s * 2).toFixed(6), dur: +(s * 3).toFixed(4), midi: m - 1, vel: 0.75, motif: 'failed' });
      evNote(base, { t: +(t + jitter).toFixed(6), dur: 0.35, midi: 31, vel: 0.9, voice: 'thud', ch: 'drone', motif: 'failed', rev: 0.1 });
    } else if (e.state === 'blocked') {
      const r = foldMidi(scaleMidi(cfg, 0, -1) + tr, 40, 72);
      [0, 5, 7].forEach(iv => evNote(base, { t: +(t + jitter).toFixed(6), dur: +(step * 12).toFixed(4), midi: r + iv, vel: 0.35, voice: 'drone', ch: 'drone', motif: 'blocked', rev: 0.5 }));
    } else {
      evNote(base, { t: +(t + jitter).toFixed(6), dur: 0.04, midi: 96, vel: 0.22, voice: 'tick', motif: 'note', rev: 0.15 });
    }
  });
  T.checks.forEach((c, idx) => {
    if (c.ms < from || c.ms >= to) return;
    const t = +toMusic(c.ms).toFixed(6);
    const tr = transposeAt(T, c.ms);
    const pan = +(((hashStr(c.name) % 100) / 100 - 0.5) * 1.2).toFixed(3);
    if (c.status === 'pass') {
      [4, 7].forEach((d, i) => push({ t: +(t + i * 0.09).toFixed(6), dur: 0.9, midi: foldMidi(scaleMidi(cfg, d, 1) + tr), vel: 0.45, voice: 'chime', pan, motif: 'check-pass', ch: 'melody', agent: null, bright: 0.9, rev: 0.55 }));
    } else {
      push({ t, dur: 0.32, midi: 40 + (idx % 3), vel: 0.55, voice: 'buzz', pan, motif: 'check-fail', ch: 'melody', agent: null, bright: 0.3, rev: 0.1 });
    }
  });
  T.phases.forEach(p => {
    if (p.ms < from || p.ms >= to) return;
    const t = +toMusic(p.ms).toFixed(6);
    const tr = transposeAt(T, p.ms); // includes this change: the new key, a fourth up
    [0, 2, 4, 7].forEach((d, i) => push({ t: +(t + i * 0.03).toFixed(6), dur: +(step * 8).toFixed(4), midi: foldMidi(scaleMidi(cfg, d, 0) + tr, 48, 88), vel: 0.4, voice: 'pad', pan: [-0.4, -0.1, 0.1, 0.4][i], motif: 'phase', ch: 'drone', agent: null, bright: 0.8, rev: 0.7, cutoff: 3200 }));
  });

  notes.sort((a, b) => a.t - b.t || a.midi - b.midi || (a.voice < b.voice ? -1 : a.voice > b.voice ? 1 : 0) || (a.motif < b.motif ? -1 : a.motif > b.motif ? 1 : 0));
  return notes;
}

/** Summarize note events: counts per voice / motif / channel. */
export function noteStats(notes) {
  const byVoice = {}, byMotif = {}, byCh = {};
  for (const n of notes) { byVoice[n.voice] = (byVoice[n.voice] || 0) + 1; byMotif[n.motif] = (byMotif[n.motif] || 0) + 1; byCh[n.ch] = (byCh[n.ch] || 0) + 1; }
  return { total: notes.length, byVoice, byMotif, byCh };
}
