import * as ipc from '../ipc';
import { describeError } from '../ipc/errors';
import type { AppSettingsDto, IpcError, UpdateInfoDto } from '../ipc';

class UpdateState {
  settings = $state.raw<AppSettingsDto>({ updateCheck: false });
  available = $state.raw<UpdateInfoDto | null>(null);
  busy = $state.raw(false);
  message = $state.raw<string | null>(null);
  error = $state.raw<string | null>(null);

  async init(): Promise<void> {
    try {
      this.settings = await ipc.appSettingsGet();
    } catch {
      // The welcome screen must not show an error for a settings read failure.
      return;
    }
    if (this.settings.updateCheck) await this.run(false);
  }

  async setAuto(enabled: boolean): Promise<void> {
    try {
      await ipc.appSettingsSetUpdateCheck(enabled);
      this.settings = { updateCheck: enabled };
      this.error = null;
    } catch (e) {
      this.error = describe(ipc.normalize(e));
    }
  }

  checkNow(): Promise<void> {
    return this.run(true);
  }

  dismiss(): void {
    this.available = null;
  }

  async install(): Promise<void> {
    this.available = null;
    this.busy = true;
    try {
      await ipc.updateInstall();
    } catch (e) {
      this.error = describe(ipc.normalize(e));
    } finally {
      this.busy = false;
    }
  }

  async run(manual: boolean): Promise<void> {
    this.busy = true;
    this.message = null;
    this.error = null;
    try {
      const info = await ipc.updateCheck(manual);
      this.available = info;
      if (manual && info === null) this.message = 'You are up to date';
    } catch (e) {
      this.error = describe(ipc.normalize(e));
    } finally {
      this.busy = false;
    }
  }
}

function describe(e: IpcError): string {
  return describeError(e, 'Update');
}

export const update = new UpdateState();
