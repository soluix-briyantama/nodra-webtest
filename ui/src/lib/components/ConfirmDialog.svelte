<script lang="ts">
  import { onMount } from 'svelte';
  let { message, confirmLabel, onconfirm, oncancel }: { message: string; confirmLabel: string; onconfirm: () => void; oncancel: () => void } = $props();
  let root: HTMLDivElement;

  onMount(() => {
    const trigger = document.activeElement;
    root.querySelector('button')?.focus();
    return () => {
      if (trigger instanceof HTMLElement) trigger.focus();
    };
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      oncancel();
    } else if (e.key === 'Tab') {
      const b = [...root.querySelectorAll('button')];
      const first = b[0];
      const last = b[b.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last?.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first?.focus();
      }
    }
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
