<script lang="ts">
  import CreateTestDialog from './CreateTestDialog.svelte';
  import { tests } from '../state/tests.svelte';

  let creating = $state(false);

  function onkeydown(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'n' && !creating && !tests.busy && !document.querySelector('[aria-modal="true"], [role="dialog"], [role="menu"]')) {
      e.preventDefault();
      creating = true;
    }
  }
</script>

<svelte:window {onkeydown} />

<div class="list-head">
  <h2>Tests <span class="badge tabular">{tests.list.length}</span></h2>
  <button type="button" class="btn pri sm" onclick={() => (creating = true)} disabled={tests.busy}>New test</button>
</div>
{#if tests.list.length === 0}
  <div class="empty-state test-empty">
    <p>No tests yet. Record one or build steps by hand.</p>
  </div>
{:else}
  <ul class="test-list">
    {#each tests.list as t (t.path)}
      <li>
        <button
          type="button"
          class="btn test-item"
          aria-current={tests.activePath === t.path ? 'page' : undefined}
          title={t.name}
          onclick={() => void tests.open(t.path)}
          disabled={tests.busy}
        >
          <span class="test-name">{t.name}</span>{#if tests.docs[t.path]?.dirty}<i class="ic ic-dot dirty-dot" aria-hidden="true"></i><span class="sr-only">unsaved changes</span>{/if}
        </button>
      </li>
    {/each}
  </ul>
{/if}
{#if creating}<CreateTestDialog oncancel={() => (creating = false)} />{/if}

<style>
  .list-head h2 {
    min-width: 0;
  }
  .test-item {
    gap: var(--space-2);
  }
  .test-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dirty-dot {
    color: var(--warn);
    flex: none;
    margin-inline-end: 0;
  }
  .test-empty {
    padding: var(--space-4) var(--space-3);
    font-size: var(--text-xs);
  }
</style>
