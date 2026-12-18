<script lang="ts">
  import { onMount } from 'svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import StepBadge from './StepBadge.svelte';
  import { fmtDuration, runKind } from './RunView.svelte';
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
  const filtered = $derived(Object.values(history.filter).some((v) => v !== null));
  // Date inputs hold UTC dates; the filter carries the inclusive day bounds.
  let from = $state('');
  let to = $state('');

  onMount(() => void history.load());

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
    view.showRun(id);
    void history.open(id);
  }
  async function confirmDelete() {
    const id = deleting;
    deleting = null;
    if (id !== null) await history.remove(id);
  }
  const when = (iso: string) => iso.replace('T', ' ').replace(/\.\d+Z$/, ' UTC');
</script>

<section aria-label="History">
  <h2>History</h2>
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
    <button type="button" class="btn" onclick={clear}>Clear filters</button>
  </div>
  {#if history.error}<p class="error" role="alert">{describeError(history.error, history.errorOp)}</p>{/if}
  {#if history.runs.length === 0 && !history.loading}
    {#if filtered}
      <p class="muted">No runs match these filters.</p>
    {:else}
      <p class="muted">No runs yet. Run a test to see its result here.</p>
      <button type="button" class="btn pri" onclick={() => view.showEditor()}>Run a test</button>
    {/if}
  {:else}
    <div class="table-wrap">
      <table class="steps" aria-label="Runs" aria-rowcount={history.runs.length + 1}>
        <thead>
          <tr aria-rowindex="1">
            <th scope="col">Started</th><th scope="col">Test or suite</th><th scope="col">Status</th>
            <th scope="col">Duration</th><th scope="col">Environment</th><th scope="col">Browser</th>
            <th scope="col"><span class="sr-only">Actions</span></th>
          </tr>
        </thead>
        <tbody>
          {#each history.runs as r, i (r.id)}
            {@const title = r.title ?? r.target}
            <tr aria-rowindex={i + 2}>
              <td><button type="button" class="btn" aria-label={`Open run ${title}, ${when(r.startedAt)}`} onclick={() => open(r.id)}>{when(r.startedAt)}</button></td>
              <td title={title}>{title}</td>
              <td><StepBadge kind={runKind(r.status)} /></td>
              <td>{fmtDuration(r.durationMs)}</td>
              <td>{r.environment ?? '-'}</td>
              <td>{r.browserName} {r.browserVersion}</td>
              <td><button type="button" class="btn" aria-label={`Delete run ${title}, ${when(r.startedAt)}`} onclick={() => (deleting = r.id)}>Delete run</button></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    {#if history.next}
      <button type="button" class="btn" onclick={() => void history.more()} disabled={history.loading}>Load more</button>
    {/if}
  {/if}
</section>
{#if deleting}
  <ConfirmDialog message="Delete this run and its screenshots?" confirmLabel="Delete run" onconfirm={() => void confirmDelete()} oncancel={() => (deleting = null)} />
{/if}
