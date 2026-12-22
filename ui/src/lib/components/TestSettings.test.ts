import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';

vi.mock('../ipc', async () => {
  const h = await import('../state/ui-test-helpers');
  const m = h.ipcMock();
  return Object.fromEntries(Object.entries(m).map(([k, v]) => [k, typeof v === 'function' && k !== 'normalize' ? vi.fn(v) : v]));
});
import * as ipc from '../ipc';
import { tests } from '../state/tests.svelte';
import { mockDoc } from '../state/ui-test-helpers';
import TestSettings from './TestSettings.svelte';

const tick = () => new Promise((r) => setTimeout(r));
let app: ReturnType<typeof mount>;
afterEach(() => {
  void unmount(app);
  tests.reset();
  vi.clearAllMocks();
});
const show = (over = {}) => {
  tests.docs = { a: mockDoc(over) };
  tests.activePath = 'a';
  app = mount(TestSettings, { target: document.body });
  flushSync();
};
const field = (label: string) => [...document.querySelectorAll('label')].find((l) => l.firstChild?.textContent?.trim() === label)?.querySelector('input,textarea') as HTMLInputElement;
const type = (el: HTMLInputElement, v: string) => {
  el.value = v;
  el.dispatchEvent(new Event('input', { bubbles: true }));
  el.dispatchEvent(new FocusEvent('blur'));
};
const meta = (patch: object) => ({
  name: 'Valid login', description: null, tags: [], timeoutMs: null, retries: null, params: [], ...patch,
});
const okResult = () => ({ test: mockDoc(), label: 'Edit test settings', undo: { kind: 'setMeta', meta: meta({}) }, redo: { kind: 'setMeta', meta: meta({}) } });

test('timeout blur commits setMeta', async () => {
  vi.mocked(ipc.applyEdit).mockResolvedValue(okResult() as never);
  show();
  type(field('Timeout (ms)'), '20000');
  await tick();
  expect(ipc.applyEdit).toHaveBeenCalledWith('a', { kind: 'setMeta', meta: meta({ timeoutMs: 20000 }) });
});

test('non-integer shows error and calls nothing', async () => {
  show();
  type(field('Timeout (ms)'), '1.5');
  flushSync();
  expect(document.body.textContent).toContain('Enter a whole number');
  expect(field('Timeout (ms)').getAttribute('aria-invalid')).toBe('true');
  expect(ipc.applyEdit).not.toHaveBeenCalled();
});

test('tags split on commas', async () => {
  vi.mocked(ipc.applyEdit).mockResolvedValue(okResult() as never);
  show();
  type(field('Tags'), 'smoke, login');
  await tick();
  expect(ipc.applyEdit).toHaveBeenCalledWith('a', { kind: 'setMeta', meta: meta({ tags: ['smoke', 'login'] }) });
});

test('add parameter then name commits', async () => {
  vi.mocked(ipc.applyEdit).mockResolvedValue(okResult() as never);
  show();
  [...document.querySelectorAll('button')].find((b) => b.textContent === 'Add parameter')?.click();
  flushSync();
  const input = document.querySelector('.param-row input') as HTMLInputElement;
  type(input, 'user');
  await tick();
  expect(ipc.applyEdit).toHaveBeenCalledWith('a', { kind: 'setMeta', meta: meta({ params: [{ name: 'user', default: null }] }) });
});

test('rejected edit shows message under field', async () => {
  vi.mocked(ipc.applyEdit).mockRejectedValue({ code: 'INVALID_ARGUMENT', message: 'timeout out of range', details: null });
  show();
  type(field('Timeout (ms)'), '5');
  await tick();
  expect(document.body.textContent).toContain('timeout out of range');
  expect(field('Timeout (ms)').getAttribute('aria-invalid')).toBe('true');
});

test('read-only shows hint instead of fields', () => {
  show({ readOnly: { foundVersion: 3, supportedVersion: 1 } });
  expect(document.body.textContent).toContain('Open a test to edit its settings.');
  expect(document.querySelector('input')).toBeNull();
});

test('blur without a change applies no edit', async () => {
  show({ tags: ['a'], timeoutMs: 5, params: [{ name: 'u', default: null }] });
  for (const el of document.querySelectorAll('input, textarea')) el.dispatchEvent(new FocusEvent('blur'));
  await tick();
  expect(ipc.applyEdit).not.toHaveBeenCalled();
});
