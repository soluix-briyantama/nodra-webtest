import { PRODUCT_NAME } from '../product';
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';

vi.mock('../ipc', async () => {
  const h = await import('../state/ui-test-helpers');
  const m = h.ipcMock();
  const all = { ...m, runStart: () => Promise.resolve({ runId: 'r1' }), runControl: () => Promise.resolve() };
  return Object.fromEntries(Object.entries(all).map(([k, v]) => [k, typeof v === 'function' && k !== 'normalize' ? vi.fn(v) : v]));
});
import type { StepDto } from '../ipc';
import * as ipc from '../ipc';
import { run } from '../state/run.svelte';
import { tests } from '../state/tests.svelte';
import { mockDoc } from '../state/ui-test-helpers';
import TestEditor from './TestEditor.svelte';

const tick = () => new Promise((r) => setTimeout(r));
const btn = (t: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === t);
let app: ReturnType<typeof mount>;
afterEach(() => {
  void unmount(app);
  tests.reset();
  run.reset();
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
  expect(document.body.textContent).toContain(`Opened read-only: this file was saved by a newer ${PRODUCT_NAME} (schema 3)`);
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

const two: StepDto[] = [
  { id: 's1', action: 'click', target: 'x', value: '', options: '', enabled: true },
  { id: 's2', action: 'click', target: 'y', value: '', options: '', enabled: true },
];
const key = (k: string, o: KeyboardEventInit = {}) => window.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...o }));

test('Run, Run from here, Run selected step send selections', async () => {
  show({ steps: two });
  expect(document.querySelector('[role=toolbar][aria-label=Run]')?.textContent).toContain('Run: Idle');
  expect(btn('Run from here')?.disabled).toBe(true);
  btn('Run')?.click();
  await tick();
  expect(ipc.runStart).toHaveBeenLastCalledWith('a', { kind: 'all' }, expect.any(Function), {
    environment: null,
    dataPath: null,
    recordVideo: false,
    videoMode: 'off',
    screenshotMode: 'on-failure',
  });
  run.reset();
  tests.selectedId = 's2';
  flushSync();
  btn('Run from here')?.click();
  await tick();
  run.reset();
  flushSync();
  run.reset();
  btn('Run selected step')?.click();
  await tick();
  expect(ipc.runStart).toHaveBeenLastCalledWith('a', { kind: 'steps', stepIds: ['s2'] }, expect.any(Function), {
    environment: null,
    dataPath: null,
    recordVideo: false,
    videoMode: 'off',
    screenshotMode: 'on-failure',
  });
});

test('Video and Screenshot capture selects forward modes to runStart', async () => {
  vi.mocked(ipc.detectFfmpeg).mockResolvedValue({ available: true, path: 'ffmpeg', version: null });
  show({ steps: two });
  await tick();
  flushSync();
  const videoSel = document.querySelector<HTMLSelectElement>('select[aria-label="Video"]')!;
  const shotSel = document.querySelector<HTMLSelectElement>('select[aria-label="Screenshot"]')!;
  videoSel.value = 'always';
  videoSel.dispatchEvent(new Event('change', { bubbles: true }));
  shotSel.value = 'on-finish';
  shotSel.dispatchEvent(new Event('change', { bubbles: true }));
  flushSync();
  btn('Run')?.click();
  await tick();
  expect(ipc.runStart).toHaveBeenLastCalledWith('a', { kind: 'all' }, expect.any(Function), {
    environment: null,
    dataPath: null,
    recordVideo: true,
    videoMode: 'always',
    screenshotMode: 'on-finish',
  });
});

