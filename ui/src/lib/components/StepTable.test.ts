import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';
import type { StepDto, ValidationIssueDto } from '../ipc';
import { SvelteMap } from 'svelte/reactivity';
import StepTable from './StepTable.svelte';

const mk = (n: number): StepDto[] =>
  Array.from({ length: n }, (_, i) => ({ id: `s${i + 1}`, action: 'click', target: `t${i + 1}`, value: '', options: '', enabled: true }));
const tick = () => new Promise((r) => setTimeout(r));
let app: ReturnType<typeof mount>;
afterEach(() => void unmount(app));

function show(over: Record<string, unknown> = {}) {
  const p = {
    steps: mk(3),
    issues: [] as ValidationIssueDto[],
    selectedId: null as string | null,
    readOnly: false,
    busy: false,
    onselect: vi.fn(),
    oncommit: vi.fn().mockResolvedValue(null),
    oncommand: vi.fn(),
    onundo: vi.fn(),
    onredo: vi.fn(),
    onsave: vi.fn(),
    ...over,
  };
  app = mount(StepTable, { target: document.body, props: p });
  flushSync();
  return p;
}
const cell = (r: number, c: number) => document.querySelector<HTMLElement>(`td[data-row="${r}"][data-col="${c}"]`)!;
const press = async (k: string, init: KeyboardEventInit = {}) => {
  (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init }));
  flushSync();
  await tick();
};
const rows = () => document.querySelectorAll('tbody tr:not(.spacer)');

test('aria grid contract and single tab stop', () => {
  show();
  const g = document.querySelector('table')!;
  expect(g.getAttribute('aria-rowcount')).toBe('4');
  expect([...rows()].map((r) => r.getAttribute('aria-rowindex'))).toEqual(['2', '3', '4']);
  expect(document.querySelectorAll('td[tabindex="0"]').length).toBe(1);
});

test('arrow, Home, End, Ctrl+Home/End move focus', async () => {
  const p = show();
  cell(0, 1).focus();
  await press('ArrowDown');
  expect(document.activeElement).toBe(cell(1, 1));
  expect(p.onselect).toHaveBeenLastCalledWith('s2');
  await press('ArrowRight');
  expect(document.activeElement).toBe(cell(1, 2));
  await press('End');
  expect(document.activeElement).toBe(cell(1, 5));
  await press('Home');
  expect(document.activeElement).toBe(cell(1, 0));
  await press('End', { ctrlKey: true });
  expect(document.activeElement).toBe(cell(2, 5));
  await press('Home', { ctrlKey: true });
  expect(document.activeElement).toBe(cell(0, 0));
});

test('edit value: Enter opens, Enter commits', async () => {
  const p = show({ selectedId: 's1' });
  cell(0, 3).focus();
  await press('Enter');
  const input = document.querySelector<HTMLInputElement>('input.cell-edit')!;
  expect(input.getAttribute('aria-label')).toBe('Value of step 1');
  input.value = 'hi';
  input.dispatchEvent(new Event('input', { bubbles: true }));
  await press('Enter');
  expect(p.oncommit).toHaveBeenCalledWith('s1', 'value', 'hi');
  expect(document.querySelector('input.cell-edit')).toBeNull();
});

test('rejected commit keeps editor open with message', async () => {
  show({ oncommit: vi.fn().mockResolvedValue('bad value') });
  cell(0, 3).focus();
  await press('Enter');
  const input = document.querySelector<HTMLInputElement>('input.cell-edit')!;
  input.value = 'x';
  input.dispatchEvent(new Event('input', { bubbles: true }));
  await press('Enter');
  const again = document.querySelector('input.cell-edit')!;
  expect(again.getAttribute('aria-invalid')).toBe('true');
  expect(document.querySelector('[role="alert"]')?.textContent).toBe('bad value');
});

test('Esc cancels with no call; Ctrl+Z ignored inside editor', async () => {
  const p = show();
  cell(0, 2).focus();
  await press('Enter');
  await press('z', { ctrlKey: true });
  await press('Escape');
  expect(p.oncommit).not.toHaveBeenCalled();
  expect(p.onundo).not.toHaveBeenCalled();
  expect(document.querySelector('input.cell-edit')).toBeNull();
});

test('command keys emit exact commands', async () => {
  const p = show({ selectedId: 's2' });
  cell(1, 1).focus();
  await press('Insert');
  expect(p.oncommand).toHaveBeenLastCalledWith({ kind: 'addStep', after: 's2', action: 'click' });
  await press('d', { ctrlKey: true });
  expect(p.oncommand).toHaveBeenLastCalledWith({ kind: 'duplicateStep', id: 's2' });
  await press('D', { ctrlKey: true, shiftKey: true });
  expect(p.oncommand).toHaveBeenLastCalledWith({ kind: 'setEnabled', id: 's2', enabled: false });
  await press('Delete');
  expect(p.oncommand).toHaveBeenLastCalledWith({ kind: 'deleteStep', id: 's2' });
  await press('ArrowDown', { altKey: true });
  expect(p.oncommand).toHaveBeenLastCalledWith({ kind: 'moveStep', id: 's2', to: 2 });
  await press('ArrowUp', { altKey: true });
  expect(p.oncommand).toHaveBeenLastCalledWith({ kind: 'moveStep', id: 's2', to: 0 });
});

