<script lang="ts">
  import * as ipc from '../ipc';
  import type { LocatorTestResultDto } from '../ipc';
  import { describeError } from '../ipc/errors';

  let {
    initialLocator = '{"kind":"role","role":"button","name":"Submit","exact":true}',
  }: { initialLocator?: string } = $props();

  let locatorText = $state('');
  let result = $state<LocatorTestResultDto | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    if (!locatorText) locatorText = initialLocator;
  });

  async function runTest() {
    busy = true;
    error = null;
    try {
      result = await ipc.testLocator(locatorText);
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
    <input type="text" bind:value={locatorText} disabled={busy} />
  </label>
  <div class="row">
    <button type="button" class="btn" onclick={() => void runTest()} disabled={busy}>
      Test &amp; highlight
    </button>
    {#if result}
      <span class="badge">{result.count} {result.count === 1 ? 'match' : 'matches'}</span>
      {#if result.count > 1}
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
