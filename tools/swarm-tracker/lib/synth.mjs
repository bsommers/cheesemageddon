// Tiny deterministic offline synth (zero-dep): oscillators, FM, Karplus-Strong, ADSR, biquad
// lowpass, feedback-delay (comb/allpass) reverb, soft limiter -> 16-bit stereo WAV.
// Same notes + options -> identical bytes (only seeded PRNG noise, no Math.random).
import { mulberry32, hashStr, midiToHz } from '../dashboard/composer.mjs';

const TAU = Math.PI * 2;
const CH_DEFAULT = { melody: 0.8, drone: 0.5, bubbles: 0.3, magnetosphere: 0.3 };

function biquadLP(fc, q, sr) {
  const f = Math.min(Math.max(fc, 20), sr * 0.45);
  const w = TAU * f / sr, cs = Math.cos(w), al = Math.sin(w) / (2 * q);
  const a0 = 1 + al;
  const b0 = (1 - cs) / 2 / a0, b1 = (1 - cs) / a0, b2 = b0, a1 = -2 * cs / a0, a2 = (1 - al) / a0;
  let x1 = 0, x2 = 0, y1 = 0, y2 = 0;
  return x => { const y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2; x2 = x1; x1 = x; y2 = y1; y1 = y; return y; };
}
const polyblep = (t, dt) => {
  if (t < dt) { t /= dt; return t + t - t * t - 1; }
  if (t > 1 - dt) { t = (t - 1) / dt; return t * t + t + t + 1; }
  return 0;
};
function adsr(i, sr, dur, a, d, s, r) {
  const t = i / sr;
  if (t < a) return t / a;
  if (t < a + d) return 1 - (1 - s) * ((t - a) / d);
  if (t < dur) return s;
  const rt = (t - dur) / r;
  return rt >= 1 ? 0 : s * (1 - rt);
}

