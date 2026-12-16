<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  let { message, confirmLabel, onconfirm, oncancel }: { message: string; confirmLabel: string; onconfirm: () => void; oncancel: () => void } = $props();
  let root: HTMLDivElement;

  onMount(() => openFocus(root, 'button'));

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      oncancel();
    } else trapTab(root, e);
  }
</script>

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-label={message} tabindex="-1" bind:this={root} {onkeydown}>
    <p>{message}</p>
    <div class="row">
      <button type="button" class="btn" onclick={oncancel}>Cancel</button>
      <button type="button" class="btn pri" onclick={onconfirm}>{confirmLabel}</button>
    </div>
  </div>
</div>
