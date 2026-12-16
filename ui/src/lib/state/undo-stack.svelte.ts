import type { EditCommand } from '../ipc';

export type Entry = { label: string; undo: EditCommand; redo: EditCommand };

// ponytail: cap 200 entries, raise if users hit it
const CAP = 200;

const capped = (list: Entry[], e: Entry): Entry[] => [...list, e].slice(-CAP);

export class UndoStack {
  undo = $state.raw<Entry[]>([]);
  redo = $state.raw<Entry[]>([]);

  canUndo = $derived(this.undo.length > 0);
  canRedo = $derived(this.redo.length > 0);
  nextUndoLabel = $derived(this.undo.at(-1)?.label ?? '');
  nextRedoLabel = $derived(this.redo.at(-1)?.label ?? '');

  /** A new edit: clears redo. */
  push(e: Entry): void {
    this.undo = capped(this.undo, e);
    this.redo = [];
  }
  popUndo(): Entry | undefined {
    const e = this.undo.at(-1);
    if (e) this.undo = this.undo.slice(0, -1);
    return e;
  }
  popRedo(): Entry | undefined {
    const e = this.redo.at(-1);
    if (e) this.redo = this.redo.slice(0, -1);
    return e;
  }
  /** After a successful redo, or to restore an entry whose undo failed. */
  pushUndoKeepRedo(e: Entry): void {
    this.undo = capped(this.undo, e);
  }
  /** After a successful undo, or to restore an entry whose redo failed. */
  pushRedoOnly(e: Entry): void {
    this.redo = capped(this.redo, e);
  }
  clear(): void {
    this.undo = [];
    this.redo = [];
  }
}
