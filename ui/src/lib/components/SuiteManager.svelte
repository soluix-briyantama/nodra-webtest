<script lang="ts">
  import { onMount } from 'svelte';
  import { environments } from '../state/environments.svelte';
  import { suites } from '../state/suites.svelte';
  import { describeError } from '../ipc/errors';

  let name = $state('');
  let testsCsv = $state('');
  let tagExpression = $state('');
  let setup = $state('');
  let teardown = $state('');
  let workers = $state('');
  let formError = $state<string | null>(null);
  let busy = $state(false);

  onMount(() => {
    void suites.refresh();
  });

  async function save(e: SubmitEvent) {
    e.preventDefault();
    const trimmedName = name.trim();
    if (!trimmedName) {
      formError = 'Enter a suite name.';
      return;
    }
    const tests = testsCsv
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    const trimmedTags = tagExpression.trim();
    if (tests.length === 0 && !trimmedTags) {
      formError = 'Specify at least one test or a tag expression.';
      return;
    }
    formError = null;
    const w = Number.parseInt(workers, 10);
    busy = true;
    try {
      const ok = await suites.save({
        name: trimmedName,
        tests,
        tagExpression: trimmedTags || null,
        setup: setup.trim() || null,
        teardown: teardown.trim() || null,
        environment: environments.active || null,
        profile: null,
        retries: null,
        failFast: null,
        workers: Number.isFinite(w) && w > 0 ? w : null,
      });
      if (ok) {
        name = '';
        testsCsv = '';
        tagExpression = '';
        setup = '';
        teardown = '';
        workers = '';
      }
    } finally {
      busy = false;
    }
  }

  async function removeSuite(suiteName: string) {
    busy = true;
    try {
      await suites.remove(suiteName);
    } finally {
      busy = false;
    }
  }
</script>

<section class="stack" aria-label="Suites">
  <h2>Suites</h2>
  {#if suites.error}
    <p class="error" role="alert">{describeError(suites.error, 'Suite')}</p>
  {/if}
  {#if formError}
    <p class="error" role="alert">{formError}</p>
  {/if}
  {#if suites.lastRun?.workersCappedReason}
    <p role="status">{suites.lastRun.workersCappedReason}</p>
  {/if}
  {#if suites.lastRun}
    {#each suites.lastRun.warnings as w, idx (idx)}
      <p role="status">{w}</p>
    {/each}
  {/if}
  {#if suites.lastStatus}
    <p class="muted">Last suite run: {suites.lastStatus}</p>
  {/if}

  {#if suites.loading && suites.items.length === 0}
    <div class="loading-state" role="status">Loading suites…</div>
  {:else if suites.items.length === 0}
    <div class="empty-state">No suites saved yet.</div>
  {:else}
    <ul class="suite-list">
      {#each suites.items as s (s.name)}
        <li class="row-between suite-item">
          <strong>{s.name}</strong>
          <div class="btn-group">
            <button
              type="button"
              class="btn sm pri"
              disabled={suites.running || busy}
              onclick={() => void suites.run(s.name, { environment: environments.active || null })}
            >
              Run
            </button>
            <button
              type="button"
              class="btn sm danger"
              disabled={suites.running || busy}
              onclick={() => void removeSuite(s.name)}
            >
              Delete
            </button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}

  <form onsubmit={save} class="stack">
    <h3>Save suite</h3>
    <label class="field"><span>Suite name</span><input type="text" bind:value={name} placeholder="smoke" required disabled={busy} /></label>
    <label class="field"><span>Tests (comma-separated)</span><input type="text" bind:value={testsCsv} placeholder="login, checkout" disabled={busy} /></label>
    <label class="field"><span>Or tag expression</span><input type="text" bind:value={tagExpression} placeholder="smoke !slow" disabled={busy} /></label>
    <label class="field"><span>Setup test</span><input type="text" bind:value={setup} placeholder="auth/login" disabled={busy} /></label>
    <label class="field"><span>Teardown test</span><input type="text" bind:value={teardown} placeholder="auth/logout" disabled={busy} /></label>
    <label class="field"><span>Workers</span><input type="number" min="1" max="64" bind:value={workers} placeholder="auto" disabled={busy} /></label>
    <div class="row">
      <button type="submit" class="btn pri" disabled={busy || suites.running}>
        {busy ? 'Saving…' : 'Save suite'}
      </button>
    </div>
  </form>
</section>

<style>
  .suite-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: var(--space-2);
  }
  .suite-item {
    padding: var(--space-2) var(--space-3);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  .suite-item strong {
    min-width: 0;
    overflow-wrap: anywhere;
  }
</style>
