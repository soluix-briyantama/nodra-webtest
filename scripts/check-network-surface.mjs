// SEC-23/SEC-89 audit: the update check is the only network path, and it lives in Rust.
// Fails on: broad plugin permissions in capabilities, a CSP that allows remote fetches,
// network crates in the inner (non-shell) crates, or updater calls outside update.rs/main.rs.
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

const root = new URL('..', import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1');
const read = (p) => readFileSync(join(root, p), 'utf8');
const errors = [];

// (a) capability permissions: no plugin-prefixed permissions except core:default.
const BANNED_PREFIXES = ['http', 'shell', 'fs', 'updater', 'process', 'opener', 'websocket', 'dialog', 'os'];
const caps = JSON.parse(read('src-tauri/capabilities/default.json'));
for (const perm of caps.permissions) {
  const prefix = perm.split(':')[0];
  if (BANNED_PREFIXES.includes(prefix)) {
    errors.push(`capabilities/default.json: banned permission '${perm}'`);
  }
}

// (b) CSP must not allow remote connections or eval.
const conf = JSON.parse(read('src-tauri/tauri.conf.json'));
const csp = conf.app?.security?.csp ?? '';
for (const bad of ['connect-src', 'http:', 'https:', 'ws:', 'unsafe-eval']) {
  if (csp.includes(bad)) {
    errors.push(`tauri.conf.json CSP contains '${bad}'`);
  }
}

// (c) inner crates must not depend on HTTP/TLS/updater crates.
const tree = execFileSync('cargo', ['tree', '-e', 'normal', '-p', 'noj-core', '-p', 'noj-store', '-p', 'noj-engine', '-p', 'noj-driver', '-p', 'noj-cli', '--locked'], {
  encoding: 'utf8',
  maxBuffer: 1 << 26,
  cwd: root,
});
for (const bad of ['reqwest', 'hyper', 'ureq', 'rustls', 'native-tls', 'tauri-plugin-updater']) {
  const re = new RegExp(`\\b${bad.replace(/-/g, '-')}\\b`);
  if (re.test(tree)) {
    errors.push(`inner-crate dependency graph contains '${bad}'`);
  }
}

// (d) updater usage confined to update.rs and main.rs.
const ALLOWED_RS = new Set(['update.rs', 'main.rs']);
const walk = (dir) => {
  for (const e of readdirSync(dir)) {
    const p = join(dir, e);
    if (statSync(p).isDirectory()) walk(p);
    else if (p.endsWith('.rs') && !ALLOWED_RS.has(e)) {
      const src = readFileSync(p, 'utf8');
      if (/\bupdater\b|download_and_install/.test(src)) {
        errors.push(`${p.replace(root + '/', '')} references the updater`);
      }
    }
  }
};
walk(join(root, 'crates'));
walk(join(root, 'src-tauri', 'src'));

if (errors.length) {
  for (const e of errors) console.error(e);
  process.exit(1);
}
console.log('network surface ok: only src-tauri/update.rs can reach the network');
