import { expect, test } from 'vitest';
import { UndoStack, type Entry } from './undo-stack.svelte';

const e = (n: number): Entry => ({ label: `L${n}`, undo: { kind: 'deleteStep', id: `s${n}` }, redo: { kind: 'deleteStep', id: `s${n}` } });

test('push clears redo, labels follow top', () => {
  const s = new UndoStack();
  s.push(e(1));
  s.push(e(2));
  expect(s.nextUndoLabel).toBe('L2');
  const top = s.popUndo()!;
  s.pushRedoOnly(top);
  expect(s.canRedo).toBe(true);
  expect(s.nextRedoLabel).toBe('L2');
  s.push(e(3));
  expect(s.canRedo).toBe(false);
});

test('cap drops oldest', () => {
  const s = new UndoStack();
  for (let i = 0; i < 205; i++) s.push(e(i));
  expect(s.undo).toHaveLength(200);
  expect(s.undo[0]?.label).toBe('L5');
});

test('pushUndoKeepRedo keeps redo; clear empties', () => {
  const s = new UndoStack();
  s.pushRedoOnly(e(1));
  s.pushUndoKeepRedo(e(2));
  expect(s.canUndo && s.canRedo).toBe(true);
  s.clear();
  expect(s.canUndo || s.canRedo).toBe(false);
  expect(s.popUndo()).toBeUndefined();
});
