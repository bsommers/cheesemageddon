// Model pricing, tier resolution and context windows (pure, zero-dep).
// Prices are USD per 1M tokens: { in, cache (cache read), out }.
// Cache WRITES are billed at input price x cacheWriteMult (2.0 = 1-hour TTL, 1.25 = 5-minute TTL).

export const PRICING_AS_OF = '2026-11-03';
export const PRICING_NOTE = 'est., API list price';
export const DEFAULT_CACHE_WRITE_MULT = 2.0;
export const CACHE_WRITE_MULT_5M = 1.25;
export const CACHE_WRITE_MULT_1H = 2.0;

// Versioned Claude entries: family -> [[major, minor, price], ...] (sorted descending by version).
const CLAUDE = {
  sonnet: [
    [5, 5, { in: 2, cache: 0.10, out: 10 }],
    [5, 0, { in: 2, cache: 0.10, out: 10 }],
    [4, 6, { in: 3, cache: 0.30, out: 15 }],
    [4, 5, { in: 3, cache: 0.30, out: 15 }],
    [4, 0, { in: 3, cache: 0.30, out: 15 }],
    [3, 7, { in: 3, cache: 0.30, out: 15 }],
    [3, 5, { in: 3, cache: 0.30, out: 15 }],
  ],
  opus: [
    [5, 5, { in: 4, cache: 0.20, out: 20 }],
    [5, 0, { in: 5, cache: 0.50, out: 25 }],
    [4, 8, { in: 5, cache: 0.50, out: 25 }],
    [4, 7, { in: 5, cache: 0.50, out: 25 }],
    [4, 6, { in: 5, cache: 0.50, out: 25 }],
    [4, 5, { in: 5, cache: 0.50, out: 25 }],
    [4, 1, { in: 15, cache: 1.50, out: 75 }],
    [4, 0, { in: 15, cache: 1.50, out: 75 }],
    [3, 0, { in: 15, cache: 1.50, out: 75 }],
  ],
  fable: [
    [5, 2, { in: 8, cache: 0.20, out: 40 }],
    [5, 1, { in: 10, cache: 1.00, out: 50 }],
    [5, 0, { in: 10, cache: 1.00, out: 50 }],
  ],
  mythos: [
    [5, 2, { in: 8, cache: 0.20, out: 40 }],
  ],
  haiku: [
    [5, 5, { in: 0.10, cache: 0.01, out: 0.50 }],
    [4, 5, { in: 1, cache: 0.10, out: 5 }],
    [3, 5, { in: 0.80, cache: 0.08, out: 4 }],
    [3, 0, { in: 0.25, cache: 0.03, out: 1.25 }],
  ],
};
// Bare family label (plan.json "model": "sonnet") -> current generation.
const CURRENT = { sonnet: [5, 5], opus: [5, 5], fable: [5, 2], mythos: [5, 2], haiku: [5, 5] };

// Non-Claude tiers kept from the original table.
const OTHER = {
  pro: { in: 1.25, cache: 0.3125, out: 10.00 },
  flash_lite: { in: 0.10, cache: 0.025, out: 0.40 },
  flash: { in: 0.30, cache: 0.075, out: 2.50 },
  gpt_oss: { in: 0.15, cache: 0.0375, out: 0.60 },
};

const FAMILIES = Object.keys(CLAUDE);

/** Parse a Claude model id/label into { family, major, minor } (major/minor null for bare labels). */
export function parseClaudeModel(raw) {
  const m = String(raw || '').toLowerCase().replace(/\[[^\]]*\]/g, '').trim();
  if (!m) return null;
  // New style: claude-sonnet-5-5, sonnet-4-6, claude-opus-4-20250514, opus-5
  let r = /(opus|sonnet|haiku|fable|mythos)[-_. ]?(\d{1,2})(?!\d)(?:[-_.](\d{1,2})(?!\d))?/.exec(m);
  if (r) return { family: r[1], major: Number(r[2]), minor: r[3] != null ? Number(r[3]) : 0 };
  // Old style: claude-3-5-sonnet-20241022, claude-3-opus
  r = /claude[-_](\d)(?:[-_.](\d))?[-_](opus|sonnet|haiku)/.exec(m);
  if (r) return { family: r[3], major: Number(r[1]), minor: r[2] != null ? Number(r[2]) : 0 };
  for (const f of FAMILIES) if (m.includes(f)) return { family: f, major: null, minor: null };
  return null;
}

function claudeEntry(p) {
  const list = CLAUDE[p.family];
  const [maj, min] = p.major == null ? CURRENT[p.family] : [p.major, p.minor];
  const hit = list.find(([a, b]) => a === maj && b === min);
  // Unknown version within a known family: newest listed price, flagged as unverified.
  if (!hit) return { key: `${p.family}-${list[0][0]}-${list[0][1]}`, family: p.family, major: list[0][0], minor: list[0][1], price: list[0][2], unverified: true };
  return { key: `${p.family}-${hit[0]}-${hit[1]}`, family: p.family, major: hit[0], minor: hit[1], price: hit[2], unverified: false };
}

