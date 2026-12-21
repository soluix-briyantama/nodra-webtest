import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test } from 'vitest';
import type { StepResult } from '../ipc/generated/StepResult';
import RunPanel from './RunPanel.svelte';

let app: ReturnType<typeof mount>;
afterEach(() => void unmount(app));

const res = (over: Partial<StepResult> = {}): StepResult => ({
  seq: 1, parentSeq: null, testPath: 't', stepId: 's1', action: 'click', status: 'failed', soft: false,
  locator: null, error: { code: 'ASSERTION_FAILED', message: 'Nope', expected: 'a', actual: 'b' },
  evidence: null, startedAt: '', durationMs: 5, attempt: 1, ...over,
});
function show(results: StepResult[], over: Record<string, unknown> = {}) {
  app = mount(RunPanel, {
    target: document.body,
    props: { summary: { status: 'failed', error: null }, summaryText: 'Test failed at step 1', results, selectedStepId: null, attempt: null, ...over } as never,
  });
  flushSync();
  return document.body.textContent ?? '';
}

test('summary line is visible text, not a live region', () => {
  show([]);
  expect(document.querySelector('section[aria-label="Run result"] [role="status"]')).toBeNull();
  expect(document.querySelector('section[aria-label="Run result"] > p')?.textContent).toBe('Test failed at step 1');
});

test('first failed result shown with expected, actual and code', () => {
  const t = show([res({ stepId: 's0', status: 'passed', error: null }), res()]);
  expect(t).toContain('Nope (ASSERTION_FAILED)');
  expect(t).toContain('Expected: a');
  expect(t).toContain('Actual: b');
});

test('selected step wins; fallback locator line', () => {
  const t = show([res({ stepId: 's1' }), res({ stepId: 's2', locator: { rank: 2, locator: {} }, error: { code: 'TIMEOUT', message: 'Slow', expected: null, actual: null } })], { selectedStepId: 's2' });
  expect(t).toContain('Slow (TIMEOUT)');
  expect(t).toContain('Fallback locator (rank 2)');
  expect(t).not.toContain('Expected');
});

test('evidence rendering', () => {
  const ev = { screenshotPngBase64: 'AAAA', url: 'http://x/', domSnippet: '<b>hi</b>', consoleErrors: [{ level: 'error', text: 'boom' }], networkFailures: [{ url: 'http://x/404', status: 404, reason: 'Not Found' }], omitted: ['screenshot', 'domSnippet'] };
  const t = show([res({ evidence: ev })]);
  expect(t).toContain('URL: http://x/');
  expect(document.querySelector('pre')?.textContent).toBe('<b>hi</b>');
  expect(t).toContain('boom');
  expect(t).toContain('http://x/404 404 Not Found');
  expect(document.querySelector('img')?.getAttribute('src')).toBe('data:image/png;base64,AAAA');
  expect(document.querySelector('img')?.getAttribute('alt')).toBe('Screenshot at failure');
  expect(t).toContain('Not captured: screenshot, domSnippet');
});

test('empty lists say None; no img without screenshot', () => {
  const ev = { screenshotPngBase64: null, url: null, domSnippet: null, consoleErrors: [], networkFailures: [], omitted: [] };
  const t = show([res({ evidence: ev })]);
  expect(t.match(/None/g)?.length).toBe(2);
  expect(document.querySelector('img')).toBeNull();
  expect(t).not.toContain('Not captured');
});

test('failure analysis renders probable cause, page title, and endpoints hit table', () => {
  const ev = {
    screenshotPngBase64: null,
    url: 'https://app.example.com/pay',
    pageTitle: 'Pay Now',
    domSnippet: null,
    consoleErrors: [],
    networkFailures: [],
    recentRequests: [
      { method: 'POST', url: 'https://app.example.com/api/pay', resourceType: 'fetch', status: 500, durationMs: 120, failed: true },
    ],
    omitted: [],
  };
  const t = show([res({ evidence: ev as StepResult['evidence'] })]);
  expect(t).toContain('Failure Analysis');
  expect(t).toContain('Server error (HTTP 500) on POST https://app.example.com/api/pay');
  expect(t).toContain('Page title: Pay Now');
  const table = document.querySelector('table[aria-label="Endpoints hit"]');
  expect(table).not.toBeNull();
  expect(table?.textContent).toContain('POST');
  expect(table?.textContent).toContain('500');
  expect(table?.textContent).toContain('https://app.example.com/api/pay');
  expect(document.querySelector('section[aria-label="Run result"] [role="status"]')).toBeNull();
});
