import { beforeEach, describe, expect, it, vi } from 'vitest';

const ipc = vi.hoisted(() => ({
  normalize: (e: unknown) =>
    typeof e === 'object' && e !== null && 'code' in e
      ? e
      : { code: 'INTERNAL', message: String(e), details: null },
  listSecrets: vi.fn(),
  setSecret: vi.fn(),
  bindSecret: vi.fn(),
  deleteSecret: vi.fn(),
}));

vi.mock('../ipc', () => ipc);

import { secrets } from './secrets.svelte';

beforeEach(() => {
  vi.clearAllMocks();
  secrets.list = null;
  secrets.error = null;
  secrets.busy = false;
});

describe('secrets state', () => {
  it('loads and sets secrets without exposing plaintext', async () => {
    ipc.listSecrets
      .mockResolvedValueOnce({ secrets: [], readOnly: false })
      .mockResolvedValueOnce({
        secrets: [{ name: 'admin_pass', isSet: true }],
        readOnly: false,
      });
    ipc.setSecret.mockResolvedValueOnce({ name: 'admin_pass', isSet: true });

    await secrets.load();
    expect(secrets.list?.secrets).toEqual([]);

    const ok = await secrets.set('admin_pass', 'S3cr3t!Pass');
    expect(ok).toBe(true);
    expect(ipc.setSecret).toHaveBeenCalledWith('admin_pass', 'S3cr3t!Pass');
    expect(secrets.list?.secrets).toEqual([{ name: 'admin_pass', isSet: true }]);
  });

  it('records normalized error on failure', async () => {
    ipc.setSecret.mockRejectedValueOnce({
      code: 'INVALID_ARGUMENT',
      message: 'too short',
      details: null,
    });
    const ok = await secrets.set('admin_pass', '123');
    expect(ok).toBe(false);
    expect(secrets.error?.code).toBe('INVALID_ARGUMENT');
  });
});
