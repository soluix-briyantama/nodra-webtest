import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  pickFolder: vi.fn(),
  createWorkspace: vi.fn(),
  openWorkspace: vi.fn().mockResolvedValue({ root: 'r', name: 'n', id: null, readOnly: null, history: { kind: 'ready' } }),
  listRecent: vi.fn().mockResolvedValue([]),
  detectBrowsers: vi.fn().mockResolvedValue({ browsers: [], noneFound: true }),
  listProfiles: vi.fn().mockResolvedValue({ profiles: [], defaultProfile: null, readOnly: false }),
  appSettingsGet: vi.fn().mockResolvedValue({ updateCheck: false }),
  appSettingsSetUpdateCheck: vi.fn(),
  updateCheck: vi.fn(),
  updateInstall: vi.fn(),
}));
import * as ipc from '../ipc';
import { workspace } from '../state/workspace.svelte';
import Welcome from './Welcome.svelte';

const tick = () => new Promise((r) => setTimeout(r));
const btn = (t: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(t));
let app: ReturnType<typeof mount>;
afterEach(() => {
  void unmount(app);
  workspace.recent = [];
  vi.clearAllMocks();
});

test('empty state', () => {
  app = mount(Welcome, { target: document.body });
  expect(document.body.textContent).toContain('A workspace is a folder that holds your tests.');
  expect(btn('Create workspace')).toBeTruthy();
  expect(btn('Open workspace')).toBeTruthy();
});

test('recent click opens that path', async () => {
  workspace.recent = [{ path: 'C:\\w', name: 'W', lastOpenedAt: '2026-01-01T00:00:00.000Z' }];
  app = mount(Welcome, { target: document.body });
  flushSync();
  btn('C:\\w')?.click();
  await tick();
  expect(ipc.openWorkspace).toHaveBeenCalledWith('C:\\w');
});

test('cancelled pick does nothing', async () => {
  vi.mocked(ipc.pickFolder).mockResolvedValue(null);
  app = mount(Welcome, { target: document.body });
  btn('Open workspace')?.click();
  await tick();
  expect(ipc.openWorkspace).not.toHaveBeenCalled();
  expect(document.querySelector('[role=dialog]')).toBeNull();
});

test('create error does not leak as Open failed after cancel; dialog focus + trap', async () => {
  vi.mocked(ipc.pickFolder).mockResolvedValue('C:\\f');
  vi.mocked(ipc.createWorkspace).mockRejectedValue({ code: 'WORKSPACE_EXISTS', message: 'x', details: null });
  app = mount(Welcome, { target: document.body });
  btn('Create workspace')?.click();
  await tick();
  const dlg = document.querySelector('[role=dialog]');
  expect(document.activeElement).toBe(dlg?.querySelector('input'));
  (dlg?.querySelector('button[type=submit]') as HTMLElement).click();
  await tick();
  expect(dlg?.textContent).toContain('Create failed');
  const last = [...(dlg?.querySelectorAll('button') ?? [])].pop() as HTMLElement;
  last.focus();
  const ev = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
  last.dispatchEvent(ev);
  expect(ev.defaultPrevented).toBe(true);
  expect(dlg?.contains(document.activeElement)).toBe(true);
  dlg?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await tick();
  expect(document.body.textContent).not.toContain('Open failed');
  expect(workspace.error).toBeNull();
});

test('buttons disabled while busy', () => {
  workspace.recent = [{ path: 'C:\\w', name: 'W', lastOpenedAt: 't' }];
  workspace.busy = true;
  app = mount(Welcome, { target: document.body });
  flushSync();
  const bs = [...document.querySelectorAll<HTMLButtonElement>('main > .row button')];
  expect(bs.length).toBe(2);
  expect(bs.every((b) => b.disabled)).toBe(true);
  workspace.busy = false;
});

test('pickFolder rejection lands in workspace.error', async () => {
  vi.mocked(ipc.pickFolder).mockRejectedValue(new Error('boom'));
  app = mount(Welcome, { target: document.body });
  btn('Open workspace')?.click();
  await tick();
  expect(workspace.error?.code).toBe('INTERNAL');
  workspace.error = null;
});
