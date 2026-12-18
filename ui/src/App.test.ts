import { flushSync, mount, unmount } from 'svelte';
import { expect, test, vi } from 'vitest';

vi.mock('./lib/ipc', () => ({
  listRecent: vi.fn().mockResolvedValue([]),
  detectBrowsers: vi.fn().mockResolvedValue({ browsers: [], noneFound: true }),
  listProfiles: vi.fn().mockResolvedValue({ profiles: [], defaultProfile: null, readOnly: false }),
  onWorkspaceChanged: vi.fn().mockResolvedValue(() => {}),
}));
import App from './App.svelte';

test('renders welcome when no workspace is open', () => {
  const app = mount(App, { target: document.body });
  flushSync();
  expect(document.body.textContent).toContain('A workspace is a folder that holds your tests.');
  void unmount(app);
});
