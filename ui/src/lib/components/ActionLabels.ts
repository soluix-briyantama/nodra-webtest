import type { ActionKind } from '../ipc/generated/ActionKind';

export const ACTION_LABELS = {
  navigate: 'navigate',
  click: 'click',
  doubleClick: 'double click',
  rightClick: 'right click',
  hover: 'hover',
  type: 'type',
  clear: 'clear',
  selectOption: 'select option',
  check: 'check',
  uncheck: 'uncheck',
  pressKey: 'press key',
  scrollTo: 'scroll to',
  uploadFile: 'upload file',
  switchFrame: 'switch frame',
  switchTab: 'switch tab',
  handleDialog: 'handle dialog',
  waitFor: 'wait for',
  assert: 'assert',
  storeValue: 'store value',
  screenshot: 'screenshot',
  runTest: 'run test',
  pause: 'pause',
  widget: 'widget',
  script: 'script',
} satisfies Record<ActionKind, string>;

/** Actions offered when adding or editing; `widget` (E16) and `script` (Fase 4) stay readable only. */
export const EDITOR_ACTIONS: ActionKind[] = (Object.keys(ACTION_LABELS) as ActionKind[]).filter((a) => a !== 'widget' && a !== 'script');
