import { expect, test } from 'vitest';
import type { Evidence, StepResult } from './ipc';
import { analyzeFailure } from './failure-analysis';

const makeStep = (seq: number, over: Partial<StepResult> = {}): StepResult => ({
  seq,
  parentSeq: null,
  testPath: 'tests/checkout.yml',
  stepId: `s${seq}`,
  action: 'click',
  status: 'passed',
  soft: false,
  locator: null,
  error: null,
  evidence: null,
  startedAt: '2026-01-01T00:00:00.000Z',
  durationMs: 25,
  attempt: 1,
  ...over,
});

test('diagnoses HTTP 5xx server error and renders endpoints table in Markdown', () => {
  const ev: Evidence = {
    screenshotPngBase64: null,
    url: 'https://app.example.com/checkout',
    pageTitle: 'Checkout — Store',
    domSnippet: '<main>Error</main>',
    consoleErrors: [],
    networkFailures: [],
    recentRequests: [
      { method: 'GET', url: 'https://app.example.com/api/cart', resourceType: 'fetch', status: 200, durationMs: 42, failed: false },
      { method: 'POST', url: 'https://app.example.com/api/orders', resourceType: 'fetch', status: 502, durationMs: 310, failed: true },
    ],
    omitted: [],
  };
  const failed = makeStep(2, {
    status: 'failed',
    error: { code: 'ELEMENT_NOT_FOUND', message: 'Confirmation banner not found', expected: null, actual: null },
    evidence: ev,
  });

  const analysis = analyzeFailure([makeStep(1), failed], failed, 'Test failed at step 2');
  expect(analysis.probableCause).toBe('Server error (HTTP 502) on POST https://app.example.com/api/orders');
  expect(analysis.pageTitle).toBe('Checkout — Store');
  expect(analysis.lastUrl).toBe('https://app.example.com/checkout');
  expect(analysis.endpoints).toHaveLength(2);
  expect(analysis.markdown).toContain('### Endpoints Hit Around Failure');
  expect(analysis.markdown).toContain('| POST | 502 | fetch | 310 ms | https://app.example.com/api/orders |');
  expect(analysis.markdown).toContain('- **Page title**: Checkout — Store');
});

test('diagnoses stalled in-flight network failure and falls back to timeout when no network/console errors', () => {
  const stalled = makeStep(1, {
    status: 'failed',
    error: { code: 'TIMEOUT', message: 'Timed out after 5000ms', expected: null, actual: null },
    evidence: {
      screenshotPngBase64: null,
      url: 'https://app.example.com/login',
      domSnippet: null,
      consoleErrors: [],
      networkFailures: [],
      recentRequests: [
        { method: 'POST', url: 'https://app.example.com/api/login', resourceType: 'xhr', error: 'net::ERR_TIMED_OUT', failed: true },
      ],
      omitted: [],
    } as Evidence,
  });
  const stalledAnalysis = analyzeFailure([stalled], stalled, 'Failed');
  expect(stalledAnalysis.probableCause).toBe(
    'Network/in-flight request failed on POST https://app.example.com/api/login (net::ERR_TIMED_OUT)',
  );

  const pureTimeout = makeStep(1, {
    status: 'failed',
    error: { code: 'TIMEOUT', message: 'Timed out waiting for #submit', expected: null, actual: null },
    evidence: null,
  });
  const timeoutAnalysis = analyzeFailure([pureTimeout], pureTimeout, 'Failed');
  expect(timeoutAnalysis.probableCause).toBe('Timed out waiting for page or element: Timed out waiting for #submit');
});

test('lists locator candidates for the failing step', () => {
  const failed = makeStep(1, {
    status: 'failed',
    healCandidates: [{ locator: { css: '#pay-now' }, confidence: 82, reasons: ['same text', 'same role'] }],
  });
  expect(analyzeFailure([failed], failed, '').markdown).toContain(
    '### Locator Candidates\n\n- **82%** `{"css":"#pay-now"}` — same text, same role',
  );
});

test('collects up to 5 preceding steps as breadcrumb', () => {
  const steps = [1, 2, 3, 4, 5, 6, 7].map((n) => makeStep(n, { action: n === 7 ? 'assert' : 'click' }));
  const failed = makeStep(8, {
    status: 'failed',
    error: { code: 'ASSERTION_FAILED', message: 'Mismatch', expected: 'Done', actual: 'Pending' },
  });
  const analysis = analyzeFailure([...steps, failed], failed, 'Failed at step 8');
  expect(analysis.precedingSteps.map((s) => s.stepId)).toEqual(['s3', 's4', 's5', 's6', 's7']);
  expect(analysis.probableCause).toBe('Assertion failed: Mismatch (expected Done, got Pending)');
  expect(analysis.markdown).toContain('### Last Steps Before Failure');
  expect(analysis.markdown).toContain('- #7 `assert` (`s7`)');
});
