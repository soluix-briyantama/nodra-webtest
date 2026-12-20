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

<aside class="stack" aria-label="Live run diagnostics">
  <h3>Live diagnostics</h3>
  <p class="muted">URL: <code>{url ?? '—'}</code></p>
  <div>
    <strong>Console errors ({consoleErrors.length})</strong>
    {#if consoleErrors.length > 0}
      <ul>
        {#each consoleErrors as entry, i (i)}
          <li>[{entry.level}] {entry.text}</li>
        {/each}
      </ul>
    {/if}
  </div>
  <div>
    <strong>Network failures ({networkFailures.length})</strong>
    {#if networkFailures.length > 0}
      <ul>
        {#each networkFailures as fail, i (i)}
          <li>{fail.status ?? 'ERR'} {fail.url} — {fail.reason}</li>
        {/each}
      </ul>
    {/if}
  </div>
</aside>
