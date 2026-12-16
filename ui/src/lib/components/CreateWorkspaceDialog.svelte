<script lang="ts">
  import { onMount } from 'svelte';
  import { describeError } from '../ipc/errors';
  import { workspace } from '../state/workspace.svelte';

  let { path, oncancel }: { path: string; oncancel: () => void } = $props();
  // svelte-ignore state_referenced_locally
  let name = $state(path.split(/[\\/]/).filter(Boolean).pop() ?? '');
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
    }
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
      <div class="row">
        <button type="button" class="btn" onclick={oncancel} disabled={workspace.busy}>Cancel</button>
        <button type="submit" class="btn pri" disabled={workspace.busy}>Create workspace</button>
      </div>
      <label>Workspace name <input bind:value={name} required maxlength="200" /></label>
      {#if workspace.error}<p class="error" role="alert">{describeError(workspace.error, 'Create')}</p>{/if}
    </form>
  </div>
</div>
