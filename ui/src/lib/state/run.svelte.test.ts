import { beforeEach, expect, test, vi } from 'vitest';
import type { RunEvent, StepResult } from '../ipc';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  runStart: vi.fn(),
  runControl: vi.fn().mockResolvedValue(undefined),
}));
import * as ipc from '../ipc';
import { run } from './run.svelte';

const result = (stepId: string, status: StepResult['status'], seq = 1, parentSeq: number | null = null): StepResult => ({
  seq, parentSeq, testPath: 't', stepId, action: 'click', status, soft: false, locator: null,
  error: null, evidence: null, startedAt: '', durationMs: 5, attempt: 1,
});
const fin = (status: 'passed' | 'failed' | 'errored' | 'cancelled'): RunEvent =>
  ({ kind: 'finished', status, error: null, attempts: 1, durationMs: 1 });
const started: RunEvent = { kind: 'started', runId: 'r1', testPath: 't', testName: 't', startedAt: '', totalSteps: 3 };

beforeEach(() => {
  vi.clearAllMocks();
  run.reset();
});

test('events drive state', () => {
  run.apply(started);
  expect(run.phase).toBe('running');
  run.apply({ kind: 'stepStarted', seq: 1, parentSeq: null, testPath: 't', stepId: 'a', action: 'click' });
  expect(run.current).toEqual({ stepId: 'a' });
  run.apply({ kind: 'stepFinished', result: result('a', 'passed') });
  run.apply({ kind: 'stepFinished', result: result('x', 'passed', 2, 1) });
  expect(Object.keys(run.results)).toEqual(['a']);
  expect(run.nested).toHaveLength(1);
  run.apply({ kind: 'paused', nextSeq: 3, reason: 'requested' });
  expect(run.phase).toBe('paused');
  expect(run.announcement).toBe('Paused before step 3');
  run.apply({ kind: 'resumed' });
  expect(run.phase).toBe('running');
  run.apply(fin('passed'));
  expect(run.phase).toBe('finished');
  expect(run.announcement).toBe('All steps passed');
});

test('attemptStarted stores attempt and clears results', () => {
  run.apply(started);
  run.apply({ kind: 'stepFinished', result: result('a', 'failed') });
  run.apply({ kind: 'attemptStarted', attempt: 2, of: 2 });
  expect(run.attempt).toEqual({ n: 2, of: 2 });
  expect(run.results).toEqual({});
});

test('summary texts', async () => {
  vi.mocked(ipc.runStart).mockResolvedValue({ runId: 'r1' });
  await run.start('t', { kind: 'all' }, ['a', 'b', 'c']);
  run.apply(started);
  run.apply({ kind: 'stepFinished', result: result('a', 'passed', 1) });
  run.apply({ kind: 'stepFinished', result: result('c', 'failed', 3) });
  run.apply(fin('failed'));
  expect(run.summaryText()).toBe('Test failed at step 3');
  run.apply({ kind: 'finished', status: 'errored', error: { code: 'BROWSER_TIMEOUT', message: 'browser did not respond', expected: null, actual: null }, attempts: 1, durationMs: 1 });
  expect(run.summaryText()).toBe('Run errored: browser did not respond (BROWSER_TIMEOUT)');
  run.apply(fin('cancelled'));
  expect(run.summaryText()).toBe('Run stopped');
});

test('failed step number falls back to seq', () => {
  run.apply({ kind: 'stepFinished', result: result('z', 'failed', 4) });
  run.apply(fin('failed'));
  expect(run.summaryText()).toBe('Test failed at step 4');
});

test('start rejection sets error, phase idle', async () => {
  vi.mocked(ipc.runStart).mockRejectedValue({ code: 'BROWSER_UNAVAILABLE', message: 'm', details: null });
  await run.start('t', { kind: 'all' }, []);
  expect(run.error?.code).toBe('BROWSER_UNAVAILABLE');
  expect(run.phase).toBe('idle');
});

test('second start while one is pending is a no-op', async () => {
  let resolve!: (v: { runId: string }) => void;
  vi.mocked(ipc.runStart).mockImplementation(
    (_p, _s, cb) =>
      new Promise((r) => {
        resolve = (v) => (cb(started), r(v));
      }),
  );
  const a = run.start('t', { kind: 'all' }, []);
  expect(run.phase).toBe('running');
  const b = run.start('t', { kind: 'all' }, []);
  resolve({ runId: 'r1' });
  await Promise.all([a, b]);
  expect(ipc.runStart).toHaveBeenCalledTimes(1);
  expect(run.runId).toBe('r1');
});

test('control and stop call ipc with the run id', async () => {
  vi.mocked(ipc.runStart).mockImplementation(async (_p, _s, cb) => {
    cb(started);
    return { runId: 'r1' };
  });
  await run.start('t', { kind: 'all' }, []);
  await run.control('pause');
  await run.stop();
  expect(ipc.runControl).toHaveBeenCalledWith('r1', 'pause');
  expect(ipc.runControl).toHaveBeenCalledWith('r1', 'stop');
});

test('stop pressed during launch is sent once the run id arrives', async () => {
  let resolve!: (v: { runId: string }) => void;
  vi.mocked(ipc.runStart).mockImplementation(() => new Promise((r) => (resolve = r)));
  const starting = run.start('t', { kind: 'all' }, []);
  await run.stop();
  expect(ipc.runControl).not.toHaveBeenCalled();
  resolve({ runId: 'r1' });
  await starting;
  expect(ipc.runControl).toHaveBeenCalledWith('r1', 'stop');
});
