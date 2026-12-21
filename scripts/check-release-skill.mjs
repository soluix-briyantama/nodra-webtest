// Fails when skills/nodra-webtest/ is missing files, has invalid frontmatter,
// drifts from ActionKind or noj-cli subcommands, or exceeds the 200 KB size cap.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const skillDir = join(root, 'skills', 'nodra-webtest');
const MAX_BYTES = 200_000;

const requiredFiles = [
  'SKILL.md',
  join('references', 'workspace-schema.md'),
  join('references', 'cli-reference.md'),
];

const errors = [];
const contents = {};

for (const rel of requiredFiles) {
  const full = join(skillDir, rel);
  try {
    const text = readFileSync(full, 'utf8');
    if (text.trim().length === 0) {
      errors.push(`empty required skill file: skills/nodra-webtest/${rel.replaceAll('\\', '/')}`);
    }
    contents[rel.replaceAll('\\', '/')] = text;
  } catch {
    errors.push(`missing required skill file: skills/nodra-webtest/${rel.replaceAll('\\', '/')}`);
  }
}

// Parse SKILL.md YAML frontmatter
const skillMd = contents['SKILL.md'] ?? '';
const fmMatch = skillMd.match(/^---\r?\n([\s\S]*?)\r?\n---/);
if (!fmMatch) {
  errors.push('skills/nodra-webtest/SKILL.md is missing YAML frontmatter');
} else {
  const fm = fmMatch[1];
  const nameMatch = fm.match(/^name:\s*(.+?)\s*$/m);
  const descMatch = fm.match(/^description:\s*(.+?)\s*$/m);
  if (!nameMatch || nameMatch[1].replace(/^['"]|['"]$/g, '') !== 'nodra-webtest') {
    errors.push("SKILL.md frontmatter must declare 'name: nodra-webtest'");
  }
  if (!descMatch || descMatch[1].replace(/^['"]|['"]$/g, '').trim().length === 0) {
    errors.push("SKILL.md frontmatter must declare a non-empty 'description'");
  }
}

// Parse ActionKind::name() serialized names from crates/noj-core/src/testcase.rs
const testcaseRs = readFileSync(join(root, 'crates', 'noj-core', 'src', 'testcase.rs'), 'utf8');
const nameFnMatch = testcaseRs.match(/pub fn name\(self\) -> &'static str\s*\{\s*match self\s*\{([\s\S]*?)\}\s*\}/);
if (!nameFnMatch) {
  errors.push('could not locate ActionKind::name() in crates/noj-core/src/testcase.rs');
}
const actions = nameFnMatch
  ? [...nameFnMatch[1].matchAll(/Self::\w+\s*=>\s*"([^"]+)"/g)].map((m) => m[1])
  : [];
if (actions.length === 0) {
  errors.push('parsed 0 ActionKind names from crates/noj-core/src/testcase.rs');
}
const schemaDoc = contents['references/workspace-schema.md'] ?? '';
for (const action of actions) {
  if (!schemaDoc.includes(`\`${action}\``)) {
    errors.push(`ActionKind '${action}' missing from skills/nodra-webtest/references/workspace-schema.md`);
  }
}

// Parse top-level subcommands from build_cli() in crates/noj-cli/src/main.rs
const cliMainRs = readFileSync(join(root, 'crates', 'noj-cli', 'src', 'main.rs'), 'utf8');
const buildCliMatch = cliMainRs.match(/fn build_cli\(\) -> Command\s*\{([\s\S]*?)\n\}/);
if (!buildCliMatch) {
  errors.push('could not locate build_cli() in crates/noj-cli/src/main.rs');
}
const subcommands = buildCliMatch
  ? [...buildCliMatch[1].matchAll(/\.subcommand\(\s*Command::new\("([^"]+)"\)/g)].map((m) => m[1])
  : [];
if (subcommands.length === 0) {
  errors.push('parsed 0 CLI subcommands from crates/noj-cli/src/main.rs');
}
const cliDoc = contents['references/cli-reference.md'] ?? '';
for (const sub of subcommands) {
  if (!cliDoc.includes(`\`${sub}\``) && !cliDoc.includes(`noj-cli ${sub}`)) {
    errors.push(`CLI subcommand '${sub}' missing from skills/nodra-webtest/references/cli-reference.md`);
  }
}

// Check total uncompressed byte size of skills/nodra-webtest/
function dirBytes(dir) {
  let total = 0;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, entry.name);
    if (entry.isDirectory()) {
      total += dirBytes(p);
    } else if (entry.isFile()) {
      total += statSync(p).size;
    }
  }
  return total;
}

let totalBytes = 0;
try {
  totalBytes = dirBytes(skillDir);
  if (totalBytes > MAX_BYTES) {
    errors.push(`skills/nodra-webtest/ total size ${totalBytes} bytes exceeds cap of ${MAX_BYTES} bytes`);
  }
} catch (err) {
  errors.push(`failed sizing skills/nodra-webtest/: ${err.message}`);
}

if (errors.length > 0) {
  for (const e of errors) console.error(`error: ${e}`);
  process.exit(1);
}

console.log(
  `release-skill ok: ${actions.length} actions, ${subcommands.length} subcommands, ${totalBytes} bytes (<= ${MAX_BYTES})`,
);
