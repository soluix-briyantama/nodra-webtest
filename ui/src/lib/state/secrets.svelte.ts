import * as ipc from '../ipc';
import type { IpcError, SecretListDto } from '../ipc';

class SecretsState {
  list = $state.raw<SecretListDto | null>(null);
  busy = $state.raw(false);
  error = $state.raw<IpcError | null>(null);

  reset(): void {
    this.error = null;
  }

  async load(): Promise<void> {
    try {
      this.list = await ipc.listSecrets();
      this.error = null;
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }

  async set(name: string, value: string): Promise<boolean> {
    this.busy = true;
    try {
      await ipc.setSecret(name, value);
      this.error = null;
      await this.load();
      return true;
    } catch (e) {
      this.error = ipc.normalize(e);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async bind(name: string): Promise<boolean> {
    this.busy = true;
    try {
      await ipc.bindSecret(name);
      this.error = null;
      await this.load();
      return true;
    } catch (e) {
      this.error = ipc.normalize(e);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async remove(name: string, unbind: boolean): Promise<boolean> {
    this.busy = true;
    try {
      await ipc.deleteSecret(name, unbind);
      this.error = null;
      await this.load();
      return true;
    } catch (e) {
      this.error = ipc.normalize(e);
      return false;
    } finally {
      this.busy = false;
    }
  }
}

export const secrets = new SecretsState();
