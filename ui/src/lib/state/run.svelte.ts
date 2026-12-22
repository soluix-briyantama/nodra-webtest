import * as ipc from '../ipc';
import type { IpcError, PauseReason, RunControl, RunError, RunEvent, RunSelection, RunStartOpts, RunStatus, StepResult } from '../ipc';

export type RunPhase = 'idle' | 'running' | 'paused' | 'finished';

class RunState {
  phase = $state.raw<RunPhase>('idle');
  runId = $state.raw<string | null>(null);
  path = $state.raw<string | null>(null);
  /** Root-test results keyed by stepId. */
  results = $state.raw<Record<string, StepResult>>({});
  /** Results of called tests (parentSeq != null), arrival order. */
  nested = $state.raw<StepResult[]>([]);
  current = $state.raw<{ stepId: string } | null>(null);
  attempt = $state.raw<{ n: number; of: number } | null>(null);
  pauseReason = $state.raw<PauseReason | null>(null);
  pausePrompt = $state.raw<string | null>(null);
  summary = $state.raw<{ status: RunStatus; error: RunError | null } | null>(null);
  announcement = $state.raw('');
  error = $state.raw<IpcError | null>(null);
  #stepIds: string[] = [];
  /** Stop pressed before `runStart` returned a run id. */
  #stopRequested = false;

  /** `stepIds`: ordered root step ids, used to number the failing step. */
  async start(
    path: string,
    selection: RunSelection,
    stepIds: string[],
    opts?: RunStartOpts,
  ): Promise<void> {
    if (this.phase === 'running' || this.phase === 'paused') return;
    this.reset();
    this.phase = 'running';
    this.path = path;
    this.#stepIds = stepIds;
    try {
      const { runId } = await ipc.runStart(path, selection, (e) => this.apply(e), opts);
      this.runId ??= runId;
      if (this.#stopRequested && (this.phase === 'running' || this.phase === 'paused')) await this.stop();
    } catch (e) {
      this.error = ipc.normalize(e);
      this.phase = 'idle';
    }
  }

  async control(c: RunControl): Promise<void> {
    if (!this.runId) {
      if (c === 'stop' && this.phase === 'running') this.#stopRequested = true;
      return;
    }
    try {
      await ipc.runControl(this.runId, c);
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }

  stop(): Promise<void> {
    return this.control('stop');
  }

  reset(): void {
    this.phase = 'idle';
    this.runId = null;
    this.path = null;
    this.#clearResults();
    this.current = null;
    this.attempt = null;
    this.pauseReason = null;
    this.pausePrompt = null;
    this.summary = null;
    this.announcement = '';
    this.error = null;
    this.#stepIds = [];
    this.#stopRequested = false;
  }

  #clearResults(): void {
    this.results = {};
    this.nested = [];
  }

  apply(e: RunEvent): void {
    switch (e.kind) {
      case 'started':
        this.runId = e.runId;
        this.#clearResults();
        this.current = null;
        this.summary = null;
        this.phase = 'running';
        break;
      case 'attemptStarted':
        this.attempt = { n: e.attempt, of: e.of };
        this.#clearResults();
        break;
      case 'stepStarted':
        this.current = { stepId: e.stepId };
        break;
      case 'stepFinished':
        if (e.result.parentSeq === null) this.results = { ...this.results, [e.result.stepId]: e.result };
        else this.nested = [...this.nested, e.result];
        break;
      case 'paused':
        this.phase = 'paused';
        this.pauseReason = e.reason;
        this.pausePrompt = e.prompt ?? null;
        this.announcement =
          e.reason === 'manualStep'
            ? (e.prompt ?? 'Complete manual step in browser, then click Resume')
            : `Paused before step ${e.nextSeq}`;
        break;
      case 'resumed':
        this.phase = 'running';
        this.pauseReason = null;
        this.pausePrompt = null;
        break;
      case 'tryStepFinished':
        this.results = { ...this.results, [e.result.stepId]: e.result };
        break;
      case 'diagnosticsUpdated':
      case 'artifactRecorded':
        break;
      case 'finished':
        this.phase = 'finished';
        this.current = null;
        this.pauseReason = null;
        this.pausePrompt = null;
        this.summary = { status: e.status, error: e.error };
        this.announcement = this.summaryText();
        break;
      default: {
        const _never: never = e;
        return _never;
      }
    }
  }

  summaryText(): string {
    const s = this.summary;
    if (!s) return '';
    switch (s.status) {
      case 'passed':
        return 'All steps passed';
      case 'failed':
        return `Test failed at step ${this.#failedStep()}`;
      case 'errored':
        return s.error ? `Run errored: ${s.error.message} (${s.error.code})` : 'Run errored';
      case 'cancelled':
        return 'Run stopped';
      default: {
        const _never: never = s.status;
        return _never;
      }
    }
  }

  #failedStep(): number {
    const root = Object.values(this.results).filter((r) => r.status === 'failed');
    const idx = this.#stepIds.map((id, i) => (this.results[id]?.status === 'failed' ? i + 1 : 0)).find((n) => n > 0);
    if (idx) return idx;
    const all = [...root, ...this.nested.filter((r) => r.status === 'failed')];
    return all.length ? Math.min(...all.map((r) => r.seq)) : 0;
  }
}

export const run = new RunState();
