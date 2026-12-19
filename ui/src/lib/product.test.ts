import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test } from 'vitest';
import { PRODUCT_NAME } from './product';

test('tauri.conf.json uses the product name constant', () => {
  const conf = JSON.parse(readFileSync(resolve(process.cwd(), '../src-tauri/tauri.conf.json'), 'utf8'));
  expect(conf.productName).toBe(PRODUCT_NAME);
  expect(conf.app.windows[0].title).toBe(PRODUCT_NAME);
});
