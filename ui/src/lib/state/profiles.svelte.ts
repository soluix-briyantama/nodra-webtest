import * as ipc from '../ipc';
import type { IpcError, ProfileDto, ProfileIssue, ProfileListDto } from '../ipc';

class ProfilesState {
  list = $state.raw<ProfileListDto | null>(null);
  issues = $state.raw<ProfileIssue[]>([]);
  busy = $state.raw(false);
  error = $state.raw<IpcError | null>(null);

  /** Drops save results that belong to a previous form. */
  reset(): void {
    this.issues = [];
    this.error = null;
  }

  async load(): Promise<void> {
    try {
      this.list = await ipc.listProfiles();
      this.error = null;
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }

  /** True when saved. */
  async save(name: string, profile: ProfileDto, makeDefault: boolean): Promise<boolean> {
    this.busy = true;
    try {
      const r = await ipc.saveProfile(name, profile, makeDefault);
      this.issues = r.issues;
      this.error = null;
      if (r.saved) await this.load();
      return r.saved;
    } catch (e) {
      this.error = ipc.normalize(e);
      return false;
    } finally {
      this.busy = false;
    }
  }
}

export const profiles = new ProfilesState();
