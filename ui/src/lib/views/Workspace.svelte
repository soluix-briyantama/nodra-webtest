<script lang="ts">
  import Banner from '../components/Banner.svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import ProfileEditor from '../components/ProfileEditor.svelte';
  import { describeError } from '../ipc/errors';
  import TestEditor from './TestEditor.svelte';
  import TestList from '../components/TestList.svelte';
  import TestSettings from '../components/TestSettings.svelte';
  import { MANIFEST, workspace } from '../state/workspace.svelte';
  import '../editor.css';

  let confirming = $state(false);
  let editingProfiles = $state(false);
  const change = $derived(workspace.externalChanges[MANIFEST]);
  const info = $derived(workspace.info);

  function reload() {
    if (change?.conflict) confirming = true;
    else void workspace.reload(false);
  }
  async function discard() {
    await workspace.reload(true);
    confirming = false;
  }
</script>

{#if info}
  <div class="shell">
  <header class="row">
    <div>
      <h1 tabindex="-1" data-focus-fallback>{info.name}</h1>
      <span class="muted">{info.root}</span>
    </div>
    <button type="button" class="btn" style="margin-left:auto" onclick={() => (editingProfiles = true)} disabled={workspace.busy}>Browser profiles</button>
    <button type="button" class="btn" onclick={() => workspace.close()} disabled={workspace.busy}>Close workspace</button>
  </header>

    <div class="grid">
      <nav aria-label="Tests"><TestList /></nav>
      <main class="wide">
    {#if info.history.kind === 'unavailable'}
      <Banner tone="warning" message={`History unavailable: ${info.history.message} (${info.history.code})`} />
    {/if}
    {#if info.readOnly}
      <Banner tone="warning" message={`Opened read-only: this file was saved by a newer Testlite (schema ${info.readOnly.foundVersion})`} />
    {/if}
    {#if change}
      <Banner
        tone="warning"
        message="File changed on disk. Reload or keep your edits"
        disabled={workspace.busy}
        actions={[
          { label: 'Reload', onclick: reload },
          { label: 'Keep my edits', onclick: () => void workspace.keepMine() },
        ]}
      />
    {/if}
    {#if workspace.error}<p class="error" role="alert">{describeError(workspace.error, workspace.errorOp)}</p>{/if}
        <TestEditor />
      </main>
      <aside aria-label="Test settings"><TestSettings /></aside>
    </div>
  </div>
  {#if editingProfiles}<ProfileEditor oncancel={() => (editingProfiles = false)} />{/if}
  {#if confirming}
    <ConfirmDialog message={`Discard your unsaved edits to ${MANIFEST}?`} confirmLabel="Discard edits" onconfirm={discard} oncancel={() => (confirming = false)} />
  {/if}
{/if}
