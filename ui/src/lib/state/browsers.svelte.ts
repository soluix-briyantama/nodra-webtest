import * as ipc from '../ipc';
import type { BrowserDetectionDto, IpcError } from '../ipc';

class BrowsersState {
  detection = $state.raw<BrowserDetectionDto | null>(null);
  error = $state.raw<IpcError | null>(null);

  async detect(): Promise<void> {
    try {
      this.detection = await ipc.detectBrowsers();
      this.error = null;
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }
}

export const browsers = new BrowsersState();
