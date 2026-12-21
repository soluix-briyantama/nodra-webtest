<script lang="ts">
  import { analyzeFailure } from '../failure-analysis';
  import * as ipc from '../ipc';
  import type { Evidence } from '../ipc';
  import type { RunStatus } from '../ipc/generated/RunStatus';
  import type { RunError } from '../ipc/generated/RunError';
  import type { StepResult } from '../ipc/generated/StepResult';
  import '../table.css';

  let {
    summary,
    summaryText,
    results,
    selectedStepId,
    attempt,
  }: {
    summary: { status: RunStatus; error: RunError | null } | null;
    summaryText: string;
    results: StepResult[];
    selectedStepId: string | null;
    attempt: { n: number; of: number } | null;
  } = $props();

  const shown = $derived(
    (selectedStepId !== null ? results.find((r) => r.stepId === selectedStepId) : undefined) ??
      results.find((r) => r.status === 'failed' || r.status === 'errored'),
  );
  const err = $derived(shown?.error ?? null);
  const ev = $derived((shown?.evidence ?? null) as Evidence | null);
  const isFailure = $derived(shown?.status === 'failed' || shown?.status === 'errored');
  const analysis = $derived(shown && isFailure ? analyzeFailure(results, shown, summaryText) : null);
  type Feedback = { kind: 'ok' | 'error'; text: string } | null;

  let baselineFeedback = $state<Feedback>(null);
  let acceptingBaseline = $state(false);
  let healFeedback = $state<Feedback>(null);
  let promoting = $state(false);
  let dismissedSteps = $state<Record<string, boolean>>({});
  let copiedReport = $state(false);

  $effect(() => {
    void selectedStepId;
    void results;
    baselineFeedback = null;
    healFeedback = null;
    copiedReport = false;
  });

  async function copyFailureReport() {
    if (!analysis) return;
    try {
      await navigator.clipboard.writeText(analysis.markdown);
      copiedReport = true;
      setTimeout(() => (copiedReport = false), 2000);
    } catch {
      copiedReport = false;
    }
  }

  $effect(() => {
    void results;
    dismissedSteps = {};
  });

  const healSteps = $derived(
    results.filter(
      (r) =>
        !dismissedSteps[r.stepId] &&
        (r.status === 'healed' || (r.healCandidates && r.healCandidates.length > 0)),
    ),
  );

  async function promoteLocator(elementKey: string, locator: unknown, stepId: string) {
    if (promoting) return;
    promoting = true;
    healFeedback = null;
    try {
      await ipc.healAcceptPromotion(elementKey, JSON.stringify(locator));
      dismissedSteps = { ...dismissedSteps, [stepId]: true };
      healFeedback = { kind: 'ok', text: `Updated element '${elementKey}' with promoted locator.` };
    } catch (e) {
      healFeedback = { kind: 'error', text: ipc.normalize(e).message };
    } finally {
      promoting = false;
    }
  }

  async function acceptBaseline() {
    const vd = ev?.visualDiff;
    const actual = ev?.screenshotPngBase64;
    if (!vd || !actual || acceptingBaseline) return;
    acceptingBaseline = true;
    baselineFeedback = null;
    try {
      const saved = await ipc.baselineAccept(vd.baselineName, actual);
      baselineFeedback = { kind: 'ok', text: `Saved baseline to ${saved}` };
    } catch (e) {
      baselineFeedback = { kind: 'error', text: ipc.normalize(e).message };
    } finally {
      acceptingBaseline = false;
    }
  }
</script>

