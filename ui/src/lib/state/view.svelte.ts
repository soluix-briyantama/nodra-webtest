export type MainView = { kind: 'editor' } | { kind: 'history' } | { kind: 'run'; runId: string };

class ViewState {
  current = $state.raw<MainView>({ kind: 'editor' });

  showEditor(): void {
    this.current = { kind: 'editor' };
  }
  showHistory(): void {
    this.current = { kind: 'history' };
  }
  showRun(runId: string): void {
    this.current = { kind: 'run', runId };
  }
}

export const view = new ViewState();
