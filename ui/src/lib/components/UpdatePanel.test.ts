import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  appSettingsGet: vi.fn(),
  appSettingsSetUpdateCheck: vi.fn().mockResolvedValue(undefined),
  updateCheck: vi.fn(),
  updateInstall: vi.fn().mockResolvedValue(undefined),
}));
import * as ipc from '../ipc';
import { update } from '../state/update.svelte';
import UpdatePanel from './UpdatePanel.svelte';

const btn = (t: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(t)) as HTMLButtonElement | undefined;
let app: ReturnType<typeof mount>;

async function show() {
  app = mount(UpdatePanel, { target: document.body });
  flushSync();
}
beforeEach(() => {
  update.settings = { updateCheck: false };
  update.available = null;
  update.message = null;
  update.error = null;
  update.busy = false;
});

afterEach(() => {
  void unmount(app);
  document.body.innerHTML = '';
  vi.clearAllMocks();
});

test('auto check skipped when setting off', async () => {
  vi.mocked(ipc.appSettingsGet).mockResolvedValue({ updateCheck: false });
  await show();
  await update.init();
  expect(ipc.updateCheck).not.toHaveBeenCalled();
});

test('auto check runs once when setting on', async () => {
  vi.mocked(ipc.appSettingsGet).mockResolvedValue({ updateCheck: true });
  vi.mocked(ipc.updateCheck).mockResolvedValue(null);
  await show();
  await update.init();
  expect(ipc.updateCheck).toHaveBeenCalledTimes(1);
  expect(ipc.updateCheck).toHaveBeenCalledWith(false);
});

test('install waits for dialog confirm', async () => {
  vi.mocked(ipc.appSettingsGet).mockResolvedValue({ updateCheck: false });
  await show();
  await update.init();
  vi.mocked(ipc.updateCheck).mockResolvedValue({ version: '1.2.0', notes: null });
  await update.checkNow();
  flushSync();
  expect(ipc.updateInstall).not.toHaveBeenCalled();
  expect(document.body.textContent).toContain('Version 1.2.0 is available. Install and restart?');
  btn('Install')?.click();
  await vi.waitFor(() => expect(ipc.updateInstall).toHaveBeenCalled());
  expect(ipc.updateInstall).toHaveBeenCalledTimes(1);
});

test('cancel clears dialog without installing', async () => {
  vi.mocked(ipc.appSettingsGet).mockResolvedValue({ updateCheck: false });
  await show();
  await update.init();
  vi.mocked(ipc.updateCheck).mockResolvedValue({ version: '1.2.0', notes: null });
  await update.checkNow();
  flushSync();
  btn('Cancel')?.click();
  flushSync();
  expect(ipc.updateInstall).not.toHaveBeenCalled();
  expect(document.body.textContent).not.toContain('Install and restart');
});
