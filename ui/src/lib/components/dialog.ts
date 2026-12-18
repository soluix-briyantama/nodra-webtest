const FOCUSABLE = 'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled])';

/** Keeps Tab inside `root`; call from the dialog's keydown handler. */
export function trapTab(root: HTMLElement, e: KeyboardEvent): void {
  if (e.key !== 'Tab') return;
  const items = [...root.querySelectorAll<HTMLElement>(FOCUSABLE)];
  const first = items[0];
  const last = items[items.length - 1];
  if (e.shiftKey && document.activeElement === first) {
    e.preventDefault();
    last?.focus();
  } else if (!e.shiftKey && document.activeElement === last) {
    e.preventDefault();
    first?.focus();
  }
}

/** Focuses `initial` inside root; returns a restore function for the trigger (or a fallback if it is gone). */
export function openFocus(root: HTMLElement, initial: string): () => void {
  const trigger = document.activeElement;
  root.querySelector<HTMLElement>(initial)?.focus();
  return () => {
    if (trigger instanceof HTMLElement && trigger !== document.body && trigger.isConnected) trigger.focus();
    else document.querySelector<HTMLElement>('[data-focus-fallback]')?.focus();
  };
}
