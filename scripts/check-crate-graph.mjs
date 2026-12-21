// CA-§2/§5/§8 enforcement: crate edges, core purity, no Tauri below src-tauri.
import { execFileSync } from 'node:child_process';

const ALLOWED = {
  'noj-core': [],
  'noj-driver': ['noj-core'],
  'noj-store': ['noj-core'],
  'noj-engine': ['noj-core', 'noj-driver'],
  'noj-cli': ['noj-core', 'noj-engine', 'noj-driver', 'noj-store'],
  'noj-test': ['noj-core', 'noj-engine', 'noj-driver', 'noj-store'],
};
const CORE_BANNED = ['tokio', 'rusqlite', 'keyring'];
const TAURI_BANNED = ['tauri', 'wry', 'tao', 'webview2-com', 'webkit2gtk'];
const NO_TAURI = ['noj-core', 'noj-engine', 'noj-driver', 'noj-store', 'noj-cli'];

const run = (args) =>
  execFileSync('cargo', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
const errors = [];

const meta = JSON.parse(run(['metadata', '--format-version', '1', '--locked']));
const members = new Map(
  meta.packages.filter((p) => meta.workspace_members.includes(p.id)).map((p) => [p.name, p]),
);
const edges = new Map();
for (const [name, pkg] of members) {
  const deps = pkg.dependencies
    .filter((d) => d.kind !== 'dev' && members.has(d.name))
    .map((d) => d.name);
  edges.set(name, [...new Set(deps)]);
  if (!(name in ALLOWED)) errors.push(`unknown workspace member ${name}`);
}
for (const [from, tos] of edges)
  for (const to of tos)
    if (!(ALLOWED[from] ?? []).includes(to)) errors.push(`forbidden edge ${from} -> ${to}`);

const state = new Map();
const visit = (n, path) => {
  if (state.get(n) === 2) return;
  if (state.get(n) === 1) return errors.push(`cycle: ${[...path, n].join(' -> ')}`);
  state.set(n, 1);
  for (const t of edges.get(n) ?? []) visit(t, [...path, n]);
  state.set(n, 2);
};
for (const n of edges.keys()) visit(n, []);

const tree = (pkg) =>
  new Set(
    run(['tree', '-p', pkg, '-e', 'normal,build', '--prefix', 'none', '--locked'])
      .split('\n')
      .map((l) => l.trim().split(' ')[0])
      .filter(Boolean),
  );
const banned = (pkg, list, why) => {
  const t = tree(pkg);
  for (const b of list) if (t.has(b)) errors.push(`${pkg} depends on ${b} (${why})`);
};
banned('noj-core', CORE_BANNED, 'core purity, CA-§5');
for (const c of NO_TAURI) banned(c, TAURI_BANNED, 'no Tauri below src-tauri, CA-§8');

if (errors.length) {
  process.stderr.write(errors.map((e) => `crate-graph: ${e}\n`).join(''));
  process.exit(1);
}
process.stdout.write('crate-graph: ok\n');
