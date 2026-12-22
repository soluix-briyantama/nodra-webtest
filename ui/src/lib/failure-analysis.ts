import type { Evidence, NetworkRequestEntry, StepResult } from './ipc';

export interface FailureAnalysis {
  probableCause: string;
  pageTitle: string | null;
  lastUrl: string | null;
  precedingSteps: StepResult[];
  endpoints: NetworkRequestEntry[];
  markdown: string;
}

function escapeCell(text: string): string {
  return text.replace(/\|/g, '\\|').replace(/\r?\n/g, ' ');
}

function formatStatus(entry: NetworkRequestEntry): string {
  if (entry.status !== undefined) return String(entry.status);
  if (entry.error) return entry.error;
  return entry.failed ? 'failed' : 'pending';
}

function diagnose(
  shown: StepResult,
  ev: Evidence | null,
  endpoints: NetworkRequestEntry[],
): string {
  const err5xx = endpoints.find((e) => e.status !== undefined && e.status >= 500);
  if (err5xx) {
    return `Server error (HTTP ${err5xx.status}) on ${err5xx.method} ${err5xx.url}`;
  }
  const errAuth = endpoints.find((e) => e.status === 401 || e.status === 403);
  if (errAuth) {
    return `Authentication/authorization error (HTTP ${errAuth.status}) on ${errAuth.method} ${errAuth.url}`;
  }
  const err4xx = endpoints.find((e) => e.status !== undefined && e.status >= 400 && e.status < 500);
  if (err4xx) {
    return `Client/API error (HTTP ${err4xx.status}) on ${err4xx.method} ${err4xx.url}`;
  }
  const netFail = endpoints.find((e) => e.failed && e.status === undefined);
  if (netFail) {
    const suffix = netFail.error ? ` (${netFail.error})` : '';
    return `Network/in-flight request failed on ${netFail.method} ${netFail.url}${suffix}`;
  }

  const consoleErr = ev?.consoleErrors.find((c) => c.level === 'error') ?? ev?.consoleErrors[0];
  if (consoleErr) {
    return `JavaScript console error: ${consoleErr.text}`;
  }

  const err = shown.error;
  if (err) {
    switch (err.code) {
      case 'ELEMENT_NOT_FOUND':
        return `Element not found: ${err.message}`;
      case 'ASSERTION_FAILED': {
        const diff =
          err.expected !== null || err.actual !== null
            ? ` (expected ${err.expected ?? 'null'}, got ${err.actual ?? 'null'})`
            : '';
        return `Assertion failed: ${err.message}${diff}`;
      }
      case 'TIMEOUT':
      case 'BROWSER_TIMEOUT':
        return `Timed out waiting for page or element: ${err.message}`;
      default:
        return err.message;
    }
  }

  return 'Step failed without an error message';
}

export function analyzeFailure(
  results: StepResult[],
  shown: StepResult,
  summaryText: string,
): FailureAnalysis {
  const ev = shown.evidence as Evidence | null;
  const recent = ev?.recentRequests ?? [];
  const endpoints: NetworkRequestEntry[] =
    recent.length > 0
      ? recent
      : (ev?.networkFailures ?? []).map((f) => ({
          method: 'GET',
          url: f.url,
          ...(f.status !== null ? { status: f.status } : {}),
          error: f.reason,
          failed: true,
        }));

  const pageTitle = ev?.pageTitle?.trim() || null;
  const lastUrl = ev?.url?.trim() || null;

  let idx = results.indexOf(shown);
  if (idx === -1) {
    idx = results.findIndex((r) => r.seq === shown.seq && r.stepId === shown.stepId);
  }
  const precedingSteps = idx > 0 ? results.slice(Math.max(0, idx - 5), idx) : [];
  const probableCause = diagnose(shown, ev, endpoints);

  const lines: string[] = ['## Failure Report', ''];
  if (summaryText) lines.push(`- **Summary**: ${summaryText}`);
  lines.push(`- **Failing step**: #${shown.seq} \`${shown.action}\` (\`${shown.stepId}\`) — ${shown.status}`);
  lines.push(`- **Probable cause**: ${probableCause}`);
  if (shown.error) {
    lines.push(`- **Error**: \`${shown.error.code}\` — ${shown.error.message}`);
    if (shown.error.expected !== null) lines.push(`- **Expected**: \`${shown.error.expected}\``);
    if (shown.error.actual !== null) lines.push(`- **Actual**: \`${shown.error.actual}\``);
  }
  if (pageTitle) lines.push(`- **Page title**: ${pageTitle}`);
  if (lastUrl) lines.push(`- **Last URL**: ${lastUrl}`);

  if (shown.healCandidates?.length) {
    lines.push('', '### Locator Candidates', '');
    for (const c of shown.healCandidates) {
      const reasons = c.reasons.length > 0 ? ` — ${c.reasons.join(', ')}` : '';
      lines.push(`- **${c.confidence}%** \`${JSON.stringify(c.locator)}\`${reasons}`);
    }
  }

  if (precedingSteps.length > 0) {
    lines.push('', '### Last Steps Before Failure', '');
    for (const s of precedingSteps) {
      lines.push(`- #${s.seq} \`${s.action}\` (\`${s.stepId}\`) — ${s.status} (${s.durationMs} ms)`);
    }
  }

  if (endpoints.length > 0) {
    lines.push('', '### Endpoints Hit Around Failure', '');
    lines.push('| Method | Status | Type | Duration | Endpoint |');
    lines.push('| --- | --- | --- | --- | --- |');
    for (const ep of endpoints) {
      const status = escapeCell(formatStatus(ep));
      const type = escapeCell(ep.resourceType ?? '-');
      const duration = ep.durationMs !== undefined ? `${ep.durationMs} ms` : '-';
      const url = escapeCell(ep.url);
      lines.push(`| ${escapeCell(ep.method)} | ${status} | ${type} | ${duration} | ${url} |`);
    }
  }

  if (ev && ev.consoleErrors.length > 0) {
    lines.push('', '### Console Errors', '');
    for (const c of ev.consoleErrors) {
      lines.push(`- \`${c.level}\`: ${c.text}`);
    }
  }

  if (ev?.domSnippet) {
    lines.push('', '### DOM Snapshot', '', '```html', ev.domSnippet, '```');
  }

  return {
    probableCause,
    pageTitle,
    lastUrl,
    precedingSteps,
    endpoints,
    markdown: lines.join('\n'),
  };
}
