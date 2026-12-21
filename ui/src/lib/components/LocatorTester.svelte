<script lang="ts">
  import * as ipc from '../ipc';
  import type { LocatorTestResultDto } from '../ipc';
  import { describeError } from '../ipc/errors';

  let {
    initialLocator = '{"kind":"role","role":"button","name":"Submit","exact":true}',
  }: { initialLocator?: string } = $props();

  let locatorText = $state('');
  let lastInitial: string | undefined;
  let result = $state<LocatorTestResultDto | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    if (initialLocator !== lastInitial) {
      lastInitial = initialLocator;
      locatorText = initialLocator;
    }
  });

  async function runTest() {
    const trimmed = locatorText.trim();
    if (!trimmed) {
      result = null;
      error = 'Enter a locator JSON object.';
      return;
    }
    try {
      const parsed = JSON.parse(trimmed);
      if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
        result = null;
        error = 'Locator must be a JSON object.';
        return;
      }
    } catch {
      result = null;
      error = 'Locator must be valid JSON.';
      return;
    }
    busy = true;
    error = null;
    try {
      result = await ipc.testLocator(trimmed);
    } catch (e) {
      result = null;
      error = describeError(ipc.normalize(e), 'Locator test');
    } finally {
      busy = false;
    }
  }
</script>

<div class="stack">
  <label class="field">
    <span>Locator JSON</span>
    <input type="text" bind:value={locatorText} disabled={busy} oninput={() => (error = null)} />
  </label>
  <div class="row">
    <button type="button" class="btn" onclick={() => void runTest()} disabled={busy}>
      {busy ? 'Testing…' : 'Test & highlight'}
    </button>
    {#if result}
      <span class="badge tabular">{result.count} {result.count === 1 ? 'match' : 'matches'}</span>
      {#if result.count === 0}
        <span class="muted">No elements matched this locator</span>
      {:else if result.count > 1}
        <span class="muted">Ambiguous locator</span>
      {/if}
    {/if}
  </div>
  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
  {#if result && result.samples.length > 0}
    <ul>
      {#each result.samples as sample, i (i)}
        <li><code>{sample}</code></li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  ul,
  code {
    overflow-wrap: anywhere;
  }
</style>
