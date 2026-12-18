import { expect, test } from 'vitest';
import { view } from './view.svelte';

test('view transitions', () => {
  expect(view.current).toEqual({ kind: 'editor' });
  view.showHistory();
  expect(view.current).toEqual({ kind: 'history' });
  view.showRun('R1');
  expect(view.current).toEqual({ kind: 'run', runId: 'R1' });
  view.showEditor();
  expect(view.current).toEqual({ kind: 'editor' });
});
