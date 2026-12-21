const FOCUSABLE = [
  'button:not(:disabled)',
  'input:not(:disabled)',
  'select:not(:disabled)',
  'textarea:not(:disabled)',
  'a[href]',
  'summary',
  '[tabindex]:not([tabindex="-1"])',
].join(', ');

/** Keeps Tab inside `root`; call from the dialog's keydown handler. */
export function trapTab(root: HTMLElement, e: KeyboardEvent): void {
  if (e.key !== 'Tab') return;
  const items = [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => !el.hasAttribute('disabled'));
  const first = items[0];
  const last = items[items.length - 1];
  if (!first || !last) {
    e.preventDefault();
    root.focus();
    return;
  }
  const active = document.activeElement;
  if (active === root || !root.contains(active)) {
    e.preventDefault();
    (e.shiftKey ? last : first).focus();
  } else if (e.shiftKey && active === first) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && active === last) {
    e.preventDefault();
    first.focus();
  }
}

/** Focuses `initial` inside root; returns a restore function for the trigger (or a fallback if it is gone). */
export function openFocus(root: HTMLElement, initial: string): () => void {
  const trigger = document.activeElement;
  const target = root.querySelector<HTMLElement>(initial) ?? root.querySelector<HTMLElement>(FOCUSABLE);
  if (target) {
    target.focus();
  } else {
    if (!root.hasAttribute('tabindex')) root.setAttribute('tabindex', '-1');
    root.focus();
  }
  return () => {
    if (trigger instanceof HTMLElement && trigger !== document.body && trigger.isConnected) trigger.focus();
    else document.querySelector<HTMLElement>('[data-focus-fallback]')?.focus();
  };
}
