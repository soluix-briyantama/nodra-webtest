<script lang="ts">
  import { onMount } from 'svelte';
  type Item = { label: string; disabled?: boolean; run(): void };
  let {
    x,
    y,
    items,
    onclose,
    ariaLabel = 'Step actions',
  }: { x: number; y: number; items: Item[]; onclose: () => void; ariaLabel?: string } = $props();
  let root: HTMLDivElement;
  let left = $state(0);
  let top = $state(0);

  const PAD = 8;
  function clamp() {
    if (!root) {
      left = Math.max(PAD, x);
      top = Math.max(PAD, y);
      return;
    }
    const rect = root.getBoundingClientRect();
    const maxX = Math.max(PAD, window.innerWidth - rect.width - PAD);
    const maxY = Math.max(PAD, window.innerHeight - rect.height - PAD);
    left = Math.max(PAD, Math.min(x, maxX));
    top = Math.max(PAD, Math.min(y, maxY));
  }

  const buttons = () => [...root.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]:not(:disabled)')];

  onMount(() => {
    clamp();
    buttons()[0]?.focus();
    const onScroll = () => onclose();
    window.addEventListener('scroll', onScroll, true);
    return () => window.removeEventListener('scroll', onScroll, true);
  });

  $effect(() => {
    void x;
    void y;
    void items.length;
    clamp();
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      onclose();
      return;
    }
    const list = buttons();
    if (list.length === 0) return;
    const i = list.indexOf(document.activeElement as HTMLButtonElement);
    let next: number;
    if (e.key === 'ArrowDown') next = (i + 1) % list.length;
    else if (e.key === 'ArrowUp') next = (i <= 0 ? list.length : i) - 1;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = list.length - 1;
    else return;
    e.preventDefault();
    list[next]?.focus();
  }

  function outside(e: Event) {
    if (!root?.contains(e.target as Node)) onclose();
  }
  function run(item: Item) {
    item.run();
    onclose();
  }
</script>

<svelte:window onmousedown={outside} ontouchstart={outside} onresize={onclose} />
<div
  class="ctx-menu"
  role="menu"
  aria-label={ariaLabel}
  style:left="{left}px"
  style:top="{top}px"
  bind:this={root}
  {onkeydown}
  tabindex="-1"
>
  {#each items as item (item.label)}
    <button type="button" role="menuitem" class="ctx-item" disabled={item.disabled ?? false} aria-disabled={item.disabled ? 'true' : undefined} onclick={() => run(item)}>{item.label}</button>
  {/each}
</div>
