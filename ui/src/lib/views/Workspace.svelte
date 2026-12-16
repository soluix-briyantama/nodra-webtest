<script lang="ts">
  import Banner from '../components/Banner.svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import { describeError } from '../ipc/errors';
  import { MANIFEST, workspace } from '../state/workspace.svelte';

  let confirming = $state(false);
  const info = $derived(workspace.info);

  function reload() {
    if (workspace.externalChange?.conflict) confirming = true;
    else void workspace.reload(false);
  }
  async function discard() {
    confirming = false;
    await workspace.reload(true);
  }
</script>

{#if info}
  <main>
    <header class="row">
      <div>
        <h1>{info.name}</h1>
        <span class="muted">{info.root}</span>
      </div>
      <button type="button" class="btn" style="margin-left:auto" onclick={() => workspace.close()}>Close workspace</button>
    </header>
    {#if info.history.kind === 'unavailable'}
      <Banner tone="warning" message={`History unavailable: ${info.history.message} (${info.history.code})`} />
    {/if}
    {#if info.readOnly}
      <Banner tone="warning" message={`Opened read-only: this file was saved by a newer Testlite (schema ${info.readOnly.foundVersion})`} />
    {/if}
    {#if workspace.externalChange}
      <Banner
        tone="warning"
        message="File changed on disk. Reload or keep your edits"
        actions={[
          { label: 'Reload', onclick: reload },
          { label: 'Keep my edits', onclick: () => void workspace.keepMine() },
        ]}
      />
    {/if}
    {#if workspace.error}<p class="error" role="alert">{describeError(workspace.error, 'Workspace')}</p>{/if}
  </main>
  {#if confirming}
    <ConfirmDialog message={`Discard your unsaved edits to ${MANIFEST}?`} confirmLabel="Discard edits" onconfirm={discard} oncancel={() => (confirming = false)} />
  {/if}
{/if}
