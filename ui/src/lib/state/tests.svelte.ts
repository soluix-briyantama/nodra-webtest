import * as ipc from '../ipc';
import type { EditCommand, IpcError, StepField, TestDocDto, TestMeta, TestSummaryDto, ValidationIssueDto, WorkspaceChangedDto } from '../ipc';
import { UndoStack, type Entry } from './undo-stack.svelte';

const idOf = (v: unknown): string | null =>
  typeof v === 'object' && v !== null && 'id' in v && typeof v.id === 'string' ? v.id : null;

/** Step to select after applying `c`, when readable from the command. */
const affected = (c: EditCommand): string | null => {
  switch (c.kind) {
    case 'deleteStep':
    case 'duplicateStep':
    case 'moveStep':
    case 'setEnabled':
    case 'setStepField':
      return c.id;
    case 'insertStep':
    case 'replaceStep':
      return idOf(c.step);
    case 'addStep':
    case 'setMeta':
      return null;
    default: {
      const unreachable: never = c;
      return unreachable;
    }
  }
};

class TestsState {
  list = $state.raw<TestSummaryDto[]>([]);
  docs = $state.raw<Record<string, TestDocDto>>({});
  issues = $state.raw<Record<string, ValidationIssueDto[]>>({});
  activePath = $state.raw<string | null>(null);
  selectedId = $state.raw<string | null>(null);
  error = $state.raw<IpcError | null>(null);
  errorOp = $state.raw('Request');
  busy = $state.raw(false);
  #pending = 0;
  announcement = $state.raw('');
  /** Keyed by workspace-relative file (`tests/<path>.yml`). */
  externalChanges = $state.raw<Record<string, WorkspaceChangedDto>>({});

  #stacks = new Map<string, UndoStack>();
  #validating = new Set<string>();
  #again = new Set<string>();

  /** Workspace-relative files of docs with unsaved edits. */
  get unsaved(): string[] {
    return Object.values(this.docs)
      .filter((d) => d.dirty)
      .map((d) => this.fileOf(d.path));
  }

  fileOf(path: string): string {
    return `tests/${path}.yml`;
  }

  /** Undo stack of an open test (created on demand). */
  stack(path: string): UndoStack {
    let s = this.#stacks.get(path);
    if (!s) this.#stacks.set(path, (s = new UndoStack()));
    return s;
  }

  fail(e: unknown, op: string): void {
    this.error = ipc.normalize(e);
    this.errorOp = op;
  }

