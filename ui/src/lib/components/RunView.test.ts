import { PRODUCT_NAME } from '../product';
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { RunDetailDto, RunTestDto, StepResult } from '../ipc';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => e,
  listHistory: vi.fn(),
  getRun: vi.fn(),
  deleteRun: vi.fn(),
  exportReport: vi.fn(),
}));
import { history } from '../state/history.svelte';
import { view } from '../state/view.svelte';
import RunView from './RunView.svelte';

const step = (seq: number, o: Partial<StepResult> = {}): StepResult => ({
  seq, parentSeq: null, testPath: 'tests/a.yml', stepId: `s${seq}`, action: 'click', status: 'passed', soft: false, locator: null, error: null,
  evidence: null, startedAt: '2026-01-02T03:04:05.000Z', durationMs: 12, attempt: 1, ...o,
});
const rt = (id: string, attempt: number, status: string, steps: StepResult[]): RunTestDto => ({
  id, testPath: 'tests/a.yml', testName: 'A', attempt, status, error: null, startedAt: '', finishedAt: null, durationMs: 10, steps,
});
const detail = (status: string, tests: RunTestDto[]): RunDetailDto => ({
  run: { id: 'r', kind: 'test', target: 'tests/a.yml', title: 'Login', status, error: null, environment: null, profile: null, browserName: 'Chrome', browserVersion: '120', appVersion: '0.1.0', startedAt: '', finishedAt: null, durationMs: status === 'running' ? null : 2500 },
  tests,
  videoRelPath: null,
});
let app: ReturnType<typeof mount>;
const show = (d: RunDetailDto | null) => {
  history.detail = d;
  app = mount(RunView, { target: document.body });
  flushSync();
};
beforeEach(() => {
  history.detailLoading = false;
  history.error = null;
});
afterEach(() => {
  void unmount(app);
  document.body.innerHTML = '';
});

test('heading, summary, nested rows and failure screenshot', () => {
  const failing = step(3, {
    status: 'failed', parentSeq: 2,
    error: { code: 'TIMEOUT', message: 'too slow', expected: null, actual: null },
    evidence: { screenshotPngBase64: 'AAAA', url: 'http://x/', domSnippet: null, consoleErrors: [], networkFailures: [], omitted: [] } as never,
  });
  show(detail('failed', [rt('t1', 1, 'failed', [step(1), step(2), failing])]));
  expect(document.querySelector('h2')?.textContent).toBe('Run: Login');
  expect(document.body.textContent).toContain(`Failed · 2.5 s · Chrome 120 · ${PRODUCT_NAME} 0.1.0`);
  const rows = document.querySelectorAll('table[aria-label="Steps"] tbody tr');
  expect(rows).toHaveLength(3);
  expect((rows[2]?.querySelectorAll('td')[2] as HTMLElement).style.paddingLeft).not.toBe('');
  expect((rows[0]?.querySelectorAll('td')[2] as HTMLElement).style.paddingLeft).toBe('');
  expect(document.querySelector('img[alt="Screenshot at failure"]')).not.toBeNull();
  expect(document.querySelector('h3')).toBeNull();
});

test('attempt headings; Enter selects a step', () => {
  const t1 = rt('t1', 1, 'failed', [step(1, { status: 'failed', error: { code: 'TIMEOUT', message: 'first', expected: null, actual: null } })]);
  const t2 = rt('t2', 2, 'passed', [step(1)]);
  show(detail('passed', [t1, t2]));
  expect([...document.querySelectorAll('h3')].map((h) => h.textContent)).toEqual(['Attempt 1 of 2', 'Attempt 2 of 2']);
  const row = document.querySelector('table tbody tr') as HTMLElement;
  row.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  flushSync();
  expect(row.classList.contains('sel')).toBe(true);
  expect(document.body.textContent).toContain('first (TIMEOUT)');
});

test('running notice, cancelled text, back', () => {
  show(detail('running', []));
  expect(document.body.textContent).toContain('This run is still running.');
  expect(document.body.textContent).toContain('Running · - ·');
  view.showRun('r');
  [...document.querySelectorAll('button')].find((b) => b.textContent === 'Back to history')?.click();
  expect(view.current.kind).toBe('history');
});

test('error alert', () => {
  history.error = { code: 'INVALID_ARGUMENT', message: 'run not found: z', details: null } as never;
  show(null);
  expect(document.querySelector('[role=alert]')).not.toBeNull();
});
