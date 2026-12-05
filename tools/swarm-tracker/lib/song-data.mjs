// Load a project's .tracker history as a composer timeline (zero-dep, read-only).
import { promises as fsp } from 'node:fs';
import { join, resolve } from 'node:path';
import { readAgentMap, parseTranscriptUsage } from './claude-usage.mjs';

async function readJSON(p) { try { return JSON.parse(await fsp.readFile(p, 'utf8')); } catch { return null; } }
async function readLines(p) {
  let txt; try { txt = await fsp.readFile(p, 'utf8'); } catch { return []; }
  const out = [];
  for (const l of txt.split('\n')) { if (!l.trim()) continue; try { const e = JSON.parse(l); if (e && typeof e === 'object') out.push(e); } catch { /* skip */ } }
  return out;
}
async function listDir(p) { try { return await fsp.readdir(p, { withFileTypes: true }); } catch { return []; } }

export async function loadSongTimeline(rootDir) {
  const root = resolve(rootDir);
  const trk = join(root, '.tracker');
  const plan = (await readJSON(join(trk, 'plan.json'))) || {};
  const agents = Array.isArray(plan.agents) ? plan.agents.filter(a => a && a.id).map(a => ({ id: String(a.id), model: String(a.model || ''), role: String(a.role || 'misc') })) : [];
  const events = [];
  for (const d of await listDir(join(trk, 'events'))) {
    if (!d.isFile() || !d.name.endsWith('.jsonl')) continue;
    const fileId = d.name.replace(/\.jsonl$/, '');
    for (const e of await readLines(join(trk, 'events', d.name))) events.push({ t: e.t, agent: String(e.agent || fileId), state: e.state, pct: e.pct });
  }
  const checks = [];
  for (const d of await listDir(join(trk, 'checks'))) {
    if (!d.isFile() || !d.name.endsWith('.json')) continue;
    const c = await readJSON(join(trk, 'checks', d.name));
    if (c && typeof c === 'object') checks.push({ t: c.t, name: String(c.name || d.name), status: c.status });
  }
  const phases = Array.isArray(plan.phases) ? plan.phases.filter(Boolean).map(p => ({ id: p.id, startedAt: p.startedAt, endedAt: p.endedAt })) : [];
  let tokens = await readLines(join(trk, 'token-timeline.jsonl'));
  if (!tokens.length) {
    // No collector output yet: read Claude Code transcripts from agents.map.json directly (usage only).
    const map = await readAgentMap(root);
    const cache = new Map();
    for (const [agent, p] of map) {
      const parsed = await parseTranscriptUsage(p, cache);
      if (parsed) for (const r of parsed.recs) if (r.t) tokens.push({ t: r.t, agent, in: r.in, cacheWrite: r.cacheWrite, cacheRead: r.cacheRead, out: r.out, model: r.model });
    }
  }
  tokens = tokens.map(r => ({ t: r.t, agent: String(r.agent || 'unknown'), in: r.in, cacheWrite: r.cacheWrite, cacheRead: r.cacheRead, out: r.out, model: r.model }));
  if (plan.coordinator && plan.coordinator.id && !agents.some(a => a.id === String(plan.coordinator.id))) {
    agents.push({ id: String(plan.coordinator.id), model: String(plan.coordinator.model || ''), role: 'coordinator' });
  }
  const presets = (await readJSON(join(trk, 'sound-presets.json')))?.presets;
  return { project: String(plan.project || ''), timeline: { agents, events, checks, phases, tokens }, userPresets: Array.isArray(presets) ? presets : [] };
}
