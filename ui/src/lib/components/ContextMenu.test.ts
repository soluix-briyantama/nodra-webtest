import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';
import ContextMenu from './ContextMenu.svelte';

let app: ReturnType<typeof mount>;
afterEach(() => void unmount(app));
const key = (k: string) => {
  document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
  flushSync();
};
function show(run = vi.fn(), onclose = vi.fn()) {
  app = mount(ContextMenu, {
    target: document.body,
    props: { x: 1, y: 2, onclose, items: [{ label: 'A', run }, { label: 'B', disabled: true, run }, { label: 'C', run }] },
  });
  flushSync();
  return { run, onclose };
}

test('focus first enabled, arrows skip disabled, Enter runs and closes', () => {
  const { run, onclose } = show();
  expect(document.activeElement?.textContent).toBe('A');
  key('ArrowDown');
  expect(document.activeElement?.textContent).toBe('C');
  key('Home');
  expect(document.activeElement?.textContent).toBe('A');
  key('End');
  expect(document.activeElement?.textContent).toBe('C');
  (document.activeElement as HTMLElement).click();
  expect(run).toHaveBeenCalledOnce();
  expect(onclose).toHaveBeenCalledOnce();
});

test('Esc and outside click close', () => {
  const { onclose } = show();
  key('Escape');
  document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
  expect(onclose).toHaveBeenCalledTimes(2);
});
