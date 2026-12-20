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

  onMount(() => {
    void suites.refresh();
  });

  async function save(e: SubmitEvent) {
    e.preventDefault();
    const tests = testsCsv
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    const w = Number.parseInt(workers, 10);
    const ok = await suites.save({
      name: name.trim(),
      tests,
      tagExpression: tagExpression.trim() || null,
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
  }
</script>

<section aria-label="Suites">
  {#if suites.error}
    <p class="error" role="alert">{describeError(suites.error, 'Suite')}</p>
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
  <ul>
    {#each suites.items as s (s.name)}
      <li class="row">
        <strong>{s.name}</strong>
        <button
          type="button"
          class="btn pri"
          style="margin-left:auto"
          disabled={suites.running}
          onclick={() => void suites.run(s.name, { environment: environments.active || null })}
        >
          Run
        </button>
        <button type="button" class="btn" disabled={suites.running} onclick={() => void suites.remove(s.name)}>
          Delete
        </button>
      </li>
    {/each}
  </ul>
  <form onsubmit={save}>
    <label>Suite name <input type="text" bind:value={name} placeholder="smoke" required /></label>
    <label>Tests (comma-separated) <input type="text" bind:value={testsCsv} placeholder="login, checkout" /></label>
    <label>Or tag expression <input type="text" bind:value={tagExpression} placeholder="smoke !slow" /></label>
    <label>Setup test <input type="text" bind:value={setup} placeholder="auth/login" /></label>
    <label>Teardown test <input type="text" bind:value={teardown} placeholder="auth/logout" /></label>
    <label>Workers <input type="number" min="1" max="64" bind:value={workers} placeholder="auto" /></label>
    <button type="submit" class="btn pri">Save suite</button>
  </form>
</section>
