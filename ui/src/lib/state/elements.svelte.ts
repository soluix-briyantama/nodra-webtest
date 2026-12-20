import * as ipc from '../ipc';
import type { ElementEntryDto, ElementUsageDto, IpcError } from '../ipc';

class ElementsState {
  items = $state.raw<ElementEntryDto[]>([]);
  busy = $state.raw(false);
  error = $state.raw<IpcError | null>(null);

  async load(): Promise<void> {
    try {
      this.items = await ipc.listElements();
      this.error = null;
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }

  async save(key: string, description: string | null, locatorsJson: string): Promise<boolean> {
    this.busy = true;
    try {
      await ipc.saveElement(key, description, locatorsJson);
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

  async remove(key: string): Promise<boolean> {
    this.busy = true;
    try {
      await ipc.deleteElement(key);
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

  async usage(key: string): Promise<ElementUsageDto[]> {
    try {
      return await ipc.elementUsage(key);
    } catch {
      return [];
    }
  }
}

export const elements = new ElementsState();
