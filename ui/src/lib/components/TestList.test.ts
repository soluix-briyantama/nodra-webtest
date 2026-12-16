import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';

vi.mock('../ipc', async () => (await import('../state/ui-test-helpers')).ipcMock());
import { tests } from '../state/tests.svelte';
import { mockDoc } from '../state/ui-test-helpers';
import TestList from './TestList.svelte';

let app: ReturnType<typeof mount>;
afterEach(() => {
  void unmount(app);
  tests.reset();
});

test('empty state', () => {
  app = mount(TestList, { target: document.body });
  expect(document.body.textContent).toContain('No tests yet. Record one or build steps by hand.');
});

test('active item and unsaved text', () => {
  tests.list = [{ path: 'a', name: 'A', tags: [] }, { path: 'b', name: 'B', tags: [] }];
  tests.docs = { a: mockDoc({ dirty: true }) };
  tests.activePath = 'a';
  app = mount(TestList, { target: document.body });
  flushSync();
  const items = [...document.querySelectorAll('li button')];
  expect(items[0]?.getAttribute('aria-current')).toBe('page');
  expect(items[1]?.getAttribute('aria-current')).toBeNull();
  expect(items[0]?.textContent).toContain('unsaved changes');
});

const ctrlN = () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'n', ctrlKey: true, bubbles: true, cancelable: true }));

test('Ctrl+N opens the dialog, but not over another dialog', () => {
  app = mount(TestList, { target: document.body });
  const other = document.createElement('div');
  other.setAttribute('role', 'dialog');
  document.body.append(other);
  ctrlN();
  flushSync();
  expect(document.querySelectorAll('[role=dialog]')).toHaveLength(1);
  other.remove();
  ctrlN();
  flushSync();
  expect(document.querySelectorAll('[role=dialog]')).toHaveLength(1);
  expect(document.querySelector('[role=dialog]')).not.toBe(other);
});