/** Render one note into a mono Float32Array (amplitude ~[-1, 1]). */
export function renderNote(n, sr) {
  const f = midiToHz(n.midi);
  const bright = n.bright ?? 0.5;
  const rnd = mulberry32(hashStr(`${n.t}|${n.midi}|${n.voice}|${n.agent || ''}`));
  const v = n.voice;
  const rel = { pad: 1.4, drone: 1.5, bass: 0.15, 'fm-bell': 0.9, bell: 1.2, chime: 1.4, glass: 0.6, pluck: 0.25, whistler: 0.05, bubble: 0.02, thud: 0.05, tick: 0.01, buzz: 0.05 }[v] ?? 0.25;
  const dur = Math.max(0.01, n.dur);
  const N = Math.min(Math.ceil((dur + rel) * sr), sr * 40);
  const out = new Float32Array(N);
  const dt = f / sr;
  let ph = 0;
  if (v === 'pluck') {
    const P = Math.max(2, Math.round(sr / f));
    const buf = new Float32Array(P);
    for (let i = 0; i < P; i++) buf[i] = rnd() * 2 - 1;
    const lp = biquadLP(1200 + 5000 * bright, 0.7, sr);
    for (let i = 0; i < P; i++) buf[i] = lp(buf[i]);
    const decay = 0.9965 - (f > 600 ? 0.004 : 0);
    let idx = 0, prev = 0;
    for (let i = 0; i < N; i++) {
      const x = buf[idx];
      const y = decay * 0.5 * (x + prev);
      prev = x; buf[idx] = y; idx = (idx + 1) % P;
      const g = i / sr < dur ? 1 : Math.max(0, 1 - (i / sr - dur) / rel);
      out[i] = x * 1.4 * g;
    }
    return out;
  }
  if (v === 'fm-bell' || v === 'chime' || v === 'fm-brass') {
    const ratio = v === 'fm-brass' ? 1 : v === 'chime' ? 4.2 : 3.5;
    let mph = 0;
    for (let i = 0; i < N; i++) {
      const t = i / sr;
      const env = v === 'fm-brass' ? adsr(i, sr, dur, 0.04, 0.2, 0.7, rel) : Math.exp(-t * (v === 'chime' ? 2.2 : 3.2)) * (t < dur + rel ? 1 : 0) * Math.min(1, t / 0.002);
      const index = v === 'fm-brass' ? 0.6 + 2.6 * env * (0.4 + bright) : (1 + 4 * bright) * Math.exp(-t * 4);
      out[i] = Math.sin(ph + index * Math.sin(mph)) * env;
      ph += TAU * dt; mph += TAU * dt * ratio;
      if (ph > TAU) ph -= TAU; if (mph > TAU) mph -= TAU;
    }
    return out;
  }
  if (v === 'whistler' || v === 'bubble') {
    const f0 = v === 'whistler' ? 3800 * (0.85 + 0.25 * rnd()) : 240 + 260 * rnd();
    const f1 = v === 'whistler' ? 380 * (0.9 + 0.2 * rnd()) : f0 * (1.8 + 0.7 * rnd());
    for (let i = 0; i < N; i++) {
      const t = i / sr, x = Math.min(1, t / dur);
      const fr = f0 * Math.pow(f1 / f0, x);
      const env = Math.min(1, t / (v === 'whistler' ? 0.07 : 0.01)) * (x < 1 ? (v === 'whistler' ? 1 - 0.5 * x : 1 - x) : 0);
      out[i] = Math.sin(ph) * env * (v === 'whistler' ? 0.5 : 0.7);
      ph += TAU * fr / sr; if (ph > TAU) ph -= TAU;
    }
    return out;
  }
  if (v === 'thud') {
    for (let i = 0; i < N; i++) {
      const t = i / sr, fr = 40 + 60 * Math.exp(-t * 18);
      out[i] = (Math.sin(ph) * Math.exp(-t * 9) + (t < 0.006 ? (rnd() * 2 - 1) * 0.4 : 0));
      ph += TAU * fr / sr;
    }
    return out;
  }
  if (v === 'tick') {
    let prev = 0;
    for (let i = 0; i < N; i++) { const w = rnd() * 2 - 1; out[i] = (w - prev) * Math.exp(-(i / sr) * 160) * 0.6; prev = w; }
    return out;
  }
  if (v === 'bell' || v === 'glass') {
    const parts = v === 'bell' ? [[1, 1, 2.2], [2.76, 0.45, 4], [5.4, 0.25, 6.5], [8.93, 0.12, 9]] : [[1, 1, 3], [2, 0.32, 4.5], [3.01, 0.14, 6]];
    const phs = parts.map(() => 0);
    for (let i = 0; i < N; i++) {
      const t = i / sr;
      const gate = t < dur ? 1 : Math.max(0, 1 - (t - dur) / rel);
      let s = 0;
      for (let p = 0; p < parts.length; p++) {
        s += Math.sin(phs[p]) * parts[p][1] * Math.exp(-t * parts[p][2] * (v === 'glass' ? 0.6 : 0.5)) * (p ? 0.6 + 0.6 * bright : 1);
        phs[p] += TAU * dt * parts[p][0];
      }
      out[i] = s * gate * Math.min(1, t / 0.004) * 0.7;
    }
    return out;
  }
  // Subtractive voices: tri, saw, square, bass, pad, drone, buzz
  const detunes = v === 'pad' ? [-0.0041, 0, 0.0041] : v === 'saw' ? [-0.0025, 0.0025] : [0];
  const phases = detunes.map(() => rnd());
  const cutoff = n.cutoff || (v === 'buzz' ? 1800 : v === 'drone' ? 700 : 900 + 5200 * bright);
  const lp = biquadLP(Math.max(cutoff, f * 1.5), v === 'bass' ? 1.2 : 0.8, sr);
  const lp2 = v === 'saw' || v === 'pad' || v === 'bass' ? biquadLP(Math.max(cutoff * 1.2, f * 2), 0.7, sr) : x => x;
  const [A, D, S] = v === 'pad' ? [0.6, 0.8, 0.8] : v === 'drone' ? [1.0, 0.5, 0.9] : v === 'bass' ? [0.008, 0.25, 0.6] : v === 'buzz' ? [0.005, 0.05, 0.9] : [0.006, 0.18, 0.55];
  for (let i = 0; i < N; i++) {
    let s = 0;
    for (let k = 0; k < detunes.length; k++) {
      const d = dt * (1 + detunes[k]);
      const t = phases[k];
      if (v === 'square' || v === 'buzz') s += (t < 0.5 ? 1 : -1) + polyblep(t, d) - polyblep((t + 0.5) % 1, d);
      else if (v === 'tri' || v === 'drone') s += 1 - 4 * Math.abs(t - 0.5);
      else s += 2 * t - 1 - polyblep(t, d);
      phases[k] = t + d >= 1 ? t + d - 1 : t + d;
    }
    s /= detunes.length;
    if (v === 'bass' || v === 'drone') s = s * 0.7 + Math.sin(ph) * 0.5;
    if (v === 'buzz') s *= 0.6 + 0.4 * Math.sin(TAU * 30 * i / sr);
    ph += TAU * dt * (v === 'bass' ? 0.5 : 1);
    if (ph > TAU) ph -= TAU;
    out[i] = lp2(lp(s)) * adsr(i, sr, dur, A, D, S, rel);
  }
  return out;
}