  refreshList(): Promise<boolean> {
    return this.#run('Load tests', async () => {
      this.list = await ipc.listTests();
    });
  }

  /** Watcher-driven refresh: never touches `busy`; surfaces a failure only if no error is showing. */
  // Latest-wins: a burst of watcher events (hundreds of files) costs at most two `listTests` calls.
  #refreshing = false;
  #refreshAgain = false;
  async #backgroundRefresh(): Promise<void> {
    if (this.#refreshing) {
      this.#refreshAgain = true;
      return;
    }
    this.#refreshing = true;
    try {
      do {
        this.#refreshAgain = false;
        try {
          this.list = await ipc.listTests();
        } catch (e) {
          if (this.error === null) this.fail(e, 'Load tests');
        }
      } while (this.#refreshAgain);
    } finally {
      this.#refreshing = false;
    }
  }

  create(name: string): Promise<boolean> {
    return this.#run('Create', async () => {
      const doc = await ipc.createTest(name);
      this.#openDoc(doc);
      this.list = await ipc.listTests();
      void this.scheduleValidate(doc.path);
    });
  }

  open(path: string): Promise<boolean> {
    return this.#run('Open', async () => {
      this.#openDoc(await ipc.readTest(path));
      void this.scheduleValidate(path);
    });
  }

  commit(path: string, command: EditCommand): Promise<boolean> {
    return this.#run('Edit', async () => {
      const oldIds = this.docs[path]?.steps.map((s) => s.id) ?? [];
      const r = await ipc.applyEdit(path, command);
      this.#setDoc(r.test);
      this.stack(path).push({ label: r.label, undo: r.undo, redo: r.redo });
      this.announcement = r.label;
      this.#selectAfter(path, command, oldIds, r.test);
      void this.scheduleValidate(path);
    });
  }

  /** Cell edit: null on success, else the rejection message (the table keeps the cell open). */
  async edit(path: string, id: string, field: StepField, text: string): Promise<string | null> {
    this.#begin();
    try {
      const r = await ipc.applyEdit(path, { kind: 'setStepField', id, field, text });
      this.#setDoc(r.test);
      this.stack(path).push({ label: r.label, undo: r.undo, redo: r.redo });
      this.announcement = r.label;
      void this.scheduleValidate(path);
      return null;
    } catch (e) {
      return ipc.normalize(e).message;
    } finally {
      this.#end();
    }
  }

  undo(path: string): Promise<boolean> {
    return this.#replay(path, 'Undo', 'Undid: ', (s) => s.popUndo(), (e) => e.undo, (s, e) => s.pushRedoOnly(e), (s, e) => s.pushUndoKeepRedo(e));
  }

  redo(path: string): Promise<boolean> {
    return this.#replay(path, 'Redo', 'Redid: ', (s) => s.popRedo(), (e) => e.redo, (s, e) => s.pushUndoKeepRedo(e), (s, e) => s.pushRedoOnly(e));
  }

  save(path: string): Promise<boolean> {
    return this.#run('Save', async () => {
      this.#setDoc(await ipc.saveTest(path));
      this.list = await ipc.listTests();
    });
  }

  reload(path: string, discard: boolean): Promise<boolean> {
    return this.#run('Reload', async () => {
      this.#setDoc(await ipc.reloadTest(path, discard));
      this.stack(path).clear();
      this.selectedId = null;
      this.#dropChange(path);
      void this.scheduleValidate(path);
    });
  }

  keepMine(path: string): Promise<boolean> {
    return this.#run('Keep edits', async () => {
      await ipc.keepTestEdits(path);
      this.#dropChange(path);
    });
  }

  setMeta(path: string, meta: TestMeta): Promise<boolean> {
    return this.commit(path, { kind: 'setMeta', meta });
  }

  /** Latest wins: a call during an in-flight validation re-runs it once afterwards. */
  async scheduleValidate(path: string): Promise<void> {
    if (this.#validating.has(path)) {
      this.#again.add(path);
      return;
    }
    this.#validating.add(path);
    try {
      do {
        this.#again.delete(path);
        try {
          const found = await ipc.validateTest(path);
          if (this.docs[path]) this.issues = { ...this.issues, [path]: found };
        } catch (e) {
          this.fail(e, 'Validate');
        }
      } while (this.#again.has(path));
    } finally {
      this.#validating.delete(path);
    }
  }

  onWorkspaceChanged(c: WorkspaceChangedDto): void {
    if (!c.path.startsWith('tests/') || !c.path.endsWith('.yml')) return;
    const path = c.path.slice('tests/'.length, -'.yml'.length);
    if (this.docs[path]) this.externalChanges = { ...this.externalChanges, [c.path]: c };
    void this.#backgroundRefresh();
  }

  reset(): void {
    this.list = [];
    this.docs = {};
    this.issues = {};
    this.activePath = null;
    this.selectedId = null;
    this.error = null;
    this.announcement = '';
    this.externalChanges = {};
    this.#stacks.clear();
  }

  #openDoc(doc: TestDocDto): void {
    this.#setDoc(doc);
    this.activePath = doc.path;
    this.selectedId = null;
  }

  #setDoc(doc: TestDocDto): void {
    this.docs = { ...this.docs, [doc.path]: doc };
  }

  #dropChange(path: string): void {
    const rest = { ...this.externalChanges };
    delete rest[this.fileOf(path)];
    this.externalChanges = rest;
  }

  #selectAfter(path: string, c: EditCommand, oldIds: string[], doc: TestDocDto): void {
    if (this.activePath !== path) return;
    if (c.kind === 'addStep' || c.kind === 'duplicateStep') {
      this.selectedId = doc.steps.find((s) => !oldIds.includes(s.id))?.id ?? this.selectedId;
    } else if (c.kind === 'deleteStep') {
      const at = oldIds.indexOf(c.id);
      this.selectedId = doc.steps[Math.min(Math.max(at, 0), doc.steps.length - 1)]?.id ?? null;
    }
  }

  async #replay(
    path: string,
    op: string,
    prefix: string,
    pop: (s: UndoStack) => Entry | undefined,
    cmd: (e: Entry) => EditCommand,
    onOk: (s: UndoStack, e: Entry) => void,
    onFail: (s: UndoStack, e: Entry) => void,
  ): Promise<boolean> {
    const s = this.stack(path);
    const entry = pop(s);
    if (!entry) return false;
    const ok = await this.#run(op, async () => {
      try {
        const c = cmd(entry);
        const r = await ipc.applyEdit(path, c);
        this.#setDoc(r.test);
        const id = affected(c);
        if (id !== null && this.activePath === path) this.selectedId = r.test.steps.some((x) => x.id === id) ? id : null;
      } catch (e) {
        onFail(s, entry);
        throw e;
      }
      onOk(s, entry);
      this.announcement = prefix + entry.label;
      void this.scheduleValidate(path);
    });
    return ok;
  }

  async #run(op: string, fn: () => Promise<void>): Promise<boolean> {
    this.#begin();
    try {
      await fn();
      return true;
    } catch (e) {
      this.fail(e, op);
      return false;
    } finally {
      this.#end();
    }
  }

  #begin(): void {
    this.#pending++;
    this.busy = true;
    this.error = null;
  }

  #end(): void {
    this.busy = --this.#pending > 0;
  }
}

export const tests = new TestsState();
