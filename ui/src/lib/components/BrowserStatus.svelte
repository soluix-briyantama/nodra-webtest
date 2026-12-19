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
  <p class="error" role="alert">{describeError(browsers.error, 'Detect browsers')}</p>
{:else if browsers.detection === null}
  <p class="muted" role="status">Looking for Chrome and Edge</p>
{:else if browsers.detection.noneFound}
  <section aria-label="No browser found">
    <p class="error" role="alert">No Chrome or Edge found. Install one, then reopen {PRODUCT_NAME}</p>
    {#each links as l (l.label)}
      <div class="row">
        <label>{l.label} <input type="text" readonly value={l.url} /></label>
        <button type="button" class="btn" onclick={(e) => copy(e.currentTarget, l.url)}>Copy {l.label} link</button>
      </div>
    {/each}
    {#if copied}<p role="status">Link copied</p>{/if}
    {#if manual}<p role="status">Press Ctrl+C to copy</p>{/if}
  </section>
{:else}
  <ul class="recent">
    {#each browsers.detection.browsers as b, i (b.kind)}
      <li>{b.name}{b.version ? ` ${b.version}` : ''}{i === 0 ? ' (default)' : ''}</li>
    {/each}
  </ul>
{/if}
