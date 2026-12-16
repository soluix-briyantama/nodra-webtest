<script lang="ts">
  import CreateTestDialog from './CreateTestDialog.svelte';
  import '../icons.css';
  import '../table.css';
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
  <h2>Tests <span class="muted">({tests.list.length})</span></h2>
  <button type="button" class="btn pri" onclick={() => (creating = true)} disabled={tests.busy}>New test</button>
</div>
{#if tests.list.length === 0}
  <p class="muted">No tests yet. Record one or build steps by hand.</p>
{:else}
  <ul class="test-list">
    {#each tests.list as t (t.path)}
      <li>
        <button type="button" class="btn" aria-current={tests.activePath === t.path ? 'page' : undefined} onclick={() => void tests.open(t.path)} disabled={tests.busy}>
          {t.name}{#if tests.docs[t.path]?.dirty}<i class="ic ic-dot" aria-hidden="true"></i><span class="sr-only">unsaved changes</span>{/if}
        </button>
      </li>
    {/each}
  </ul>
{/if}
{#if creating}<CreateTestDialog oncancel={() => (creating = false)} />{/if}
