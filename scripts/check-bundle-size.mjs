// R12.1: fail when a release artifact exceeds the size budget. Usage: check-bundle-size.mjs <file> <maxBytes>
import { statSync } from 'node:fs';

const [file, maxArg] = process.argv.slice(2);
if (!file || !maxArg) {
  console.error('usage: node scripts/check-bundle-size.mjs <file> <maxBytes>');
  process.exit(2);
}
const max = Number(maxArg);
const size = statSync(file).size;
if (size > max) {
  console.error(`${file} is ${size} B, budget ${max} B`);
  process.exit(1);
}
console.log(`${file}: ${size} B <= ${max} B`);
