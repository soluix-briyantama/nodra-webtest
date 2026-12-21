<script lang="ts">
  import { onMount, tick } from 'svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import StepBadge from './StepBadge.svelte';
  import { fmtDuration, runKind } from './RunView.svelte';
  import * as ipc from '../ipc';
  import { describeError } from '../ipc/errors';
  import { history } from '../state/history.svelte';
  import { tests } from '../state/tests.svelte';
  import { view } from '../state/view.svelte';
  import '../table.css';

  const STATUSES = [
    ['', 'Any status'],
    ['running', 'Running'],
    ['passed', 'Passed'],
    ['failed', 'Failed'],
    ['errored', 'Errored'],
    ['cancelled', 'Stopped'],
  ] as const;
  let deleting = $state<string | null>(null);
  let pruneMsg = $state<string | null>(null);
  let pruning = $state(false);
  async function pruneOld() {
    if (pruning) return;
    pruning = true;
    pruneMsg = null;
    try {
      const r = await ipc.pruneRetention();
      pruneMsg = `Pruned ${r.runsDeleted} runs and ${r.filesDeleted} files`;
      await history.load();
    } catch (e) {
      history.error = ipc.normalize(e);
      history.errorOp = 'Prune runs';
    } finally {
      pruning = false;
    }
  }
  const filtered = $derived(Object.values(history.filter).some((v) => v !== null));
  // Date inputs hold UTC dates; the filter carries the inclusive day bounds.
  let from = $state(history.filter.from?.slice(0, 10) ?? '');
  let to = $state(history.filter.to?.slice(0, 10) ?? '');
  let heading: HTMLElement | undefined;
  let root: HTMLElement | undefined;

  const rowButton = (id: string) => root?.querySelector<HTMLElement>(`[data-run="${CSS.escape(id)}"]`) ?? null;

  onMount(() => {
    if (history.stale) void history.load();
    const id = history.lastOpened;
    history.lastOpened = null;
    if (id !== null) void tick().then(() => (rowButton(id) ?? heading)?.focus());
  });

  const text = (patch: 'suite' | 'environment') => (e: Event) => {
    const v = (e.currentTarget as HTMLInputElement).value.trim();
    void history.setFilter({ [patch]: v === '' ? null : v });
  };
  const pick = (patch: 'test' | 'status') => (e: Event) => {
    const v = (e.currentTarget as HTMLSelectElement).value;
    void history.setFilter({ [patch]: v === '' ? null : v });
  };
  function date(which: 'from' | 'to', e: Event) {
    const v = (e.currentTarget as HTMLInputElement).value;
    if (which === 'from') from = v;
    else to = v;
    const bound = v === '' ? null : which === 'from' ? `${v}T00:00:00.000Z` : `${v}T23:59:59.999Z`;
    void history.setFilter({ [which]: bound });
  }
  function clear() {
    from = '';
    to = '';
    void history.clearFilter();
  }
  function open(id: string) {
    history.error = null;
    view.showRun(id);
    void history.open(id);
  }
  async function confirmDelete() {
    const id = deleting;
    deleting = null;
    if (id === null) return;
    const i = history.runs.findIndex((r) => r.id === id);
    const near = history.runs[i + 1] ?? history.runs[i - 1];
    if (!(await history.remove(id))) return;
    await tick();
    ((near ? rowButton(near.id) : null) ?? heading)?.focus();
  }
  const when = (iso: string) => iso.replace('T', ' ').replace(/\.\d+Z$/, ' UTC');
</script>

<section class="stack" aria-label="History" bind:this={root}>
  <div class="row">
    <h2 tabindex="-1" bind:this={heading}>History</h2>
    <div class="row-end">
      <button type="button" class="btn" disabled={pruning} onclick={() => void pruneOld()}>
        {pruning ? 'Pruning…' : 'Prune old runs'}
      </button>
    </div>
  </div>
  {#if pruneMsg}<p role="status">{pruneMsg}</p>{/if}
  <div class="row filters">
    <label>Test
      <select value={history.filter.test ?? ''} onchange={pick('test')}>
        <option value="">Any test</option>
        {#each tests.list as t (t.path)}<option value={t.path}>{t.name} ({t.path})</option>{/each}
      </select>
    </label>
    <label>Suite <input type="text" value={history.filter.suite ?? ''} onchange={text('suite')} /></label>
    <label>Status
      <select value={history.filter.status ?? ''} onchange={pick('status')}>
        {#each STATUSES as [v, l] (v)}<option value={v}>{l}</option>{/each}
      </select>
    </label>
    <label>Environment <input type="text" value={history.filter.environment ?? ''} onchange={text('environment')} /></label>
    <label>From (UTC) <input type="date" value={from} onchange={(e) => date('from', e)} /></label>
    <label>To (UTC) <input type="date" value={to} onchange={(e) => date('to', e)} /></label>
    <button type="button" class="btn" disabled={!filtered} onclick={clear}>Clear filters</button>
  </div>
  {#if history.error}<p class="error" role="alert">{describeError(history.error, history.errorOp)}</p>{/if}
  {#if history.loading && history.runs.length === 0}
    <div class="loading-state" role="status"><p>Loading run history…</p></div>
  {:else if history.runs.length === 0}
    <div class="empty-state">
      {#if filtered}
        <p class="muted">No runs match these filters.</p>
      {:else}
        <p class="muted">No runs yet. Run a test to see its result here.</p>
        <button type="button" class="btn pri" onclick={() => view.showEditor()}>Run a test</button>
      {/if}
    </div>
  {:else}
    <div class="table-wrap">
      <table class="steps runs-table" aria-label="Runs" aria-rowcount={history.next ? -1 : history.runs.length + 1}>
        <thead>
          <tr aria-rowindex="1">
            <th scope="col">Started</th>
            <th scope="col">Test or suite</th>
            <th scope="col">Status</th>
            <th scope="col" class="col-num">Duration</th>
            <th scope="col">Environment</th>
            <th scope="col">Browser</th>
            <th scope="col"><span class="sr-only">Actions</span></th>
          </tr>
        </thead>
        <tbody>
          {#each history.runs as r, i (r.id)}
            {@const title = r.title ?? r.target}
            {@const browser = `${r.browserName} ${r.browserVersion}`.trim()}
            <tr aria-rowindex={i + 2}>
              <td><button type="button" class="btn sm" data-run={r.id} aria-label={`Open run ${title}, ${when(r.startedAt)}`} onclick={() => open(r.id)}>{when(r.startedAt)}</button></td>
              <td class="col-trunc" title={title}>{title}</td>
              <td><StepBadge kind={runKind(r.status)} /></td>
              <td class="col-num">{fmtDuration(r.durationMs)}</td>
              <td class="col-trunc" title={r.environment ?? undefined}>{r.environment ?? '-'}</td>
              <td class="col-trunc" title={browser}>{browser}</td>
              <td><button type="button" class="btn sm danger" aria-label={`Delete run ${title}, ${when(r.startedAt)}`} onclick={() => (deleting = r.id)}>Delete run</button></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    {#if history.next}
      <div>
        <button type="button" class="btn" onclick={() => void history.more()} disabled={history.loading}>Load more</button>
      </div>
    {/if}
  {/if}
</section>
{#if deleting}
  <ConfirmDialog message="Delete this run and its screenshots?" confirmLabel="Delete run" onconfirm={() => void confirmDelete()} oncancel={() => (deleting = null)} />
{/if}

<style>
  .filters { align-items: end; flex-wrap: wrap; gap: var(--space-2) var(--space-3); }
  .filters select { max-width: 220px; }
</style>
