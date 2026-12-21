<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';

  let {
    title = 'Confirm',
    message,
    confirmLabel,
    busy = false,
    destructive = false,
    onconfirm,
    oncancel,
  }: {
    title?: string;
    message: string;
    confirmLabel: string;
    busy?: boolean;
    destructive?: boolean;
    onconfirm: () => void;
    oncancel: () => void;
  } = $props();
  let root: HTMLDivElement;

  onMount(() => openFocus(root, 'button'));

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!busy) oncancel();
    } else trapTab(root, e);
  }
</script>

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="confirm-dialog-title" tabindex="-1" bind:this={root} {onkeydown}>
    <div class="dialog-head">
      <h2 id="confirm-dialog-title">{title}</h2>
    </div>
    <div class="dialog-body">
      <p>{message}</p>
    </div>
    <div class="dialog-foot">
      <button type="button" class="btn" onclick={oncancel} disabled={busy}>Cancel</button>
      <button type="button" class={destructive ? 'btn danger' : 'btn pri'} onclick={onconfirm} disabled={busy}>{confirmLabel}</button>
    </div>
  </div>
</div>

<style>
  p {
    overflow-wrap: anywhere;
  }
</style>
