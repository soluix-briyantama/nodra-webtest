import { PRODUCT_NAME } from '../product';
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';
import type { WorkspaceInfoDto } from '../ipc';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  reloadFile: vi.fn().mockResolvedValue(null),
  closeWorkspace: vi.fn(),
  onWindowCloseRequested: vi.fn().mockResolvedValue(() => {}),
  destroyWindow: vi.fn().mockResolvedValue(undefined),
  listRecent: vi.fn().mockResolvedValue([]),
  detectBrowsers: vi.fn().mockResolvedValue({ browsers: [], noneFound: true }),
  listProfiles: vi.fn().mockResolvedValue({ profiles: [], defaultProfile: null, readOnly: false }),
  saveProfile: vi.fn(),
  pickFolder: vi.fn(),
  listHistory: vi.fn(),
  getRun: vi.fn(),
  deleteRun: vi.fn(),
  listEnvironments: vi.fn().mockResolvedValue([]),
  saveEnvironment: vi.fn(),
  deleteEnvironment: vi.fn(),
  detectFfmpeg: vi.fn().mockResolvedValue({ available: false, path: null, version: null }),
  listSuites: vi.fn().mockResolvedValue([]),
  pruneRetention: vi.fn().mockResolvedValue({ runsDeleted: 0, filesDeleted: 0 }),
  exportReport: vi.fn().mockResolvedValue('report.html'),
}));
import * as ipc from '../ipc';
import { tests } from '../state/tests.svelte';
import { mockDoc } from '../state/ui-test-helpers';
import { view } from '../state/view.svelte';
import { workspace } from '../state/workspace.svelte';
import Workspace from './Workspace.svelte';

const base: WorkspaceInfoDto = { root: 'C:\\w', name: 'W', id: null, readOnly: null, history: { kind: 'ready' }, restricted: false, scriptLocations: [] };
const tick = () => new Promise((r) => setTimeout(r));
const btn = (t: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === t);
let app: ReturnType<typeof mount>;
afterEach(() => {
  void unmount(app);
  workspace.info = null;
  workspace.externalChanges = {};
  tests.reset();
  vi.clearAllMocks();
});
const show = (info: WorkspaceInfoDto) => {
  workspace.info = info;
  app = mount(Workspace, { target: document.body });
  flushSync();
};

test('read-only banner', () => {
  show({ ...base, readOnly: { foundVersion: 3, supportedVersion: 1 } });
  expect(document.body.textContent).toContain(`Opened read-only: this file was saved by a newer ${PRODUCT_NAME} (schema 3)`);
});

test('history unavailable banner', () => {
  show({ ...base, history: { kind: 'unavailable', code: 'CORRUPT', message: 'bad db' } });
  expect(document.body.textContent).toContain('History unavailable: bad db (CORRUPT)');
});

test('conflict reload asks first; Esc cancels; Discard reloads', async () => {
  show(base);
  workspace.externalChanges = { 'noj-test.workspace.yml': { path: 'noj-test.workspace.yml', kind: 'modified', conflict: true } };
  flushSync();
  expect(document.body.textContent).toContain('File changed on disk. Reload or keep your edits');
  btn('Reload')?.click();
  flushSync();
  const dlg = document.querySelector('[role=dialog]');
  expect(dlg?.textContent).toContain('Discard your unsaved edits to noj-test.workspace.yml?');
  dlg?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  flushSync();
  expect(document.querySelector('[role=dialog]')).toBeNull();
  expect(ipc.reloadFile).not.toHaveBeenCalled();
  btn('Reload')?.click();
  flushSync();
  btn('Discard edits')?.click();
  await tick();
  expect(ipc.reloadFile).toHaveBeenCalledWith('noj-test.workspace.yml', true);
});

test('focus leaves body after discard; busy disables buttons', async () => {
  show(base);
  workspace.externalChanges = { 'noj-test.workspace.yml': { path: 'noj-test.workspace.yml', kind: 'modified', conflict: true } };
  flushSync();
  btn('Reload')?.click();
  flushSync();
  vi.mocked(ipc.reloadFile).mockResolvedValue(base);
  btn('Discard edits')?.click();
  await tick();
  expect(document.activeElement).not.toBe(document.body);
  workspace.externalChanges = { 'noj-test.workspace.yml': { path: 'noj-test.workspace.yml', kind: 'modified', conflict: false } };
  workspace.busy = true;
  flushSync();
  const bs = ['Close workspace', 'Reload', 'Keep my edits'].map(btn);
  expect(bs.every((b) => b?.disabled)).toBe(true);
  workspace.busy = false;
});

test('Browser profiles button opens the editor', () => {
  show(base);
  btn('Browser profiles')?.click();
  flushSync();
  expect(document.querySelector('[role=dialog][aria-label="Browser profiles"]')).not.toBeNull();
});

test('History button switches the main area; test list click returns to editor', async () => {
  vi.mocked(ipc.listHistory).mockResolvedValue({ runs: [], nextCursor: null } as never);
  show(base);
  btn('History')?.click();
  await tick();
  flushSync();
  expect(document.querySelector('section[aria-label="History"]')).not.toBeNull();
  expect(document.body.textContent).toContain('No runs yet. Run a test to see its result here.');
  workspace.busy = true;
  flushSync();
  expect(btn('History')?.disabled).toBe(true);
  workspace.busy = false;
  view.showEditor();
  flushSync();
  expect(document.querySelector('section[aria-label="History"]')).toBeNull();
});

test('closing with unsaved edits asks first, for the button and the window', async () => {
  show(base);
  tests.docs = { a: mockDoc({ dirty: true }) };
  flushSync();
  btn('Close workspace')?.click();
  flushSync();
  expect(document.querySelector('[role=dialog]')?.textContent).toContain('tests/a.yml');
  btn('Cancel')?.click();
  flushSync();
  expect(ipc.closeWorkspace).not.toHaveBeenCalled();

  const block = vi.mocked(ipc.onWindowCloseRequested).mock.calls[0]![0];
  expect(block()).toBe(true);
  flushSync();
  btn('Discard and close')?.click();
  expect(ipc.destroyWindow).toHaveBeenCalled();

  tests.docs = { a: mockDoc() };
  expect(block()).toBe(false);
});
