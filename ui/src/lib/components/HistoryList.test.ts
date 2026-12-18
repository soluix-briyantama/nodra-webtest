import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { RunSummaryDto } from '../ipc';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  listHistory: vi.fn(),
  getRun: vi.fn(),
  deleteRun: vi.fn(),
  listTests: vi.fn().mockResolvedValue([]),
}));
import * as ipc from '../ipc';
import { history } from '../state/history.svelte';
import { tests } from '../state/tests.svelte';
import { view } from '../state/view.svelte';
import HistoryList from './HistoryList.svelte';

const run = (id: string, o: Partial<RunSummaryDto> = {}): RunSummaryDto => ({
  id, kind: 'test', target: `tests/${id}.yml`, title: `Test ${id}`, status: 'passed', error: null, environment: null, profile: null,
  browserName: 'Chrome', browserVersion: '120', appVersion: '0.1.0', startedAt: '2026-01-02T03:04:05.000Z', finishedAt: '2026-01-02T03:04:06.500Z', durationMs: 1500, ...o,
});
const tick = () => new Promise((r) => setTimeout(r));
const btn = (t: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === t) as HTMLButtonElement | undefined;
let app: ReturnType<typeof mount>;
async function show() {
  app = mount(HistoryList, { target: document.body });
  await tick();
  flushSync();
}
beforeEach(() => {
  vi.mocked(ipc.listHistory).mockResolvedValue({ runs: [], nextCursor: null } as never);
  history.runs = [];
  history.next = null;
  history.detail = null;
  history.error = null;
  history.stale = true;
  history.lastOpened = null;
  history.filter = { test: null, suite: null, status: null, environment: null, from: null, to: null };
  tests.list = [{ path: 'tests/a.yml', name: 'A', tags: [] }];
  view.showHistory();
});
afterEach(() => {
  void unmount(app);
  document.body.innerHTML = '';
  vi.clearAllMocks();
});

test('empty state and Run a test', async () => {
  await show();
  expect(document.body.textContent).toContain('No runs yet. Run a test to see its result here.');
  btn('Run a test')?.click();
  expect(view.current.kind).toBe('editor');
});

test('lists runs with table semantics, Load more and Open run', async () => {
  vi.mocked(ipc.listHistory).mockResolvedValue({ runs: [run('r1'), run('r2', { status: 'cancelled' })], nextCursor: { startedAt: 'x', id: 'r2' } } as never);
  await show();
  const table = document.querySelector('table[aria-label="Runs"]');
  expect(table?.getAttribute('aria-rowcount')).toBe('-1');
  expect(table?.querySelectorAll('tbody tr')[1]?.getAttribute('aria-rowindex')).toBe('3');
  expect(document.body.textContent).toContain('Stopped');
  expect(document.body.textContent).toContain('1.5 s');
  expect(btn('Load more')).toBeDefined();
  vi.mocked(ipc.getRun).mockResolvedValue({ run: run('r1'), tests: [] } as never);
  (document.querySelector('button[aria-label^="Open run Test r1"]') as HTMLButtonElement).click();
  expect(view.current).toEqual({ kind: 'run', runId: 'r1' });
  expect(ipc.getRun).toHaveBeenCalledWith('r1');
});

test('filters send args with UTC day bounds; filtered empty text', async () => {
  await show();
  const sel = document.querySelector('select[value], select') as HTMLSelectElement;
  expect(sel.options[0]?.textContent).toBe('Any test');
  const status = [...document.querySelectorAll('select')][1] as HTMLSelectElement;
  expect([...status.options].map((o) => o.textContent)).toEqual(['Any status', 'Running', 'Passed', 'Failed', 'Errored', 'Stopped']);
  status.value = 'cancelled';
  status.dispatchEvent(new Event('change', { bubbles: true }));
  const dates = document.querySelectorAll<HTMLInputElement>('input[type=date]');
  dates[0]!.value = '2026-03-01';
  dates[0]!.dispatchEvent(new Event('change', { bubbles: true }));
  dates[1]!.value = '2026-03-02';
  dates[1]!.dispatchEvent(new Event('change', { bubbles: true }));
  await tick();
  flushSync();
  expect(ipc.listHistory).toHaveBeenLastCalledWith(
    expect.objectContaining({ status: 'cancelled', from: '2026-03-01T00:00:00.000Z', to: '2026-03-02T23:59:59.999Z' }),
    null,
  );
  expect(document.body.textContent).toContain('No runs match these filters.');
  btn('Clear filters')?.click();
  await tick();
  expect(history.filter.status).toBeNull();
});

test('delete asks first; cancel keeps, confirm removes', async () => {
  vi.mocked(ipc.listHistory).mockResolvedValue({ runs: [run('r1')], nextCursor: null } as never);
  vi.mocked(ipc.deleteRun).mockResolvedValue(undefined as never);
  await show();
  btn('Delete run')?.click();
  flushSync();
  expect(document.querySelector('[role=dialog]')?.textContent).toContain('Delete this run and its screenshots?');
  btn('Cancel')?.click();
  flushSync();
  expect(ipc.deleteRun).not.toHaveBeenCalled();
  btn('Delete run')?.click();
  flushSync();
  [...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent === 'Delete run')?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  await tick();
  flushSync();
  expect(ipc.deleteRun).toHaveBeenCalledWith('r1');
  expect(history.runs).toHaveLength(0);
});

test('error shows in alert', async () => {
  vi.mocked(ipc.listHistory).mockRejectedValue({ code: 'HISTORY_UNAVAILABLE', message: 'x', details: null });
  await show();
  expect(document.querySelector('[role=alert]')).not.toBeNull();
});

test('remount keeps loaded pages unless stale; date inputs follow the applied filter', async () => {
  history.runs = [run('keep')];
  history.stale = false;
  history.filter = { test: null, suite: null, status: null, environment: null, from: '2026-01-02T00:00:00.000Z', to: null };
  await show();
  expect(ipc.listHistory).not.toHaveBeenCalled();
  expect(document.body.textContent).toContain('Test keep');
  expect((document.querySelector('input[type=date]') as HTMLInputElement).value).toBe('2026-01-02');
});

test('Back focuses the opened run row', async () => {
  history.runs = [run('r1')];
  history.stale = false;
  history.lastOpened = 'r1';
  await show();
  expect(document.activeElement?.getAttribute('data-run')).toBe('r1');
});
