// Fails when an IPC command is missing from main.rs, command_names.rs or capabilities/default.json.
import { readFileSync } from 'node:fs';

const read = (p) => readFileSync(new URL(`../src-tauri/${p}`, import.meta.url), 'utf8');

const handlers = [...read('src/main.rs').match(/generate_handler!\[([^\]]*)\]/)[1].matchAll(/(?:\w+::)*(\w+)\s*,?/g)].map((m) => m[1]);
const names = [...read('src/command_names.rs').match(/COMMANDS[^=]*=\s*&\[([^\]]*)\]/)[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
const allowed = JSON.parse(read('capabilities/default.json'))
  .permissions.filter((p) => p.startsWith('allow-'))
  .map((p) => p.slice(6).replaceAll('-', '_'));

const sources = { 'main.rs generate_handler!': handlers, 'command_names.rs COMMANDS': names, 'capabilities/default.json': allowed };
const all = new Set(Object.values(sources).flat());
let bad = false;
for (const cmd of [...all].sort()) {
  for (const [label, list] of Object.entries(sources)) {
    if (!list.includes(cmd)) {
      console.error(`command '${cmd}' missing from ${label}`);
      bad = true;
    }
  }
}
process.exit(bad ? 1 : 0);
