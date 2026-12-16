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
      this.error = e as IpcError;
    }
  }

  create(path: string, name: string): Promise<boolean> {
    return this.#run(async () => {
      this.info = await ipc.createWorkspace(path, name);
    });
  }

  open(path: string): Promise<boolean> {
    return this.#run(async () => {
      this.info = await ipc.openWorkspace(path);
    });
  }

  async close(): Promise<void> {
    await this.#run(async () => {
      await ipc.closeWorkspace();
      this.info = null;
      this.externalChange = null;
    });
    await this.refreshRecent();
  }

  reload(discardEdits: boolean): Promise<boolean> {
    return this.#run(async () => {
      this.info = await ipc.reloadFile(MANIFEST, discardEdits);
      this.externalChange = null;
    });
  }

  keepMine(): Promise<boolean> {
    return this.#run(async () => {
      await ipc.keepEdits(MANIFEST);
      this.externalChange = null;
    });
  }

  async #run(fn: () => Promise<void>): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      await fn();
      return true;
    } catch (e) {
      this.error = e as IpcError;
      return false;
    } finally {
      this.busy = false;
    }
  }
}

export const workspace = new WorkspaceState();
