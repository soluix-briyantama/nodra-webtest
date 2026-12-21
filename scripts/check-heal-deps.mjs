// Policy guard (E12): noj-core self-healing must remain 100% local and deterministic
// with zero network, ML/LLM, or process-spawning dependencies.
import { readFileSync } from 'node:fs';

const toml = readFileSync(new URL('../crates/noj-core/Cargo.toml', import.meta.url), 'utf8');
const healRs = readFileSync(new URL('../crates/noj-core/src/heal.rs', import.meta.url), 'utf8');

const bannedDeps = [
  'reqwest',
  'hyper',
  'ureq',
  'tokio',
  'async-openai',
  'ort',
  'candle',
  'tract',
  'tch',
  'llm',
  'rustls',
  'native-tls',
];

let failed = false;
for (const dep of bannedDeps) {
  const re = new RegExp(`^\\s*${dep}\\s*=`, 'm');
  if (re.test(toml)) {
    console.error(`noj-core/Cargo.toml must not depend on '${dep}'`);
    failed = true;
  }
}

for (const token of ['std::net', 'std::process', 'http://', 'https://']) {
  if (healRs.includes(token)) {
    console.error(`crates/noj-core/src/heal.rs must not reference '${token}'`);
    failed = true;
  }
}

process.exit(failed ? 1 : 0);
