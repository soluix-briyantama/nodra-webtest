<script module lang="ts">
  import type { RunStatus } from '../ipc/generated/RunStatus';

  export type RunKind = RunStatus | 'running';
  const KINDS: readonly string[] = ['passed', 'failed', 'errored', 'cancelled', 'running'];
  /** Narrow a DB status string; unknown values read as errored. */
  export function runKind(s: string): RunKind {
    return KINDS.includes(s) ? (s as RunKind) : 'errored';
  }
  export function statusLabel(k: RunKind): string {
    switch (k) {
      case 'passed': return 'Passed';
      case 'failed': return 'Failed';
      case 'errored': return 'Errored';
      case 'cancelled': return 'Stopped';
      case 'running': return 'Running';
      default: {
        const _never: never = k;
        return _never;
      }
    }
  }
  export function fmtDuration(ms: number | null): string {
    if (ms === null) return '-';
    return ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`;
  }
</script>

<script lang="ts">
  import { PRODUCT_NAME } from '../product';
  import { ACTION_LABELS } from './ActionLabels';
  import RunPanel from './RunPanel.svelte';
  import StepBadge from './StepBadge.svelte';
  import { onMount } from 'svelte';
  import * as ipc from '../ipc';
  import type { ReportFormatDto } from '../ipc';
  import { describeError } from '../ipc/errors';
  import { history } from '../state/history.svelte';
  import { view } from '../state/view.svelte';
  import '../table.css';

  const detail = $derived(history.detail);
  let selected = $state.raw<{ test: string; stepId: string } | null>(null);
  let exportMsg = $state<string | null>(null);
  let exporting = $state<ReportFormatDto | null>(null);
  async function exportAs(format: ReportFormatDto) {
    if (!run || exporting !== null) return;
    exporting = format;
    exportMsg = null;
    try {
      const saved = await ipc.exportReport(run.id, format);
      exportMsg = `Exported ${format.toUpperCase()} to ${saved}`;
    } catch (e) {
      history.error = ipc.normalize(e);
      history.errorOp = 'Export report';
    } finally {
      exporting = null;
    }
  }

  const run = $derived(detail?.run ?? null);
  const kind = $derived(run ? runKind(run.status) : 'running');
  const summaryText = $derived(
    run ? `${statusLabel(kind)} · ${fmtDuration(run.durationMs)} · ${run.browserName} ${run.browserVersion} · ${PRODUCT_NAME} ${run.appVersion}` : '',
  );
  const tests = $derived(detail?.tests ?? []);
  // Panel shows the selected step's test, else the last attempt.
  const panelTest = $derived(tests.find((t) => t.id === selected?.test) ?? tests[tests.length - 1] ?? null);

  let backBtn: HTMLButtonElement | undefined;
  onMount(() => backBtn?.focus());

  function back() {
    selected = null;
    history.error = null;
    view.showHistory();
  }
  function select(test: string, stepId: string) {
    selected = { test, stepId };
  }
  function onkey(e: KeyboardEvent, test: string, stepId: string) {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      select(test, stepId);
    }
  }
</script>

<section class="stack" aria-label="Run">
  <div class="row">
    <button type="button" class="btn" bind:this={backBtn} onclick={back}>Back to history</button>
    {#if run}
      <div class="row-end">
        <button type="button" class="btn" disabled={exporting !== null} onclick={() => void exportAs('html')}>
          {exporting === 'html' ? 'Exporting…' : 'Export HTML'}
        </button>
        <button type="button" class="btn" disabled={exporting !== null} onclick={() => void exportAs('junit')}>
          {exporting === 'junit' ? 'Exporting…' : 'Export JUnit'}
        </button>
        <button type="button" class="btn" disabled={exporting !== null} onclick={() => void exportAs('json')}>
          {exporting === 'json' ? 'Exporting…' : 'Export JSON'}
        </button>
        <button type="button" class="btn" disabled={exporting !== null} onclick={() => void exportAs('markdown')}>
          {exporting === 'markdown' ? 'Exporting…' : 'Export Markdown'}
        </button>
      </div>
    {/if}
  </div>
  {#if exportMsg}<p role="status">{exportMsg}</p>{/if}
  {#if history.error}<p class="error" role="alert">{describeError(history.error, history.errorOp)}</p>{/if}
  {#if history.detailLoading}
    <div class="loading-state" role="status"><p>Loading run…</p></div>
  {:else if run}
    <h2>Run: {run.title ?? run.target}</h2>
    <p class="muted">{summaryText}</p>
    {#if run.status === 'running'}<p role="status">This run is still running.</p>{/if}
    {#if detail?.videoRelPath}
      <p class="video-path">Failure video: <code>{detail.videoRelPath}</code></p>
    {/if}
    {#if tests.length === 0 && run.status !== 'running'}
      <div class="empty-state"><p>No steps recorded for this run.</p></div>
    {/if}
    {#each tests as t, ti (t.id)}
      {#if tests.length > 1}<h3>Attempt {ti + 1} of {tests.length}</h3>{/if}
      <div class="table-wrap">
        <table class="steps run-steps-table" aria-label="Steps" aria-rowcount={t.steps.length + 1}>
          <thead>
            <tr aria-rowindex="1">
              <th scope="col">#</th><th scope="col">Test</th><th scope="col">Action</th><th scope="col">Status</th>
            </tr>
          </thead>
          <tbody>
            {#each t.steps as s, i (s.seq)}
              {@const isSelected = selected?.test === t.id && selected.stepId === s.stepId}
              <tr
                aria-rowindex={i + 2}
                aria-selected={isSelected}
                class:sel={isSelected}
                tabindex="0"
                onclick={() => select(t.id, s.stepId)}
                onkeydown={(e) => onkey(e, t.id, s.stepId)}
              >
                <td>{s.seq}</td>
                <td title={s.testPath}>{s.testPath}</td>
                <td style:padding-left={s.parentSeq !== null ? '1.5em' : undefined}>{ACTION_LABELS[s.action]}</td>
                <td><StepBadge kind={s.status} soft={s.soft} durationMs={s.durationMs} /></td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/each}
    {#if panelTest}
      <RunPanel
        summary={run.status === 'running' ? null : { status: runKind(panelTest.status) === 'running' ? 'errored' : (runKind(panelTest.status) as RunStatus), error: null }}
        {summaryText}
        results={panelTest.steps}
        selectedStepId={selected?.test === panelTest.id ? selected.stepId : null}
        attempt={null}
      />
    {/if}
  {:else if !history.error}
    <div class="empty-state"><p>Run not found or no longer available.</p></div>
  {/if}
</section>

<style>
  .video-path { overflow-wrap: anywhere; }
  tbody tr { cursor: pointer; }
</style>