const COMBS = [1116, 1188, 1277, 1356, 1422, 1491];
const ALLPASS = [556, 441, 341];
function reverb(send, sr, L, R, wet = 0.32) {
  const scale = sr / 44100;
  const run = (spread, outBuf) => {
    const combs = COMBS.map(c => ({ buf: new Float32Array(Math.round((c + spread) * scale)), i: 0, f: 0 }));
    const aps = ALLPASS.map(a => ({ buf: new Float32Array(Math.round((a + spread) * scale)), i: 0 }));
    const fb = 0.8, damp = 0.28;
    for (let n = 0; n < send.length; n++) {
      const x = send[n] * 0.12;
      let s = 0;
      for (const c of combs) {
        const y = c.buf[c.i];
        c.f = y * (1 - damp) + c.f * damp;
        c.buf[c.i] = x + c.f * fb;
        if (++c.i >= c.buf.length) c.i = 0;
        s += y;
      }
      for (const a of aps) {
        const b = a.buf[a.i];
        const y = -s + b;
        a.buf[a.i] = s + b * 0.5;
        if (++a.i >= a.buf.length) a.i = 0;
        s = y;
      }
      outBuf[n] += s * wet;
    }
  };
  run(0, L); run(23, R);
}

/**
 * Mix notes into stereo float buffers. opts: { sampleRate=44100, duration (s), mix, tailSec=3 }.
 * Returns { L, R, sampleRate }.
 */
export function renderSong(notes, opts = {}) {
  const sr = opts.sampleRate || 44100;
  const tail = opts.tailSec ?? 3;
  // A fixed duration (song fitted into N minutes) wins; ringing notes fade out inside the tail.
  const end = (opts.duration > 0 ? opts.duration : notes.reduce((m, n) => Math.max(m, n.t + n.dur), 0)) + tail;
  const len = Math.ceil(end * sr);
  const L = new Float32Array(len), R = new Float32Array(len), send = new Float32Array(len);
  const mix = { ...CH_DEFAULT, ...(opts.mix || {}) };
  const voiceGain = { pad: 0.18, drone: 0.16, bass: 0.42, thud: 0.6, tick: 0.25, buzz: 0.22, chime: 0.3, whistler: 0.32, bubble: 0.35, 'fm-brass': 0.26, saw: 0.22, square: 0.18 };
  for (const n of notes) {
    const buf = renderNote(n, sr);
    const g = (n.vel ?? 0.5) * (mix[n.ch] ?? 0.6) * (voiceGain[n.voice] ?? 0.3);
    if (!(g > 0)) continue;
    const pan = Math.max(-1, Math.min(1, n.pan || 0));
    const gl = g * Math.cos((pan + 1) * Math.PI / 4), gr = g * Math.sin((pan + 1) * Math.PI / 4);
    const rs = g * (n.rev ?? 0.3);
    const off = Math.round(n.t * sr);
    const m = Math.min(buf.length, len - off);
    for (let i = Math.max(0, -off); i < m; i++) {
      const x = buf[i];
      L[off + i] += x * gl; R[off + i] += x * gr; send[off + i] += x * rs;
    }
  }
  reverb(send, sr, L, R);
  // Gentle fade-out over the tail.
  const fadeN = Math.min(len, Math.round(tail * sr));
  for (let i = 0; i < fadeN; i++) { const g = i / fadeN; L[len - 1 - i] *= g; R[len - 1 - i] *= g; }
  return { L, R, sampleRate: sr };
}

