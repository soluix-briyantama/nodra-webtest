<script lang="ts">
  type Action = { label: string; onclick: () => void };
  let { tone, message, actions = [] }: { tone: 'info' | 'warning'; message: string; actions?: Action[] } = $props();
</script>

<div class="banner {tone}" role="status">
  <i aria-hidden="true">{tone === 'warning' ? '!' : 'i'}</i>
  <span>{message}</span>
  {#if actions.length}
    <span class="actions">
      {#each actions as a (a.label)}
        <button type="button" class="btn" onclick={a.onclick}>{a.label}</button>
      {/each}
    </span>
  {/if}
</div>
