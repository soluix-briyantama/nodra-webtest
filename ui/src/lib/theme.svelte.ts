export type Theme = 'dark' | 'light';

const STORAGE_KEY = 'nodra-theme';

let current = $state<Theme>('dark');

function readStored(): Theme {
  try {
    const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(STORAGE_KEY) : null;
    return raw === 'light' ? 'light' : 'dark';
  } catch {
    return 'dark';
  }
}

function applyTheme(next: Theme): void {
  current = next;
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.theme = next;
  }
}

export const theme = {
  get current(): Theme {
    return current;
  },
  init(): void {
    applyTheme(readStored());
  },
  set(next: Theme): void {
    applyTheme(next);
    try {
      if (typeof localStorage !== 'undefined') localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // Ignore storage quota or private-mode errors.
    }
  },
  toggle(): void {
    this.set(current === 'dark' ? 'light' : 'dark');
  },
};
