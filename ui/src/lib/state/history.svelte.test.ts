import { beforeEach, expect, test, vi } from 'vitest';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  listHistory: vi.fn(),
  getRun: vi.fn(),
  deleteRun: vi.fn(),
}));
import * as ipc from '../ipc';
import type { HistoryPageDto, RunDetailDto, RunSummaryDto } from '../ipc';
import { history } from './history.svelte';

const run = (id: string) => ({ id }) as RunSummaryDto;
const page = (ids: string[], next: string | null): HistoryPageDto => ({
  runs: ids.map(run),
  nextCursor: next ? { startedAt: 't', id: next } : null,
});
const ids = () => history.runs.map((r) => r.id);

beforeEach(async () => {
  vi.resetAllMocks();
  vi.mocked(ipc.listHistory).mockResolvedValue(page([], null));
  await history.clearFilter();
  history.detail = null;
  vi.mocked(ipc.listHistory).mockReset();
});

test('load replaces, more appends, more no-ops without next', async () => {
  vi.mocked(ipc.listHistory).mockResolvedValueOnce(page(['a', 'b'], 'b')).mockResolvedValueOnce(page(['c'], null));
  await history.load();
  expect(ids()).toEqual(['a', 'b']);
  await history.more();
  expect(ids()).toEqual(['a', 'b', 'c']);
  expect(vi.mocked(ipc.listHistory).mock.calls[1]?.[1]).toEqual({ startedAt: 't', id: 'b' });
  await history.more();
  expect(ipc.listHistory).toHaveBeenCalledTimes(2);
});

test('setFilter reloads from first page, clearFilter resets', async () => {
  vi.mocked(ipc.listHistory).mockResolvedValue(page(['x'], null));
  await history.setFilter({ status: 'failed' });
  expect(vi.mocked(ipc.listHistory).mock.calls[0]).toEqual([expect.objectContaining({ status: 'failed', test: null }), null]);
  await history.clearFilter();
  expect(history.filter.status).toBeNull();
  expect(vi.mocked(ipc.listHistory).mock.calls[1]?.[0].status).toBeNull();
});

test('slow earlier load never overwrites a later one', async () => {
  let slow!: (p: HistoryPageDto) => void;
  vi.mocked(ipc.listHistory)
    .mockReturnValueOnce(new Promise((r) => (slow = r)))
    .mockResolvedValueOnce(page(['new'], null));
  const first = history.load();
  await history.load();
  slow(page(['old'], null));
  await first;
  expect(ids()).toEqual(['new']);
  expect(history.loading).toBe(false);
});

test('open stores detail; failure sets error', async () => {
  const d: RunDetailDto = { run: run('r1'), tests: [], videoRelPath: null };
  vi.mocked(ipc.getRun).mockResolvedValueOnce(d);
  await history.open('r1');
  expect(history.detail).toEqual(d);
  vi.mocked(ipc.getRun).mockRejectedValueOnce({ code: 'INVALID_ARGUMENT', message: 'nope', details: null });
  await history.open('r2');
  expect(history.error?.message).toBe('nope');
  expect(history.errorOp).toBe('Load run');
});

test('remove drops row and matching detail', async () => {
  vi.mocked(ipc.listHistory).mockResolvedValue(page(['a', 'b'], null));
  await history.load();
  history.detail = { run: run('a'), tests: [], videoRelPath: null };
  vi.mocked(ipc.deleteRun).mockResolvedValueOnce();
  expect(await history.remove('a')).toBe(true);
  expect(ids()).toEqual(['b']);
  expect(history.detail).toBeNull();
});

test('failed remove keeps row, sets error', async () => {
  vi.mocked(ipc.listHistory).mockResolvedValue(page(['a'], null));
  await history.load();
  vi.mocked(ipc.deleteRun).mockRejectedValueOnce(new Error('x'));
  expect(await history.remove('a')).toBe(false);
  expect(ids()).toEqual(['a']);
  expect(history.errorOp).toBe('Delete run');
  expect(history.error).not.toBeNull();
});

test('failed load sets error', async () => {
  vi.mocked(ipc.listHistory).mockRejectedValueOnce(new Error('db'));
  await history.load();
  expect(history.errorOp).toBe('Load history');
  expect(history.error?.code).toBe('INTERNAL');
});

test('failed open clears the previous detail', async () => {
  history.detail = { run: {} as never, tests: [], videoRelPath: null };
  vi.mocked(ipc.getRun).mockRejectedValue(new Error('x'));
  await history.open('r9');
  expect(history.detail).toBeNull();
  expect(history.error).not.toBeNull();
});
