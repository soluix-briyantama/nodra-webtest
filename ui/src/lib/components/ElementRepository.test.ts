import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const ipc = vi.hoisted(() => ({
  normalize: (e: unknown) =>
    typeof e === 'object' && e !== null && 'code' in e
      ? e
      : { code: 'INTERNAL', message: String(e), details: null },
  listElements: vi.fn(),
  saveElement: vi.fn(),
  deleteElement: vi.fn(),
  elementUsage: vi.fn(),
  testLocator: vi.fn(),
}));

vi.mock('../ipc', () => ipc);

import ElementRepository from './ElementRepository.svelte';
import { elements } from '../state/elements.svelte';

let app: Record<string, unknown> | undefined;

beforeEach(() => {
  vi.clearAllMocks();
  elements.items = [];
  elements.error = null;
  elements.busy = false;
});

afterEach(() => {
  if (app) void unmount(app);
  document.body.innerHTML = '';
});

describe('ElementRepository', () => {
  it('lists elements, flags fragile locators, and confirms delete when used', async () => {
    ipc.listElements.mockResolvedValue([
      {
        key: 'login.submit',
        file: 'login',
        name: 'submit',
        description: 'Submit button',
        locatorsJson: '[{"kind":"css","value":".css-1a2b3c4"}]',
        fragile: true,
      },
    ]);
    ipc.elementUsage.mockResolvedValue([
      { testPath: 'login', stepId: 's1', stepIndex: 0 },
    ]);

    app = mount(ElementRepository, { target: document.body });
    await vi.waitFor(() => {
      flushSync();
      expect(document.body.textContent).toContain('login.submit');
    });
    expect(document.body.textContent).toContain('Fragile locator');

    const delBtn = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Delete');
    delBtn?.click();
    await vi.waitFor(() => {
      flushSync();
      expect(document.body.textContent).toContain('used in 1 step(s)');
    });
    expect(ipc.deleteElement).not.toHaveBeenCalled();
  });
});
