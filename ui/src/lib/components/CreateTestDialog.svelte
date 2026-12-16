<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  import { describeError } from '../ipc/errors';
  import { tests } from '../state/tests.svelte';

  let { oncancel }: { oncancel: () => void } = $props();
  let name = $state('');
  let root: HTMLDivElement;

  onMount(() => openFocus(root, 'input'));

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      oncancel();
    } else trapTab(root, e);
  }
  async function submit(e: Event) {
    e.preventDefault();
    if (await tests.create(name)) oncancel();
  }
</script>

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Create test" tabindex="-1" bind:this={root} {onkeydown}>
    <form onsubmit={submit} class="dialog" style="border:0;padding:0;min-width:0">
      <label>Name <input bind:value={name} required maxlength="200" /></label>
      {#if tests.error}<p class="error" role="alert">{describeError(tests.error, 'Create')}</p>{/if}
      <div class="row">
        <button type="button" class="btn" onclick={oncancel} disabled={tests.busy}>Cancel</button>
        <button type="submit" class="btn pri" disabled={tests.busy}>Create test</button>
      </div>
    </form>
  </div>
</div>