test('F5, Shift+F5, F10 map to run controls; edit buttons locked while running', async () => {
  show({ steps: two });
  key('F5');
  await tick();
  expect(ipc.runStart).toHaveBeenCalledTimes(1);
  run.phase = 'running';
  flushSync();
  expect(btn('Add step')?.disabled).toBe(true);
  expect(btn('Run')?.disabled).toBe(true);
  run.runId = 'r1';
  key('F5', { ctrlKey: true, shiftKey: true });
  await tick();
  expect(ipc.runControl).toHaveBeenCalledWith('r1', 'pause');
  run.phase = 'paused';
  flushSync();
  key('F10');
  key('F5');
  key('F5', { shiftKey: true });
  await tick();
  expect(vi.mocked(ipc.runControl).mock.calls.map((c) => c[1])).toEqual(['pause', 'stepOver', 'resume', 'stop']);
});

test('Ctrl+Shift+Enter on a gridcell runs the step and opens no editor', async () => {
  show({ steps: two });
  const td = document.querySelector<HTMLElement>('td[data-row="1"][data-col="3"]')!;
  td.focus();
  td.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }));
  flushSync();
  await tick();
  expect(document.querySelector('.cell-edit')).toBeNull();
  expect(ipc.runStart).toHaveBeenCalledWith('a', { kind: 'steps', stepIds: [expect.any(String)] }, expect.any(Function), {
    environment: null,
    dataPath: null,
    recordVideo: false,
    videoMode: 'off',
    screenshotMode: 'on-failure',
  });
});

test('focus moves to Stop after Run and back to Run after finish', async () => {
  show({ steps: two });
  btn('Run')?.focus();
  run.phase = 'running';
  flushSync();
  expect(document.activeElement).toBe(btn('Stop'));
  run.phase = 'finished';
  flushSync();
  expect(document.activeElement).toBe(btn('Run'));
});

test('run summary is announced once', async () => {
  show({ steps: two });
  run.apply({ kind: 'started', runId: 'r', testPath: 'a', testName: 'a', startedAt: '', totalSteps: 2 });
  run.apply({ kind: 'finished', status: 'passed', error: null, attempts: 1, durationMs: 1 });
  flushSync();
  const n = [...document.querySelectorAll('[role=status]')].filter((e) => e.textContent?.includes('All steps passed')).length;
  expect(n).toBe(1);
});

test('keys ignored inside a cell editor', async () => {
  show({ steps: two });
  const td = document.querySelector<HTMLElement>('td[data-row="0"][data-col="3"]')!;
  td.focus();
  td.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  flushSync();
  document.querySelector('input.cell-edit')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'F5', bubbles: true, cancelable: true }));
  await tick();
  expect(ipc.runStart).not.toHaveBeenCalled();
});

test('BROWSER_UNAVAILABLE alert text', async () => {
  vi.mocked(ipc.runStart).mockRejectedValue({ code: 'BROWSER_UNAVAILABLE', message: 'no Chrome or Edge was found', details: null });
  show({ steps: two });
  btn('Run')?.click();
  await tick();
  expect(document.querySelector('[role=alert]')?.textContent).toBe(
    `Run failed: no Chrome or Edge was found (BROWSER_UNAVAILABLE). Install Chrome or Edge, then reopen ${PRODUCT_NAME}, or pick another browser in the profile.`,
  );
});

test('an open cell editor does not follow to another test with the same step ids', async () => {
  show({ steps: two });
  tests.docs = { ...tests.docs, b: mockDoc({ path: 'b', steps: two }) };
  const td = document.querySelector<HTMLElement>('td[data-row="0"][data-col="3"]')!;
  td.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
  flushSync();
  expect(document.querySelector('.cell-edit')).not.toBeNull();
  tests.activePath = 'b';
  flushSync();
  expect(document.querySelector('.cell-edit')).toBeNull();
});

test('run results show only on the test that ran', async () => {
  show({ steps: two });
  tests.docs = { ...tests.docs, b: mockDoc({ path: 'b', steps: two }) };
  btn('Run')?.click();
  await tick();
  run.apply({ kind: 'finished', status: 'passed', error: null, attempts: 1, durationMs: 1 });
  flushSync();
  const result = () => document.querySelector('section[aria-label="Run result"]');
  expect(result()).not.toBeNull();
  tests.activePath = 'b';
  flushSync();
  expect(result()).toBeNull();
});