/** Normalize toward a target loudness, then soft-limit (tanh knee) below 0 dBFS. */
export function softLimit(L, R, { targetRms = 0.14, ceiling = 0.95, knee = 0.7 } = {}) {
  let peak = 0, sum = 0;
  for (let i = 0; i < L.length; i++) { const a = Math.abs(L[i]), b = Math.abs(R[i]); if (a > peak) peak = a; if (b > peak) peak = b; sum += L[i] * L[i] + R[i] * R[i]; }
  const rms = Math.sqrt(sum / Math.max(1, 2 * L.length));
  if (!(peak > 0)) return { gain: 0, peakIn: 0, rmsIn: 0 };
  const gain = Math.min(targetRms / Math.max(rms, 1e-9), 2.2 / peak);
  const room = ceiling - knee;
  const lim = x => { const a = Math.abs(x); return a <= knee ? x : Math.sign(x) * (knee + room * Math.tanh((a - knee) / room)); };
  for (let i = 0; i < L.length; i++) { L[i] = lim(L[i] * gain); R[i] = lim(R[i] * gain); }
  return { gain, peakIn: peak, rmsIn: rms };
}

/** 16-bit PCM stereo WAV (RIFF) buffer. */
export function encodeWav16(L, R, sampleRate = 44100) {
  const n = L.length;
  const dataBytes = n * 4;
  const b = Buffer.alloc(44 + dataBytes);
  b.write('RIFF', 0, 'ascii'); b.writeUInt32LE(36 + dataBytes, 4); b.write('WAVE', 8, 'ascii');
  b.write('fmt ', 12, 'ascii'); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(sampleRate, 24); b.writeUInt32LE(sampleRate * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34);
  b.write('data', 36, 'ascii'); b.writeUInt32LE(dataBytes, 40);
  let o = 44;
  for (let i = 0; i < n; i++) {
    b.writeInt16LE(Math.max(-32768, Math.min(32767, Math.round(L[i] * 32767))), o);
    b.writeInt16LE(Math.max(-32768, Math.min(32767, Math.round(R[i] * 32767))), o + 2);
    o += 4;
  }
  return b;
}

/** Parse a 16-bit PCM WAV header; returns { channels, sampleRate, bitsPerSample, dataBytes, durationSec }. */
export function parseWavHeader(buf) {
  if (buf.length < 44 || buf.toString('ascii', 0, 4) !== 'RIFF' || buf.toString('ascii', 8, 12) !== 'WAVE') throw new Error('not a RIFF/WAVE file');
  let off = 12, fmt = null, data = null;
  while (off + 8 <= buf.length) {
    const id = buf.toString('ascii', off, off + 4), size = buf.readUInt32LE(off + 4);
    if (id === 'fmt ') fmt = { format: buf.readUInt16LE(off + 8), channels: buf.readUInt16LE(off + 10), sampleRate: buf.readUInt32LE(off + 12), byteRate: buf.readUInt32LE(off + 16), blockAlign: buf.readUInt16LE(off + 20), bitsPerSample: buf.readUInt16LE(off + 22) };
    if (id === 'data') { data = { offset: off + 8, size }; break; }
    off += 8 + size + (size & 1);
  }
  if (!fmt || !data) throw new Error('missing fmt/data chunk');
  return { ...fmt, dataOffset: data.offset, dataBytes: data.size, durationSec: data.size / fmt.blockAlign / fmt.sampleRate, riffSize: buf.readUInt32LE(4) };
}

/** Peak / RMS (dBFS) of a 16-bit stereo WAV buffer. */
export function analyzeWav(buf) {
  const h = parseWavHeader(buf);
  let peak = 0, sum = 0, n = 0;
  for (let o = h.dataOffset; o + 1 < h.dataOffset + h.dataBytes; o += 2) { const s = buf.readInt16LE(o) / 32768; const a = Math.abs(s); if (a > peak) peak = a; sum += s * s; n++; }
  const rms = Math.sqrt(sum / Math.max(1, n));
  const db = x => (x > 0 ? +(20 * Math.log10(x)).toFixed(2) : -Infinity);
  return { ...h, peak: +peak.toFixed(4), rms: +rms.toFixed(4), peakDb: db(peak), rmsDb: db(rms) };
}
