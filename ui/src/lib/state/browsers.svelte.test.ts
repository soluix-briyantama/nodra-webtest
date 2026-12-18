import { expect, test, vi } from 'vitest';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  detectBrowsers: vi.fn(),
}));
import * as ipc from '../ipc';
import { browsers } from './browsers.svelte';

test('detect stores the detection', async () => {
  const d = { browsers: [{ kind: 'chrome', name: 'Google Chrome', version: '1', path: 'p' }], noneFound: false };
  vi.mocked(ipc.detectBrowsers).mockResolvedValue(d);
  await browsers.detect();
  expect(browsers.detection).toEqual(d);
  expect(browsers.error).toBeNull();
});

test('rejected detect sets a normalized error', async () => {
  vi.mocked(ipc.detectBrowsers).mockRejectedValue(new Error('boom'));
  await browsers.detect();
  expect(browsers.error).toEqual({ code: 'INTERNAL', message: 'Error: boom', details: null });
});
