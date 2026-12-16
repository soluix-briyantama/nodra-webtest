<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  import { describeError } from '../ipc/errors';
  import { workspace } from '../state/workspace.svelte';

  let { path, oncancel }: { path: string; oncancel: () => void } = $props();
  // svelte-ignore state_referenced_locally
  let name = $state(path.split(/[\\/]/).filter(Boolean).pop() ?? '');
  let root: HTMLDivElement;

  onMount(() => openFocus(root, 'input'));

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      oncancel();
    } else trapTab(root, e);
  }
  const submit = (e: Event) => {
    e.preventDefault();
    void workspace.create(path, name);
  };
</script>

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Create workspace" tabindex="-1" bind:this={root} {onkeydown}>
    <form onsubmit={submit} class="dialog" style="border:0;padding:0;min-width:0">
      <p>Folder: <code>{path}</code></p>
      <label>Workspace name <input bind:value={name} required maxlength="200" /></label>
      {#if workspace.error}<p class="error" role="alert">{describeError(workspace.error, workspace.errorOp)}</p>{/if}
      <div class="row">
        <button type="button" class="btn" onclick={oncancel} disabled={workspace.busy}>Cancel</button>
        <button type="submit" class="btn pri" disabled={workspace.busy}>Create workspace</button>
      </div>
    </form>
  </div>
</div>
