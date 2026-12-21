import * as ipc from '../ipc';
import type { IpcError, RecorderDraftDto, RecorderEventDto, TestDocDto } from '../ipc';

export interface RecordedStepRow {
  stepId: string;
  action: string;
  summary: string;
}

class RecorderState {
  active = $state.raw(false);
  paused = $state.raw(false);
  steps = $state.raw<RecordedStepRow[]>([]);
  suggestedSecrets = $state.raw<string[]>([]);
  drafts = $state.raw<RecorderDraftDto[]>([]);
  pendingDraftId = $state.raw<string | null>(null);
  error = $state.raw<IpcError | null>(null);

  async loadDrafts(): Promise<void> {
    try {
      this.drafts = await ipc.listDrafts();
    } catch {
      this.drafts = [];
    }
  }

  async start(url: string): Promise<void> {
    this.error = null;
    this.steps = [];
    this.suggestedSecrets = [];
    this.pendingDraftId = null;
    try {
      await ipc.recordStart(url, (ev) => this.onEvent(ev));
      this.active = true;
      this.paused = false;
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }

  async control(ctrl: 'pause' | 'resume' | 'undoLast' | 'stop'): Promise<void> {
    try {
      await ipc.recordControl(ctrl);
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }

  async commitDraft(draftId: string, testName: string): Promise<TestDocDto | null> {
    try {
      const doc = await ipc.commitDraft(draftId, testName);
      if (this.pendingDraftId === draftId) {
        this.pendingDraftId = null;
        this.steps = [];
        this.suggestedSecrets = [];
      }
      await this.loadDrafts();
      return doc;
    } catch (e) {
      this.error = ipc.normalize(e);
      return null;
    }
  }

  async discardDraft(draftId: string): Promise<void> {
    try {
      await ipc.discardDraft(draftId);
      if (this.pendingDraftId === draftId) {
        this.pendingDraftId = null;
        this.steps = [];
        this.suggestedSecrets = [];
      }
      await this.loadDrafts();
    } catch (e) {
      this.error = ipc.normalize(e);
    }
  }

  private onEvent(ev: RecorderEventDto): void {
    switch (ev.kind) {
      case 'started':
        this.active = true;
        this.paused = false;
        break;
      case 'stepAdded':
        this.steps = [...this.steps, { stepId: ev.stepId, action: ev.action, summary: ev.summary }];
        break;
      case 'stepUpdated':
        this.steps = this.steps.map((s) =>
          s.stepId === ev.stepId ? { stepId: ev.stepId, action: ev.action, summary: ev.summary } : s,
        );
        break;
      case 'stepRemoved':
        this.steps = this.steps.filter((s) => s.stepId !== ev.stepId);
        break;
      case 'secretPlaceholderSuggested':
        if (!this.suggestedSecrets.includes(ev.name)) {
          this.suggestedSecrets = [...this.suggestedSecrets, ev.name];
        }
        break;
      case 'paused':
        this.paused = true;
        break;
      case 'resumed':
        this.paused = false;
        break;
      case 'stopped':
        this.active = false;
        this.paused = false;
        this.pendingDraftId = ev.draftId;
        void this.loadDrafts();
        break;
    }
  }
}

export const recorder = new RecorderState();
