<script lang="ts">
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
</script>

<section aria-label="Run result">
  {#if summary}
    <p role="status">{summaryText}{#if attempt && attempt.of > 1} (attempt {attempt.n} of {attempt.of}){/if}</p>
  {/if}
  {#if shown}
    <div class="details">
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
        {#if ev.screenshotPngBase64}
          <img alt="Screenshot at failure" src="data:image/png;base64,{ev.screenshotPngBase64}" />
        {/if}
        {#if ev.omitted.length > 0}<p>Not captured: {ev.omitted.join(', ')}</p>{/if}
      {/if}
    </div>
  {/if}
</section>

<style>
  .details { margin-top: var(--space-2); }
  pre { overflow: auto; max-height: 12em; }
  img { max-width: 100%; }
</style>
