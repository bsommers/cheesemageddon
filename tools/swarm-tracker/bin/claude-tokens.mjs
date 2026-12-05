#!/usr/bin/env node
// gantt-claude-tokens — collect per-agent token usage from Claude Code JSONL transcripts.
// Reads ONLY usage fields (+ model, timestamp, message id); never message content.
//   gantt-claude-tokens [--root <dir>] [--session-dir <dir>]... [--once | --interval <s>]
import { realpathSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createCollector } from '../lib/claude-usage.mjs';

function usage(code = 0) {
  (code ? console.error : console.log)(`gantt-claude-tokens - Claude Code transcript token collector

Usage:
  gantt-claude-tokens [--root <dir>] [--session-dir <dir>]... [--once | --interval <s>]

Inputs:
  .tracker/agents.map.json   {"<agentId>": "/path/to/transcript.jsonl", ...}
  --session-dir <dir>        Claude Code session dir; auto-discovers tasks/*.output and
                             subagents/agent-*.jsonl (unmapped -> agent id sub-<first8>)
Outputs:
  .tracker/tokens/<agent>.json     totals (input incl. cacheWrite, cacheWrite, cacheRead, output, turns,
                                   contextUsed, contextPeak, model, firstT, lastT)
  .tracker/token-timeline.jsonl    one line per API message {t, agent, in, cacheWrite, cacheRead, out, model}
Options:
  --once           Run one sync and exit (default when --interval is not given)
  --interval <s>   Poll every <s> seconds (default 5 when given without a value)
  --quiet          No per-sync log line`);
  process.exit(code);
}

export function parseArgs(argv) {
  const o = { root: null, sessionDirs: [], once: true, interval: 5, quiet: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const val = () => (i + 1 < argv.length ? argv[++i] : usage(2));
    if (a === '--root') o.root = val();
    else if (a.startsWith('--root=')) o.root = a.slice(7);
    else if (a === '--session-dir') o.sessionDirs.push(val());
    else if (a.startsWith('--session-dir=')) o.sessionDirs.push(a.slice(14));
    else if (a === '--once') o.once = true;
    else if (a === '--interval') {
      o.once = false;
      if (i + 1 < argv.length && /^\d+(\.\d+)?$/.test(argv[i + 1])) o.interval = Number(argv[++i]);
    } else if (a.startsWith('--interval=')) { o.once = false; o.interval = Number(a.slice(11)); }
    else if (a === '--quiet' || a === '-q') o.quiet = true;
    else if (a === '--help' || a === '-h') usage(0);
    else { console.error('unknown argument: ' + a); usage(2); }
  }
  if (!(o.interval > 0)) o.interval = 5;
  return o;
}

let isMain = false;
try { isMain = !!process.argv[1] && realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url)); } catch { isMain = false; }

if (isMain) {
  const o = parseArgs(process.argv.slice(2));
  const col = createCollector({ root: resolve(o.root || process.env.TRACKER_ROOT || process.cwd()), sessionDirs: o.sessionDirs });
  const run = async () => {
    try {
      const r = await col.sync();
      if (!o.quiet) console.log(`${new Date().toISOString()} claude-tokens: ${r.agents.length} agents, ${r.records} messages from ${r.sources} transcripts`);
    } catch (e) { console.error('claude-tokens:', e?.message || e); }
  };
  await run();
  if (!o.once) {
    let busy = false;
    setInterval(async () => { if (busy) return; busy = true; try { await run(); } finally { busy = false; } }, o.interval * 1000);
  }
}