function otherTier(m) {
  if (/gpt[-_]?oss/.test(m)) return 'gpt_oss';
  if (/flash[_-]?lite|\blite\b/.test(m)) return 'flash_lite';
  if (/flash/.test(m)) return 'flash';
  if (/\bpro\b|gemini.*pro|neon/.test(m)) return 'pro';
  if (/gemini/.test(m)) return 'flash';
  return null;
}

/**
 * Resolve pricing for a model. Tries the full model id first (version-aware), then the plan label.
 * Returns { tier, priceKey, price:{in,cache,out}, contextWindow, model }.
 */
export function resolveModel(actualModel, fallbackModel, overrides = null) {
  for (const raw of [actualModel, fallbackModel]) {
    const m = String(raw || '').toLowerCase().trim();
    if (!m) continue;
    const ov = overrides && overrides.models ? lookupOverride(overrides.models, m) : null;
    const p = parseClaudeModel(m);
    if (p) {
      const e = claudeEntry(p);
      return { tier: p.family, priceKey: e.key, price: ov || e.price, priceUnverified: !ov && e.unverified, contextWindow: contextWindowFor(m), model: m };
    }
    const t = otherTier(m);
    if (t) return { tier: t, priceKey: t, price: ov || OTHER[t], priceUnverified: false, contextWindow: contextWindowFor(m), model: m };
    if (ov) return { tier: m, priceKey: m, price: ov, priceUnverified: false, contextWindow: contextWindowFor(m), model: m };
  }
  return { tier: 'flash', priceKey: 'flash', price: OTHER.flash, priceUnverified: true, contextWindow: 1000000, model: '' };
}

function lookupOverride(models, m) {
  const p = parseClaudeModel(m);
  const keys = [m];
  if (p) { const e = claudeEntry(p); keys.push(e.key, p.family); }
  else { const t = otherTier(m); if (t) keys.push(t); }
  for (const k of keys) {
    const v = models[k];
    if (v && typeof v === 'object') {
      const pin = Number(v.in), pc = Number(v.cache ?? v.cacheRead), po = Number(v.out);
      if ([pin, pc, po].every(n => Number.isFinite(n) && n >= 0)) return { in: pin, cache: pc, out: po };
    }
  }
  return null;
}

/** Back-compat helper: family tier label for a model. */
export function resolveTier(actualModel, fallbackModel) {
  return resolveModel(actualModel, fallbackModel).tier;
}

export function priceFor(model, fallback, overrides) {
  return resolveModel(model, fallback, overrides).price;
}

/** Context window size for a model id or label. */
export function contextWindowFor(raw) {
  const m = String(raw || '').toLowerCase();
  if (/\[1m\]/.test(m)) return 1000000;
  const p = parseClaudeModel(m);
  if (p) {
    if (p.major == null) return 1000000; // bare label -> current generation
    if (p.major >= 5) return 1000000;
    if ((p.family === 'opus' || p.family === 'sonnet') && p.major === 4 && p.minor >= 6) return 1000000;
    return 200000;
  }
  if (/gpt[-_]?oss/.test(m)) return 128000;
  if (/claude/.test(m)) return 200000;
  return 1000000;
}

/**
 * Cost in USD. `input` INCLUDES cache writes (cacheWrite is a subset of input).
 * Optional cacheWrite5m / cacheWrite1h break the writes down by TTL; the rest uses cacheWriteMult.
 */
export function estimateCost(t, price, cacheWriteMult = DEFAULT_CACHE_WRITE_MULT) {
  const input = Math.max(0, Number(t.input) || 0);
  const cw = Math.min(input, Math.max(0, Number(t.cacheWrite) || 0));
  const cw5 = Math.min(cw, Math.max(0, Number(t.cacheWrite5m) || 0));
  const cw1 = Math.min(cw - cw5, Math.max(0, Number(t.cacheWrite1h) || 0));
  const cwRest = cw - cw5 - cw1;
  const cr = Math.max(0, Number(t.cacheRead) || 0);
  const out = Math.max(0, Number(t.output) || 0);
  const usd = ((input - cw) * price.in
    + cw5 * price.in * CACHE_WRITE_MULT_5M
    + cw1 * price.in * CACHE_WRITE_MULT_1H
    + cwRest * price.in * cacheWriteMult
    + cr * price.cache
    + out * price.out) / 1e6;
  return +usd.toFixed(6);
}

/**
 * Cache-write multiplier. Precedence: .tracker/pricing.json cacheWriteMultiplier (passed as
 * fileMult) > env TRACKER_CACHE_WRITE_MULT (alias) > env TRACKER_CACHE_TTL ("5m" -> 1.25, else 2.0).
 */
export function cacheWriteMultFromEnv(env = process.env, fileMult = undefined) {
  const f = Number(fileMult);
  if (fileMult != null && Number.isFinite(f) && f > 0) return f;
  const v = Number(env.TRACKER_CACHE_WRITE_MULT);
  if (env.TRACKER_CACHE_WRITE_MULT != null && env.TRACKER_CACHE_WRITE_MULT !== '' && Number.isFinite(v) && v > 0) return v;
  const ttl = String(env.TRACKER_CACHE_TTL || '').trim().toLowerCase();
  return ttl === '5m' ? CACHE_WRITE_MULT_5M : DEFAULT_CACHE_WRITE_MULT;
}

export const PRICE_TABLE = { claude: CLAUDE, current: CURRENT, other: OTHER };
