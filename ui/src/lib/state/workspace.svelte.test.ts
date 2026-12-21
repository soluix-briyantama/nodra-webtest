import { beforeEach, expect, test, vi } from 'vitest';
import type { WorkspaceInfoDto } from '../ipc';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  openWorkspace: vi.fn(),
  reloadFile: vi.fn(),
  listTests: vi.fn().mockResolvedValue([]),
  listRecent: vi.fn().mockResolvedValue([]),
  onWorkspaceChanged: vi.fn(),
}));
import * as ipc from '../ipc';
import { workspace } from './workspace.svelte';

const info: WorkspaceInfoDto = { root: 'C:\\w', name: 'W', id: null, readOnly: null, history: { kind: 'ready' }, restricted: false, scriptLocations: [] };

beforeEach(() => vi.clearAllMocks());

test('open sets info', async () => {
  vi.mocked(ipc.openWorkspace).mockResolvedValue(info);
  expect(await workspace.open('C:\\w')).toBe(true);
  expect(workspace.info).toEqual(info);
});

test('only manifest changes are kept; reload(true) clears', async () => {
  let cb: (c: { path: string; kind: 'modified'; conflict: boolean }) => void = () => {};
  vi.mocked(ipc.onWorkspaceChanged).mockImplementation((f) => {
    cb = f;
    return Promise.resolve(() => {});
  });
  await workspace.init();
  cb({ path: 'tests/a.yml', kind: 'modified', conflict: false });
  expect(workspace.externalChanges['noj-test.workspace.yml']).toBeUndefined();
  cb({ path: 'noj-test.workspace.yml', kind: 'modified', conflict: true });
  expect(workspace.externalChanges['noj-test.workspace.yml']?.conflict).toBe(true);
  vi.mocked(ipc.reloadFile).mockResolvedValue(info);
  await workspace.reload(true);
  expect(ipc.reloadFile).toHaveBeenCalledWith('noj-test.workspace.yml', true);
  expect(workspace.externalChanges['noj-test.workspace.yml']).toBeUndefined();
});

test('non-IPC throw is normalized to INTERNAL', async () => {
  vi.mocked(ipc.openWorkspace).mockRejectedValue(new Error('boom'));
  expect(await workspace.open('x')).toBe(false);
  expect(workspace.error?.code).toBe('INTERNAL');
  expect(workspace.errorOp).toBe('Open');
});
