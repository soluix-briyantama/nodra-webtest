import * as ipc from '../ipc';
import type { HistoryCursorDto, HistoryFilterDto, IpcError, RunDetailDto, RunSummaryDto } from '../ipc';

const EMPTY: HistoryFilterDto = { test: null, suite: null, status: null, environment: null, from: null, to: null };

class HistoryState {
  runs = $state.raw<RunSummaryDto[]>([]);
  next = $state.raw<HistoryCursorDto | null>(null);
  filter = $state.raw<HistoryFilterDto>(EMPTY);
  loading = $state.raw(false);
  error = $state.raw<IpcError | null>(null);
  errorOp = $state.raw('Load history');
  detail = $state.raw<RunDetailDto | null>(null);
  detailLoading = $state.raw(false);
  /** True until a list load was attempted; the list reloads on mount only while stale. */
  stale = true;
  /** Run last opened, so Back can restore focus to its row. */
  lastOpened: string | null = null;

  #loadSeq = 0;
  #openSeq = 0;

  async load(): Promise<void> {
    this.stale = false;
    const seq = ++this.#loadSeq;
    this.loading = true;
    try {
      const page = await ipc.listHistory(this.filter, null);
      if (seq !== this.#loadSeq) return;
      this.runs = page.runs;
      this.next = page.nextCursor;
      this.error = null;
    } catch (e) {
      if (seq !== this.#loadSeq) return;
      this.errorOp = 'Load history';
      this.error = ipc.normalize(e);
    } finally {
      if (seq === this.#loadSeq) this.loading = false;
    }
  }

  async more(): Promise<void> {
    const cursor = this.next;
    if (!cursor) return;
    const seq = ++this.#loadSeq;
    this.loading = true;
    try {
      const page = await ipc.listHistory(this.filter, cursor);
      if (seq !== this.#loadSeq) return;
      this.runs = [...this.runs, ...page.runs];
      this.next = page.nextCursor;
      this.error = null;
    } catch (e) {
      if (seq !== this.#loadSeq) return;
      this.errorOp = 'Load history';
      this.error = ipc.normalize(e);
    } finally {
      if (seq === this.#loadSeq) this.loading = false;
    }
  }

  setFilter(patch: Partial<HistoryFilterDto>): Promise<void> {
    this.filter = { ...this.filter, ...patch };
    return this.load();
  }

  clearFilter(): Promise<void> {
    this.filter = EMPTY;
    return this.load();
  }

  async open(runId: string): Promise<void> {
    const seq = ++this.#openSeq;
    this.lastOpened = runId;
    this.detail = null;
    this.detailLoading = true;
    try {
      const d = await ipc.getRun(runId);
      if (seq !== this.#openSeq) return;
      this.detail = d;
      this.error = null;
    } catch (e) {
      if (seq !== this.#openSeq) return;
      this.errorOp = 'Load run';
      this.error = ipc.normalize(e);
    } finally {
      if (seq === this.#openSeq) this.detailLoading = false;
    }
  }

  async remove(runId: string): Promise<boolean> {
    try {
      await ipc.deleteRun(runId);
    } catch (e) {
      this.errorOp = 'Delete run';
      this.error = ipc.normalize(e);
      return false;
    }
    this.error = null;
    // Discard any in-flight load/more: it could bring the deleted run back.
    this.#loadSeq++;
    this.loading = false;
    this.runs = this.runs.filter((r) => r.id !== runId);
    if (this.detail?.run.id === runId) this.detail = null;
    return true;
  }
}

export const history = new HistoryState();
