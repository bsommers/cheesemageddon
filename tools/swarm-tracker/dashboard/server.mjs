#!/usr/bin/env node
// swarm-tracker dashboard entry point (compatibility shim).
//   node tools/swarm-tracker/dashboard/server.mjs   (TRACKER_ROOT=<project dir, default cwd>, TRACKER_PORT=4780, TRACKER_HOST=127.0.0.1)
// Optional: TRACKER_CODE_DIRS=<comma list for the LOC scan>, TRACKER_ALLOW=<comma list of client address
// prefixes, e.g. "127.0.0.1,::1,192.168.1."; "*" = anyone; default anyone>.
// Runs the vendored gantt-swarm-tracker server (../bin/serve.mjs) with the same env semantics as the
// old stock server. See ../VENDORED.md.
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createTrackerServer } from '../bin/serve.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const log = (...a) => console.log(new Date().toISOString(), ...a);
process.on('uncaughtException', e => log('uncaught', e?.stack || e));
process.on('unhandledRejection', e => log('unhandled', e?.stack || e));

const ROOT = resolve(process.env.TRACKER_ROOT || process.cwd());
const PORT = Number(process.env.TRACKER_PORT || 4780);
const HOST = process.env.TRACKER_HOST || '127.0.0.1';
const CODE_DIRS = process.env.TRACKER_CODE_DIRS || 'src,lib,bin,tools,scripts,test,tests,app,docs';
const ALLOW = (process.env.TRACKER_ALLOW || '*').split(',').map(x => x.trim()).filter(Boolean);
const allowed = addr => {
  const a = String(addr || '').replace(/^::ffff:/, '');
  return ALLOW.includes('*') || ALLOW.some(p => a === p || (p.endsWith('.') && a.startsWith(p)));
};

const tracker = createTrackerServer({ root: ROOT, port: PORT, host: HOST, codeDirs: CODE_DIRS, dashboardDir: resolve(HERE, '.') });

// Client allowlist: wrap the vendored request handler so non-allowed addresses get 403.
const handlers = tracker.server.listeners('request');
tracker.server.removeAllListeners('request');
tracker.server.on('request', (req, res) => {
  if (!allowed(req.socket.remoteAddress)) {
    res.writeHead(403, { 'Content-Type': 'text/plain' });
    res.end('forbidden: address not on the tracker allowlist');
    return;
  }
  for (const h of handlers) h.call(tracker.server, req, res);
});

tracker.server.on('error', e => { log('server error', e.message); process.exit(1); });
const bound = await tracker.start();
log(`swarm-tracker (gantt) on http://${bound.host}:${bound.port}/  root=${bound.root}`);
