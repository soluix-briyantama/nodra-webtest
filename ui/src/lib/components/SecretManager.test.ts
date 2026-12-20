import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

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

import SecretManager from './SecretManager.svelte';
import { secrets } from '../state/secrets.svelte';

const flush = async () => {
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
};
const inputByLabel = (label: string): HTMLInputElement => {
  const l = [...document.querySelectorAll('label')].find((x) =>
    x.textContent?.trim().startsWith(label),
  );
  const el = l?.querySelector('input');
  if (!el) throw new Error(`missing input for ${label}`);
  return el;
};
const set = (el: HTMLInputElement, v: string) => {
  el.value = v;
  el.dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
};

let app: Record<string, unknown> | undefined;

beforeEach(() => {
  vi.clearAllMocks();
  secrets.list = null;
  secrets.error = null;
  secrets.busy = false;
});

afterEach(() => {
  if (app) void unmount(app);
  document.body.innerHTML = '';
});

describe('SecretManager', () => {
  it('saves a secret, clears the password input, and displays fixed mask', async () => {
    ipc.listSecrets
      .mockResolvedValueOnce({ secrets: [], readOnly: false })
      .mockResolvedValueOnce({
        secrets: [{ name: 'admin_pass', isSet: true }],
        readOnly: false,
      });
    ipc.setSecret.mockResolvedValueOnce({ name: 'admin_pass', isSet: true });

    app = mount(SecretManager, { target: document.body, props: { oncancel: () => {} } });
    await flush();

    const nameInput = inputByLabel('Secret name');
    const valueInput = inputByLabel('Secret value');
    set(nameInput, 'admin_pass');
    set(valueInput, 'S3cr3t!Pass');

    document.querySelector('form')?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await vi.waitFor(() => {
      flushSync();
      expect(valueInput.value).toBe('');
    });

    expect(ipc.setSecret).toHaveBeenCalledWith('admin_pass', 'S3cr3t!Pass');
    expect(document.body.textContent).toContain('••••••');
    expect(document.body.textContent).not.toContain('S3cr3t!Pass');
  });

  it('rejects secret shorter than 4 characters client-side', async () => {
    ipc.listSecrets.mockResolvedValueOnce({ secrets: [], readOnly: false });
    app = mount(SecretManager, { target: document.body, props: { oncancel: () => {} } });
    await flush();

    set(inputByLabel('Secret name'), 'short_pw');
    set(inputByLabel('Secret value'), 'abc');

    document.querySelector('form')?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await flush();

    expect(document.querySelector('[role="alert"]')?.textContent).toContain('at least 4 characters');
    expect(ipc.setSecret).not.toHaveBeenCalled();
  });
});
