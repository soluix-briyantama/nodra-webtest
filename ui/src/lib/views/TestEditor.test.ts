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
import TestEditor from './TestEditor.svelte';

const tick = () => new Promise((r) => setTimeout(r));
const btn = (t: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === t);
let app: ReturnType<typeof mount>;
afterEach(() => {
  void unmount(app);
  tests.reset();
  vi.clearAllMocks();
});
const show = (over = {}) => {
  tests.docs = { a: mockDoc(over) };
  tests.activePath = 'a';
  app = mount(TestEditor, { target: document.body });
  flushSync();
};

test('empty state', () => {
  app = mount(TestEditor, { target: document.body });
  expect(document.body.textContent).toContain('Select a test, or create one.');
});

test('read-only banner and raw', () => {
  show({ readOnly: { foundVersion: 3, supportedVersion: 1 }, raw: 'garbage: [' });
  expect(document.body.textContent).toContain('Opened read-only: this file was saved by a newer Testlite (schema 3)');
  expect(document.querySelector('pre')?.textContent).toBe('garbage: [');
  expect(document.querySelector('table')).toBeNull();
});

test('external change reloads directly when no conflict', async () => {
  vi.mocked(ipc.reloadTest).mockResolvedValue(mockDoc());
  show();
  tests.externalChanges = { 'tests/a.yml': { path: 'tests/a.yml', kind: 'modified', conflict: false } };
  flushSync();
  expect(document.body.textContent).toContain('File changed on disk. Reload or keep your edits');
  btn('Reload')?.click();
  await tick();
  expect(ipc.reloadTest).toHaveBeenCalledWith('a', false);
});

test('conflict asks first; Esc cancels; Discard reloads', async () => {
  vi.mocked(ipc.reloadTest).mockResolvedValue(mockDoc());
  show({ dirty: true });
  tests.externalChanges = { 'tests/a.yml': { path: 'tests/a.yml', kind: 'modified', conflict: true } };
  flushSync();
  btn('Reload')?.click();
  flushSync();
  const dlg = document.querySelector('[role=dialog]');
  expect(dlg?.textContent).toContain('Discard your unsaved edits to tests/a.yml?');
  dlg?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  flushSync();
  expect(document.querySelector('[role=dialog]')).toBeNull();
  expect(ipc.reloadTest).not.toHaveBeenCalled();
  btn('Reload')?.click();
  flushSync();
  btn('Discard edits')?.click();
  await tick();
  expect(ipc.reloadTest).toHaveBeenCalledWith('a', true);
});

test('save disabled when clean, enabled with unsaved text when dirty', () => {
  show();
  expect(btn('Save')?.disabled).toBe(true);
  expect(document.body.textContent).not.toContain('Unsaved changes');
  void unmount(app);
  show({ dirty: true });
  expect(btn('Save')?.disabled).toBe(false);
  expect(document.body.textContent).toContain('Unsaved changes');
});

test('undo/redo aria-labels carry the next label', () => {
  show();
  expect(btn('Undo')?.disabled).toBe(true);
  tests.stack('a').push({ label: 'Delete step', undo: { kind: 'deleteStep', id: 's1' }, redo: { kind: 'deleteStep', id: 's1' } });
  flushSync();
  expect(btn('Undo')?.getAttribute('aria-label')).toBe('Undo: Delete step');
});

test('circular call save error text', async () => {
  vi.mocked(ipc.saveTest).mockRejectedValue({ code: 'CIRCULAR_CALL', message: 'x', details: { cycle: ['a', 'b', 'a'] } });
  show({ dirty: true });
  btn('Save')?.click();
  await tick();
  expect(document.querySelector('[role=alert]')?.textContent).toBe(
    'Save failed: circular call a -> b -> a (CIRCULAR_CALL). Remove one of the run test steps in the loop, then save.',
  );
});

test('Ctrl+S inside a cell editor does not save', async () => {
  show({ dirty: true, steps: [{ id: 's1', action: 'click', target: 'x', value: '', options: '', enabled: true }] });
  const td = document.querySelector<HTMLElement>('td[data-row="0"][data-col="3"]')!;
  td.focus();
  td.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  flushSync();
  const input = document.querySelector<HTMLInputElement>('input.cell-edit')!;
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true, bubbles: true, cancelable: true }));
  await tick();
  expect(ipc.saveTest).not.toHaveBeenCalled();
});
