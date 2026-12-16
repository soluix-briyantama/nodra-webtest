<script lang="ts">
  import { onMount } from 'svelte';
  type Item = { label: string; disabled?: boolean; run(): void };
  let { x, y, items, onclose }: { x: number; y: number; items: Item[]; onclose: () => void } = $props();
  let root: HTMLDivElement;

  const buttons = () => [...root.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]:not(:disabled)')];
  onMount(() => buttons()[0]?.focus());

  function onkeydown(e: KeyboardEvent) {
    const list = buttons();
    const i = list.indexOf(document.activeElement as HTMLButtonElement);
    let next: number | null = null;
    if (e.key === 'ArrowDown') next = (i + 1) % list.length;
    else if (e.key === 'ArrowUp') next = (i <= 0 ? list.length : i) - 1;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = list.length - 1;
    else if (e.key === 'Escape') {
      e.preventDefault();
      onclose();
      return;
    } else if (e.key === 'Tab') e.preventDefault();
    else return;
    e.preventDefault();
    if (next !== null) list[next]?.focus();
  }

  function outside(e: Event) {
    if (!root.contains(e.target as Node)) onclose();
  }
  function run(item: Item) {
    item.run();
    onclose();
  }
</script>

<svelte:window onmousedown={outside} />
<div class="ctx-menu" role="menu" aria-label="Step actions" style:left="{x}px" style:top="{y}px" bind:this={root} {onkeydown} tabindex="-1">
  {#each items as item (item.label)}
    <button type="button" role="menuitem" class="ctx-item" disabled={item.disabled ?? false} aria-disabled={item.disabled ? 'true' : undefined} onclick={() => run(item)}>{item.label}</button>
  {/each}
</div>
