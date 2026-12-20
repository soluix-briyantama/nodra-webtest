import * as ipc from '../ipc';
import type { IpcError, RunEvent, SuiteDto, SuiteRunStartedDto } from '../ipc';

class SuitesState {
  items = $state<SuiteDto[]>([]);
  loading = $state(false);
  running = $state(false);
  lastRun = $state<SuiteRunStartedDto | null>(null);
  lastStatus = $state<string | null>(null);
  error = $state<IpcError | null>(null);

  async refresh(): Promise<void> {
    this.loading = true;
    this.error = null;
    try {
      this.items = await ipc.listSuites();
    } catch (e) {
      this.error = ipc.normalize(e);
    } finally {
      this.loading = false;
    }
  }

  async save(suite: SuiteDto): Promise<boolean> {
    this.error = null;
    try {
      await ipc.saveSuite(suite);
      await this.refresh();
      return true;
    } catch (e) {
      this.error = ipc.normalize(e);
      return false;
    }
  }

  async remove(name: string): Promise<void> {
    this.error = null;
    try {
      await ipc.deleteSuite(name);
      await this.refresh();
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }

  async run(
    name: string,
    opts?: { environment?: string | null; profile?: string | null; workers?: number | null; recordVideo?: boolean },
  ): Promise<void> {
    this.error = null;
    this.running = true;
    this.lastStatus = 'running';
    try {
      this.lastRun = await ipc.suiteRunStart(name, (e: RunEvent) => {
        if (e.kind === 'finished') {
          this.running = false;
          this.lastStatus = e.status;
        }
      }, opts);
    } catch (e) {
      this.error = ipc.normalize(e);
      this.running = false;
      this.lastStatus = null;
    }
  }

  reset(): void {
    this.items = [];
    this.loading = false;
    this.running = false;
    this.lastRun = null;
    this.lastStatus = null;
    this.error = null;
  }
}

export const suites = new SuitesState();