<section class="card" aria-label="Run result">
  {#if summary}
    <p>{summaryText}{#if attempt && attempt.of > 1} (attempt {attempt.n} of {attempt.of}){/if}</p>
  {/if}
  {#if shown}
    <div class="details">
      {#if shown.action === 'script'}<p><strong>&lt;/&gt; Script step</strong> (QuickJS sandbox)</p>{/if}
      {#if err}
        <p>{err.message} ({err.code})</p>
        {#if err.expected !== null}<p>Expected: <code>{err.expected}</code></p>{/if}
        {#if err.actual !== null}<p>Actual: <code>{err.actual}</code></p>{/if}
      {/if}
      {#if shown.locator && shown.locator.rank > 1}<p>Fallback locator (rank {shown.locator.rank})</p>{/if}
      {#if analysis}
        <div class="analysis-card" aria-label="Failure analysis">
          <div class="row-between">
            <strong>Failure Analysis</strong>
            <button type="button" class="btn sm" onclick={() => void copyFailureReport()}>
              {copiedReport ? 'Copied' : 'Copy failure report'}
            </button>
          </div>
          <p>{analysis.probableCause}</p>
          {#if analysis.pageTitle}
            <p class="meta">Page title: {analysis.pageTitle}</p>
          {/if}
          {#if analysis.precedingSteps.length > 0}
            <div>
              <p class="meta">Last steps before error</p>
              <ol class="analysis-steps">
                {#each analysis.precedingSteps as prev (prev.seq)}
                  <li>#{prev.seq} <code>{prev.action}</code> ({prev.stepId}) · {prev.status}</li>
                {/each}
              </ol>
            </div>
          {/if}
          {#if analysis.endpoints.length > 0}
            <div class="table-scroll">
              <p class="meta">Endpoints hit</p>
              <table class="endpoints-table" aria-label="Endpoints hit">
                <thead>
                  <tr>
                    <th scope="col">Method</th>
                    <th scope="col">Status</th>
                    <th scope="col">Type</th>
                    <th scope="col">Duration</th>
                    <th scope="col">Endpoint</th>
                  </tr>
                </thead>
                <tbody>
                  {#each analysis.endpoints as ep, i (i)}
                    <tr class:ep-failed={ep.failed}>
                      <td class="mono">{ep.method}</td>
                      <td class="mono tabular">{ep.status ?? ep.error ?? (ep.failed ? 'failed' : 'pending')}</td>
                      <td>{ep.resourceType ?? '-'}</td>
                      <td class="tabular">{ep.durationMs !== undefined ? `${ep.durationMs} ms` : '-'}</td>
                      <td class="mono ep-url">{ep.url}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>
      {/if}
      {#if ev}
        {#if ev.url}<p>URL: {ev.url}</p>{/if}
        {#if ev.domSnippet}<p>DOM snippet</p><pre>{ev.domSnippet}</pre>{/if}
        <p>Console errors</p>
        {#if ev.consoleErrors.length === 0}<p>None</p>{:else}
          <ul>{#each ev.consoleErrors as c, n (n)}<li>{c.level}: {c.text}</li>{/each}</ul>
        {/if}
        <p>Network failures</p>
        {#if ev.networkFailures.length === 0}<p>None</p>{:else}
          <ul>{#each ev.networkFailures as f, n (n)}<li>{f.url} {f.status ?? ''} {f.reason}</li>{/each}</ul>
        {/if}
        {#if ev.visualDiff}
          <div class="visual-diff">
            <p>
              Visual diff ({ev.visualDiff.baselineName}):
              <strong class="tabular">{ev.visualDiff.diffPercent.toFixed(2)}%</strong>
              (threshold <span class="tabular">{ev.visualDiff.thresholdPercent.toFixed(2)}%</span>)
            </p>
            {#if ev.screenshotPngBase64}
              <button
                type="button"
                class="btn"
                disabled={acceptingBaseline}
                aria-label={`Accept actual screenshot as baseline ${ev.visualDiff.baselineName}`}
                onclick={acceptBaseline}
              >
                {acceptingBaseline ? 'Saving…' : 'Accept as baseline'}
              </button>
            {/if}
            {#if baselineFeedback}
              {#if baselineFeedback.kind === 'error'}
                <p class="error" role="alert">{baselineFeedback.text}</p>
              {:else}
                <p role="status">{baselineFeedback.text}</p>
              {/if}
            {/if}
            <div class="diff-grid">
              {#if ev.visualDiff.baselinePngBase64}
                <figure>
                  <figcaption class="meta">Baseline</figcaption>
                  <img alt={`Baseline screenshot for ${ev.visualDiff.baselineName}`} src="data:image/png;base64,{ev.visualDiff.baselinePngBase64}" />
                </figure>
              {/if}
              {#if ev.screenshotPngBase64}
                <figure>
                  <figcaption class="meta">Actual</figcaption>
                  <img alt={`Actual screenshot for ${ev.visualDiff.baselineName}`} src="data:image/png;base64,{ev.screenshotPngBase64}" />
                </figure>
              {/if}
              {#if ev.visualDiff.diffPngBase64}
                <figure>
                  <figcaption class="meta">Diff</figcaption>
                  <img alt={`Visual diff for ${ev.visualDiff.baselineName}`} src="data:image/png;base64,{ev.visualDiff.diffPngBase64}" />
                </figure>
              {/if}
            </div>
          </div>
        {:else if ev.screenshotPngBase64}
          <img
            alt={isFailure ? 'Screenshot at failure' : 'Screenshot at finish'}
            src="data:image/png;base64,{ev.screenshotPngBase64}"
          />
        {/if}
        {#if ev.omitted.length > 0}<p class="muted">Not captured: {ev.omitted.join(', ')}</p>{/if}
      {/if}
    </div>
  {/if}
  {#if healSteps.length > 0 || healFeedback}
    <div class="heal-panel" aria-label="Healing proposals">
      <h3>Healing Proposals</h3>
      {#if healFeedback}
        {#if healFeedback.kind === 'error'}
          <p class="error" role="alert">{healFeedback.text}</p>
        {:else}
          <p role="status">{healFeedback.text}</p>
        {/if}
      {/if}
      {#each healSteps as hs (hs.stepId)}
        <div class="heal-card">
          <p>
            Step <code>{hs.stepId}</code>
            {#if hs.elementKey} · element <code>{hs.elementKey}</code>{/if}
            {#if hs.status === 'healed'} · <strong>Healed via fallback</strong>{/if}
          </p>
          {#if hs.status === 'healed' && hs.locator}
            <p>Working fallback: <code class="locator-code">{JSON.stringify(hs.locator.locator)}</code></p>
            <div class="row">
              {#if hs.elementKey}
                <button
                  type="button"
                  class="btn pri sm"
                  disabled={promoting}
                  aria-label={`Promote fallback locator to primary for ${hs.elementKey}`}
                  onclick={() => void promoteLocator(hs.elementKey!, hs.locator!.locator, hs.stepId)}
                >
                  {promoting ? 'Promoting…' : 'Promote to primary'}
                </button>
              {/if}
              <button
                type="button"
                class="btn sm"
                disabled={promoting}
                aria-label={`Reject healing proposal for step ${hs.stepId}`}
                onclick={() => (dismissedSteps = { ...dismissedSteps, [hs.stepId]: true })}
              >
                Reject
              </button>
            </div>
          {/if}
          {#if hs.healCandidates && hs.healCandidates.length > 0}
            <ul class="heal-candidates">
              {#each hs.healCandidates as cand, idx (idx)}
                <li class="row">
                  <strong class="tabular">{cand.confidence}%</strong>
                  <code class="locator-code">{JSON.stringify(cand.locator)}</code>
                  {#if cand.reasons.length > 0}
                    <span class="muted">({cand.reasons.join(', ')})</span>
                  {/if}
                  {#if hs.elementKey}
                    <button
                      type="button"
                      class="btn sm"
                      disabled={promoting}
                      aria-label={`Apply candidate locator (${cand.confidence}% confidence) for ${hs.elementKey}`}
                      onclick={() => void promoteLocator(hs.elementKey!, cand.locator, hs.stepId)}
                    >
                      {promoting ? 'Applying…' : 'Apply'}
                    </button>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</section>

<style>
  section {
    display: grid;
    gap: var(--space-3);
    min-width: 0;
  }
  .details {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-2);
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .details ul {
    margin: 0;
    padding-left: var(--space-4);
    display: grid;
    gap: var(--space-1);
    overflow-wrap: anywhere;
  }
  .details code,
  .locator-code {
    min-width: 0;
    overflow-wrap: anywhere;
    word-break: break-word;
  }
  pre {
    overflow: auto;
    max-height: 12em;
    padding: var(--space-2);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  img {
    display: block;
    max-width: 100%;
    max-height: 360px;
    object-fit: contain;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg);
  }
  .visual-diff {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }
  .diff-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: var(--space-2);
  }
  .diff-grid figure {
    margin: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: var(--space-1);
  }
  .heal-candidates {
    margin: 0;
    padding-left: var(--space-4);
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: var(--space-2);
  }
</style>