test('no move past the ends', async () => {
  const p = show({ selectedId: 's1' });
  cell(0, 1).focus();
  await press('ArrowUp', { altKey: true });
  expect(p.oncommand).not.toHaveBeenCalled();
});

test('undo, redo, save outside editor', async () => {
  const p = show();
  cell(0, 1).focus();
  await press('z', { ctrlKey: true });
  await press('Z', { ctrlKey: true, shiftKey: true });
  await press('s', { ctrlKey: true });
  expect(p.onundo).toHaveBeenCalledOnce();
  expect(p.onredo).toHaveBeenCalledOnce();
  expect(p.onsave).toHaveBeenCalledOnce();
});

test('readOnly emits nothing and opens no editor', async () => {
  const p = show({ readOnly: true });
  cell(0, 1).focus();
  await press('Insert');
  await press('Delete');
  await press('z', { ctrlKey: true });
  await press('Enter');
  expect(p.oncommand).not.toHaveBeenCalled();
  expect(p.onundo).not.toHaveBeenCalled();
  expect(document.querySelector('.cell-edit')).toBeNull();
});

test('disabled and invalid steps are marked in text', () => {
  const steps = mk(3);
  steps[0] = { ...steps[0]!, enabled: false };
  show({ steps, selectedId: 's2', issues: [{ stepId: 's2', code: 'MISSING_TARGET', message: 'Missing target.' }] });
  expect(rows()[0]!.textContent).toContain('Disabled');
  expect(rows()[1]!.textContent).toContain('Invalid');
  expect(rows()[1]!.getAttribute('aria-invalid')).toBe('true');
  expect(document.querySelector('.step-status')!.textContent).toContain('Step 2: Missing target.');
});

test('1000 steps virtualize', async () => {
  show({ steps: mk(1000) });
  expect(document.querySelector('table')!.getAttribute('aria-rowcount')).toBe('1001');
  expect(rows().length).toBeLessThanOrEqual(60);
  const wrap = document.querySelector<HTMLElement>('.table-wrap')!;
  wrap.scrollTop = 36 * 1000;
  wrap.dispatchEvent(new Event('scroll'));
  flushSync();
  const last = [...rows()].at(-1)!;
  expect(last.getAttribute('aria-rowindex')).toBe('1001');
});

test('drag drop emits moveStep', () => {
  const p = show();
  const ev = (t: string) => Object.assign(new Event(t, { bubbles: true, cancelable: true }), { dataTransfer: { setData() {} } });
  rows()[2]!.querySelector('.drag')!.dispatchEvent(ev('dragstart'));
  rows()[0]!.dispatchEvent(ev('dragover'));
  rows()[0]!.dispatchEvent(ev('drop'));
  expect(p.oncommand).toHaveBeenCalledWith({ kind: 'moveStep', id: 's3', to: 0 });
});

test('context menu: items, disabled Move up, Esc returns focus', async () => {
  show();
  cell(0, 1).focus();
  rows()[0]!.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 5, clientY: 5 }));
  flushSync();
  const items = [...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')];
  expect(items.map((i) => i.textContent)).toEqual(['Add step below', 'Duplicate', 'Move up', 'Move down', 'Disable', 'Delete']);
  expect(items[2]!.disabled).toBe(true);
  await press('Escape');
  expect(document.querySelector('[role="menu"]')).toBeNull();
  expect(document.activeElement).toBe(cell(0, 1));
});

test('selection outside the virtual window scrolls into view before focus', async () => {
  const sel = new SvelteMap<string, string>();
  sel.set('id', 's900');
  const p = show({ steps: mk(1000) });
  unmount(app);
  app = mount(StepTable, {
    target: document.body,
    props: { ...p, get selectedId() { return sel.get('id') ?? null; } },
  });
  flushSync();
  const wrap = document.querySelector<HTMLElement>('.table-wrap')!;
  wrap.scrollTop = 36 * 900;
  wrap.dispatchEvent(new Event('scroll'));
  flushSync();
  cell(899, 1).focus();
  sel.set('id', 's5');
  flushSync();
  await tick();
  const stops = document.querySelectorAll('td[tabindex="0"]');
  expect(stops).toHaveLength(1);
  expect(document.activeElement).toBe(stops[0]);
  expect((document.activeElement as HTMLElement).dataset.row).toBe('4');
});

test('result and running badges show after the action text without new tab stops', () => {
  const r = { seq: 1, parentSeq: null, testPath: 't', stepId: 's1', action: 'click', status: 'passed', soft: false, locator: null, error: null, evidence: null, startedAt: '', durationMs: 7, attempt: 1 };
  show({ results: { s1: r, s2: { ...r, stepId: 's2', status: 'failed', soft: true } }, running: 's3' });
  expect(cell(0, 1).textContent).toContain('Passed 7 ms');
  expect(cell(1, 1).textContent).toContain('Failed (Soft)');
  expect(cell(2, 1).textContent).toContain('Running');
  expect(document.querySelectorAll('td[tabindex="0"]').length).toBe(1);
});

test('busy blocks cell editing', () => {
  show({ busy: true });
  cell(0, 3).dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
  flushSync();
  expect(document.querySelector('.cell-edit')).toBeNull();
});
