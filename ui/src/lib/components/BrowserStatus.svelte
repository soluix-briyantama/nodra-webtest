<script lang="ts">
  import { PRODUCT_NAME } from '../product';
  import { describeError } from '../ipc/errors';
  import { browsers } from '../state/browsers.svelte';

  const links = [
    { label: 'Chrome', url: 'https://www.google.com/chrome/' },
    { label: 'Edge', url: 'https://www.microsoft.com/edge/download' },
  ];
  let copied = $state(false);
  let manual = $state(false);

  async function copy(btn: HTMLElement, url: string) {
    copied = false;
    manual = false;
    try {
      await navigator.clipboard.writeText(url);
      copied = true;
    } catch {
      btn.parentElement?.querySelector('input')?.select();
      manual = true;
    }
  }
</script>

{#if browsers.error}
  <section class="card" aria-label="Browser status">
    <p class="error" role="alert">{describeError(browsers.error, 'Detect browsers')}</p>
  </section>
{:else if browsers.detection === null}
  <section class="card" aria-label="Browser status">
    <p class="muted" role="status">Looking for Chrome and Edge</p>
  </section>
{:else if browsers.detection.noneFound}
  <section class="card" aria-label="No browser found">
    <p class="error" role="alert">No Chrome or Edge found. Install one, then reopen {PRODUCT_NAME}</p>
    <div class="stack">
      {#each links as l (l.label)}
        <div class="browser-link-row">
          <label class="browser-link-field">{l.label} <input type="text" class="mono" readonly value={l.url} /></label>
          <button type="button" class="btn" onclick={(e) => copy(e.currentTarget, l.url)}>Copy {l.label} link</button>
        </div>
      {/each}
    </div>
    {#if copied}<p class="meta" role="status">Link copied</p>{/if}
    {#if manual}<p class="meta" role="status">Press Ctrl+C to copy</p>{/if}
  </section>
{:else}
  <section class="card" aria-label="Detected browsers">
    <h2>Browsers</h2>
    <ul class="browser-list">
      {#each browsers.detection.browsers as b, i (b.kind)}
        <li>{b.name}{b.version ? ` ${b.version}` : ''}{i === 0 ? ' (default)' : ''}</li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .browser-link-row {
    display: flex;
    gap: var(--space-2);
    align-items: flex-end;
    flex-wrap: wrap;
  }
  .browser-link-field {
    flex: 1 1 260px;
    min-width: 0;
  }
  .browser-link-field input {
    width: 100%;
    min-width: 0;
  }
  .browser-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: var(--space-2);
  }
  .browser-list li {
    padding: var(--space-2) var(--space-3);
    background: var(--surface);
    border: 1px solid var(--border-soft);
    border-radius: var(--radius-sm);
    color: var(--fg-2);
    font-size: var(--text-sm);
  }
</style>
