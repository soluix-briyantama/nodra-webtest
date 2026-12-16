import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';

vi.mock('../ipc', () => ({
  pickFolder: vi.fn(),
  openWorkspace: vi.fn().mockResolvedValue({ root: 'r', name: 'n', id: null, readOnly: null, history: { kind: 'ready' } }),
  listRecent: vi.fn().mockResolvedValue([]),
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
