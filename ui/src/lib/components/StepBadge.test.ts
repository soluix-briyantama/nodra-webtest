import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test } from 'vitest';
import StepBadge from './StepBadge.svelte';

let app: ReturnType<typeof mount>;
afterEach(() => void unmount(app));
const text = (props: Record<string, unknown>) => {
  app = mount(StepBadge, { target: document.body, props: props as never });
  flushSync();
  return document.body.textContent;
};

test('every kind shows icon and text', () => {
  for (const [k, t, ic] of [['passed', 'Passed', 'ic-check'], ['failed', 'Failed', 'ic-x'], ['errored', 'Errored', 'ic-alert'], ['skipped', 'Skipped', 'ic-circle'], ['running', 'Running', 'ic-circle-dashed'], ['paused', 'Paused', 'ic-pause'], ['cancelled', 'Stopped', 'ic-ban']]) {
    document.body.innerHTML = '';
    expect(text({ kind: k })).toBe(t);
    expect(document.querySelector(`i.${ic}`)).not.toBeNull();
    unmount(app);
  }
  app = mount(StepBadge, { target: document.body, props: { kind: 'passed' } });
});

test('duration and soft', () => {
  expect(text({ kind: 'failed', soft: true, durationMs: 12 })).toBe('Failed (Soft) 12 ms');
});
