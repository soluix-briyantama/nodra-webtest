<script lang="ts">
  import type { ConsoleEntry, NetworkFailure } from '../ipc';

  let {
    url = null,
    consoleErrors = [],
    networkFailures = [],
  }: {
    url?: string | null;
    consoleErrors?: ConsoleEntry[];
    networkFailures?: NetworkFailure[];
  } = $props();
</script>

<aside class="stack diag-panel" aria-label="Live run diagnostics" aria-live="polite">
  <h3>Live diagnostics</h3>
  <p class="muted">URL: <code>{url ?? '—'}</code></p>
  <div class="diag-group">
    <strong>Console errors (<span class="tabular">{consoleErrors.length}</span>)</strong>
    {#if consoleErrors.length > 0}
      <ul>
        {#each consoleErrors as entry, i (i)}
          <li>[{entry.level}] {entry.text}</li>
        {/each}
      </ul>
    {:else}
      <p class="muted">No console errors.</p>
    {/if}
  </div>
  <div class="diag-group">
    <strong>Network failures (<span class="tabular">{networkFailures.length}</span>)</strong>
    {#if networkFailures.length > 0}
      <ul>
        {#each networkFailures as fail, i (i)}
          <li>{fail.status ?? 'ERR'} {fail.url} — {fail.reason}</li>
        {/each}
      </ul>
    {:else}
      <p class="muted">No network failures.</p>
    {/if}
  </div>
</aside>

<style>
  .diag-panel {
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    overflow-wrap: anywhere;
    max-height: 45vh;
    overflow-y: auto;
    padding: var(--space-3);
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .diag-group {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-1);
    min-width: 0;
  }
  .diag-panel ul {
    margin: 0;
    padding-left: var(--space-4);
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: var(--space-1);
    font-size: var(--text-xs);
    font-family: var(--font-mono);
  }
</style>
