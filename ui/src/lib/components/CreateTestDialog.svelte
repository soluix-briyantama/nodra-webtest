<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  import { describeError } from '../ipc/errors';
  import { tests } from '../state/tests.svelte';

  let { oncancel }: { oncancel: () => void } = $props();
  let name = $state('');
  let validationError = $state<string | null>(null);
  let root: HTMLDivElement;

  onMount(() => openFocus(root, 'input'));

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!tests.busy) oncancel();
    } else trapTab(root, e);
  }

  async function submit(e: Event) {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) {
      validationError = 'Enter a test name.';
      return;
    }
    validationError = null;
    if (await tests.create(trimmed)) oncancel();
  }
</script>

<div class="backdrop">
  <div
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="create-test-title"
    tabindex="-1"
    bind:this={root}
    {onkeydown}
  >
    <div class="dialog-head">
      <h2 id="create-test-title">Create test</h2>
    </div>
    <form class="dialog-form" onsubmit={submit}>
      <div class="dialog-body">
        <label class="field">
          <span>Name</span>
          <input bind:value={name} required maxlength="200" disabled={tests.busy} oninput={() => (validationError = null)} />
        </label>
        {#if validationError}<p class="error" role="alert">{validationError}</p>{/if}
        {#if tests.error}<p class="error" role="alert">{describeError(tests.error, 'Create')}</p>{/if}
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn" onclick={oncancel} disabled={tests.busy}>Cancel</button>
        <button type="submit" class="btn pri" disabled={tests.busy}>{tests.busy ? 'Creating…' : 'Create test'}</button>
      </div>
    </form>
  </div>
</div>

<style>
  .dialog-form { display: flex; flex-direction: column; gap: var(--space-3); min-height: 0; flex: 1; }
</style>
