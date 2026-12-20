<script lang="ts">
  import * as ipc from '../ipc';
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
  const ev = $derived(shown?.evidence ?? null);
  let baselineStatus = $state<string | null>(null);
  let acceptingBaseline = $state(false);
  let healStatus = $state<string | null>(null);
  let dismissedSteps = $state<Record<string, boolean>>({});

  const healSteps = $derived(
    results.filter(
      (r) =>
        !dismissedSteps[r.stepId] &&
        (r.status === 'healed' || (r.healCandidates && r.healCandidates.length > 0)),
    ),
  );

  async function promoteLocator(elementKey: string, locator: unknown, stepId: string) {
    healStatus = null;
    try {
      await ipc.healAcceptPromotion(elementKey, JSON.stringify(locator));
      dismissedSteps = { ...dismissedSteps, [stepId]: true };
      healStatus = `Updated element '${elementKey}' with promoted locator.`;
    } catch (e) {
      healStatus = ipc.normalize(e).message;
    }
  }

  async function acceptBaseline() {
    const vd = ev?.visualDiff;
    const actual = ev?.screenshotPngBase64;
    if (!vd || !actual || acceptingBaseline) return;
    acceptingBaseline = true;
    baselineStatus = null;
    try {
      const saved = await ipc.baselineAccept(vd.baselineName, actual);
      baselineStatus = `Saved baseline to ${saved}`;
    } catch (e) {
      baselineStatus = ipc.normalize(e).message;
    } finally {
      acceptingBaseline = false;
    }
  }
</script>

<section aria-label="Run result">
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
              <strong>{ev.visualDiff.diffPercent.toFixed(2)}%</strong>
              (threshold {ev.visualDiff.thresholdPercent.toFixed(2)}%)
            </p>
            {#if ev.screenshotPngBase64}
              <button type="button" class="btn" disabled={acceptingBaseline} onclick={acceptBaseline}>
                {acceptingBaseline ? 'Saving...' : 'Accept as baseline'}
              </button>
            {/if}
            {#if baselineStatus}<p role="status">{baselineStatus}</p>{/if}
            <div class="diff-grid">
              {#if ev.visualDiff.baselinePngBase64}
                <figure>
                  <figcaption>Baseline</figcaption>
                  <img alt="Baseline screenshot" src="data:image/png;base64,{ev.visualDiff.baselinePngBase64}" />
                </figure>
              {/if}
              {#if ev.screenshotPngBase64}
                <figure>
                  <figcaption>Actual</figcaption>
                  <img alt="Actual screenshot" src="data:image/png;base64,{ev.screenshotPngBase64}" />
                </figure>
              {/if}
              {#if ev.visualDiff.diffPngBase64}
                <figure>
                  <figcaption>Diff</figcaption>
                  <img alt="Visual diff" src="data:image/png;base64,{ev.visualDiff.diffPngBase64}" />
                </figure>
              {/if}
            </div>
          </div>
        {:else if ev.screenshotPngBase64}
          <img alt="Screenshot at failure" src="data:image/png;base64,{ev.screenshotPngBase64}" />
        {/if}
        {#if ev.omitted.length > 0}<p>Not captured: {ev.omitted.join(', ')}</p>{/if}
      {/if}
    </div>
  {/if}
  {#if healSteps.length > 0}
    <div class="heal-panel">
      <h3>Healing Proposals</h3>
      {#if healStatus}<p role="status">{healStatus}</p>{/if}
      {#each healSteps as hs (hs.stepId)}
        <div class="heal-card">
          <p>
            Step <code>{hs.stepId}</code>
            {#if hs.elementKey} · element <code>{hs.elementKey}</code>{/if}
            {#if hs.status === 'healed'} · <strong>Healed via fallback</strong>{/if}
          </p>
          {#if hs.status === 'healed' && hs.locator}
            <p>Working fallback: <code>{JSON.stringify(hs.locator.locator)}</code></p>
            <div class="row">
              {#if hs.elementKey}
                <button
                  type="button"
                  class="btn pri"
                  onclick={() => void promoteLocator(hs.elementKey!, hs.locator!.locator, hs.stepId)}
                >
                  Promote to primary
                </button>
              {/if}
              <button
                type="button"
                class="btn"
                onclick={() => (dismissedSteps = { ...dismissedSteps, [hs.stepId]: true })}
              >
                Reject
              </button>
            </div>
          {/if}
          {#if hs.healCandidates && hs.healCandidates.length > 0}
            <ul>
              {#each hs.healCandidates as cand, idx (idx)}
                <li>
                  <strong>{cand.confidence}%</strong>
                  <code>{JSON.stringify(cand.locator)}</code>
                  {#if cand.reasons.length > 0}
                    <span class="muted">({cand.reasons.join(', ')})</span>
                  {/if}
                  {#if hs.elementKey}
                    <button
                      type="button"
                      class="btn"
                      onclick={() => void promoteLocator(hs.elementKey!, cand.locator, hs.stepId)}
                    >
                      Apply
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
  .details { margin-top: var(--space-2); }
  pre { overflow: auto; max-height: 12em; }
  img { max-width: 100%; }
  .visual-diff { margin-top: var(--space-2); }
  .diff-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: var(--space-2); margin-top: var(--space-2); }
  .diff-grid figure { margin: 0; }
</style>
