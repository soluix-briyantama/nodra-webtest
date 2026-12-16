import { flushSync, mount, unmount } from 'svelte';
import { expect, test } from 'vitest';
import App from './App.svelte';

test('button counts clicks', () => {
  const app = mount(App, { target: document.body });
  const btn = document.querySelector('button');
  expect(btn?.textContent).toBe('Clicks: 0');
  btn?.click();
  flushSync();
  expect(btn?.textContent).toBe('Clicks: 1');
  void unmount(app);
});
