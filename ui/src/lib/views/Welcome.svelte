<script lang="ts">
  import { pickFolder } from '../ipc';
  import { describeError } from '../ipc/errors';
  import { workspace } from '../state/workspace.svelte';
  import CreateWorkspaceDialog from '../components/CreateWorkspaceDialog.svelte';

  let createPath = $state<string | null>(null);

  async function create() {
    const p = await pickFolder();
    if (p !== null) createPath = p;
  }
  async function open() {
    const p = await pickFolder();
    if (p !== null) await workspace.open(p);
  }
  async function openRecent(path: string) {
    if (!(await workspace.open(path))) await workspace.refreshRecent();
  }
</script>

<main>
  <h1>Testlite</h1>
  <p>A workspace is a folder that holds your tests.</p>
  <div class="row">
    <button type="button" class="btn pri" onclick={create}>Create workspace</button>
    <button type="button" class="btn" onclick={open}>Open workspace</button>
  </div>
  {#if workspace.error && createPath === null}<p class="error" role="alert">{describeError(workspace.error, 'Open')}</p>{/if}
  {#if workspace.recent.length}
    <h2>Recent</h2>
    <ul class="recent">
      {#each workspace.recent as r (r.path)}
        <li>
          <button type="button" class="btn" onclick={() => openRecent(r.path)}>
            <strong>{r.name}</strong>
            <span class="muted">{r.path}</span>
            <span class="muted">last opened {r.lastOpenedAt}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if createPath !== null}
    <CreateWorkspaceDialog path={createPath} oncancel={() => (createPath = null)} />
  {/if}
</main>
