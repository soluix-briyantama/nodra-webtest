<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  import { describeError } from '../ipc/errors';
  import { workspace } from '../state/workspace.svelte';

  let { path, oncancel }: { path: string; oncancel: () => void } = $props();
  // svelte-ignore state_referenced_locally
  let name = $state(path.split(/[\\/]/).filter(Boolean).pop() ?? '');
  let validationError = $state<string | null>(null);
  let root: HTMLDivElement;

  onMount(() => openFocus(root, 'input'));

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!workspace.busy) oncancel();
    } else trapTab(root, e);
  }

  function submit(e: Event) {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) {
      validationError = 'Enter a workspace name.';
      return;
    }
    validationError = null;
    void workspace.create(path, trimmed);
  }
</script>

<div class="backdrop">
  <div
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="create-workspace-title"
    tabindex="-1"
    bind:this={root}
    {onkeydown}
  >
    <div class="dialog-head">
      <h2 id="create-workspace-title">Create workspace</h2>
    </div>
    <form class="dialog-form" onsubmit={submit}>
      <div class="dialog-body">
        <p class="ws-path">Folder: <code>{path}</code></p>
        <label class="field">
          <span>Workspace name</span>
          <input bind:value={name} required maxlength="200" disabled={workspace.busy} oninput={() => (validationError = null)} />
        </label>
        {#if validationError}<p class="error" role="alert">{validationError}</p>{/if}
        {#if workspace.error}<p class="error" role="alert">{describeError(workspace.error, workspace.errorOp)}</p>{/if}
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn" onclick={oncancel} disabled={workspace.busy}>Cancel</button>
        <button type="submit" class="btn pri" disabled={workspace.busy}>{workspace.busy ? 'Creating…' : 'Create workspace'}</button>
      </div>
    </form>
  </div>
</div>

<style>
  .dialog-form { display: flex; flex-direction: column; gap: var(--space-3); min-height: 0; flex: 1; }
  .ws-path { overflow-wrap: anywhere; }
</style>
