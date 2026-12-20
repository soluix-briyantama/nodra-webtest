import * as ipc from '../ipc';
import type { EnvironmentDto, IpcError } from '../ipc';

class EnvironmentsState {
  items = $state<EnvironmentDto[]>([]);
  active = $state<string>('');
  loading = $state(false);
  error = $state<IpcError | null>(null);

  async refresh(): Promise<void> {
    this.loading = true;
    this.error = null;
    try {
      this.items = await ipc.listEnvironments();
      if (this.active && !this.items.some((e) => e.name === this.active)) {
        this.active = '';
      }
    } catch (e) {
      this.error = ipc.normalize(e);
    } finally {
      this.loading = false;
    }
  }

  async save(env: EnvironmentDto): Promise<boolean> {
    this.error = null;
    try {
      await ipc.saveEnvironment(env);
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
      await ipc.deleteEnvironment(name);
      if (this.active === name) this.active = '';
      await this.refresh();
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }

  reset(): void {
    this.items = [];
    this.active = '';
    this.loading = false;
    this.error = null;
  }
}

export const environments = new EnvironmentsState();
