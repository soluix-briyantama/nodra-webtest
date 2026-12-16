import * as ipc from '../ipc';
import type { IpcError, RecentEntryDto, WorkspaceChangedDto, WorkspaceInfoDto } from '../ipc';

/** The single open file in E01; E02 generalizes. */
export const MANIFEST = 'testlite.workspace.yml';

class WorkspaceState {
  info = $state.raw<WorkspaceInfoDto | null>(null);
  recent = $state.raw<RecentEntryDto[]>([]);
  externalChange = $state.raw<WorkspaceChangedDto | null>(null);
  error = $state.raw<IpcError | null>(null);
  busy = $state.raw(false);
  /** Operation name for `describeError` of the current `error`. */
  errorOp = $state.raw('Request');

  fail(e: unknown, op: string): void {
    this.error = ipc.normalize(e);
    this.errorOp = op;
  }

  /** Loads recents and subscribes to change events; returns an unsubscribe. */
  async init(): Promise<() => void> {
    await this.refreshRecent();
    return ipc.onWorkspaceChanged((c) => {
      if (c.path === MANIFEST) this.externalChange = c;
    });
  }

  async refreshRecent(): Promise<void> {
    try {
      this.recent = await ipc.listRecent();
    } catch (e) {
      this.fail(e, 'Load recent workspaces');
    }
  }

  create(path: string, name: string): Promise<boolean> {
    return this.#run('Create', async () => {
      this.info = await ipc.createWorkspace(path, name);
    });
  }

  open(path: string): Promise<boolean> {
    return this.#run('Open', async () => {
      this.info = await ipc.openWorkspace(path);
    });
  }

  async close(): Promise<void> {
    await this.#run('Close', async () => {
      await ipc.closeWorkspace();
      this.info = null;
      this.externalChange = null;
    });
    await this.refreshRecent();
  }

  reload(discardEdits: boolean): Promise<boolean> {
    return this.#run('Reload', async () => {
      this.info = await ipc.reloadFile(MANIFEST, discardEdits);
      this.externalChange = null;
    });
  }

  keepMine(): Promise<boolean> {
    return this.#run('Keep edits', async () => {
      await ipc.keepEdits(MANIFEST);
      this.externalChange = null;
    });
  }

  async #run(op: string, fn: () => Promise<void>): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      await fn();
      return true;
    } catch (e) {
      this.fail(e, op);
      return false;
    } finally {
      this.busy = false;
    }
  }
}

export const workspace = new WorkspaceState();
