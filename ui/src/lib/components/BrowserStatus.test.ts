import { PRODUCT_NAME } from '../product';
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
}));
import { browsers } from '../state/browsers.svelte';
import BrowserStatus from './BrowserStatus.svelte';

const tick = () => new Promise((r) => setTimeout(r));
let app: ReturnType<typeof mount>;
const show = () => {
  app = mount(BrowserStatus, { target: document.body });
  flushSync();
};
const btn = (t: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === t);
afterEach(() => {
  void unmount(app);
  browsers.detection = null;
  browsers.error = null;
});

test('loading', () => {
  show();
  expect(document.body.textContent).toContain('Looking for Chrome and Edge');
});

test('found list, default on first, version omitted when null', () => {
  browsers.detection = {
    noneFound: false,
    browsers: [
      { kind: 'chrome', name: 'Google Chrome', version: '159.0.4402.55', path: 'c' },
      { kind: 'edge', name: 'Microsoft Edge', version: null, path: 'e' },
    ],
  };
  show();
  const li = [...document.querySelectorAll('li')].map((l) => l.textContent);
  expect(li).toEqual(['Google Chrome 159.0.4402.55 (default)', 'Microsoft Edge']);
});

test('none found: exact text, links, copy', async () => {
  browsers.detection = { noneFound: true, browsers: [] };
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
  show();
  expect(document.querySelector('section[aria-label="No browser found"] [role=alert]')?.textContent).toBe(
    `No Chrome or Edge found. Install one, then reopen ${PRODUCT_NAME}`,
  );
  const vals = [...document.querySelectorAll('input')].map((i) => [i.value, i.readOnly]);
  expect(vals).toEqual([
    ['https://www.google.com/chrome/', true],
    ['https://www.microsoft.com/edge/download', true],
  ]);
  btn('Copy Chrome link')?.click();
  await tick();
  expect(writeText).toHaveBeenCalledWith('https://www.google.com/chrome/');
  expect(document.querySelector('[role=status]')?.textContent).toBe('Link copied');
});

test('clipboard rejection asks for manual copy', async () => {
  browsers.detection = { noneFound: true, browsers: [] };
  Object.defineProperty(navigator, 'clipboard', { value: { writeText: vi.fn().mockRejectedValue(new Error('no')) }, configurable: true });
  show();
  btn('Copy Edge link')?.click();
  await tick();
  expect(document.querySelector('[role=status]')?.textContent).toBe('Press Ctrl+C to copy');
});

test('detect error renders alert', () => {
  browsers.error = { code: 'INTERNAL', message: 'boom', details: null };
  show();
  expect(document.querySelector('[role=alert]')?.textContent).toContain('Detect browsers failed');
});
