<script lang="ts">
  import { PRODUCT_NAME } from '../product';
  import { onMount } from 'svelte';
  import { pickFolder } from '../ipc';
  import { describeError } from '../ipc/errors';
  import { workspace } from '../state/workspace.svelte';
  import { browsers } from '../state/browsers.svelte';
  import BrowserStatus from '../components/BrowserStatus.svelte';
  import BrandMark from '../components/BrandMark.svelte';
  import CreateWorkspaceDialog from '../components/CreateWorkspaceDialog.svelte';
  import UpdatePanel from '../components/UpdatePanel.svelte';
  import { update } from '../state/update.svelte';

  onMount(() => {
    void browsers.detect();
    void update.init();
  });

  let createPath = $state<string | null>(null);

  async function pick(): Promise<string | null> {
    workspace.error = null;
    try {
      return await pickFolder();
    } catch (e) {
      workspace.fail(e, 'Choose folder');
      return null;
    }
  }
  async function create() {
    const p = await pick();
    if (p !== null) createPath = p;
  }
  async function open() {
    const p = await pick();
    if (p !== null) await workspace.open(p);
  }
  async function openRecent(path: string) {
    if (!(await workspace.open(path))) await workspace.refreshRecent();
  }
</script>

<main>
  <div class="brand-head">
    <BrandMark size={32} />
    <h1>{PRODUCT_NAME}</h1>
  </div>
  <p>A workspace is a folder that holds your tests.</p>
  <BrowserStatus />
  <div class="row">
    <button type="button" class="btn pri" onclick={create} disabled={workspace.busy}>Create workspace</button>
    <button type="button" class="btn" onclick={open} disabled={workspace.busy}>Open workspace</button>
  </div>
  {#if workspace.error && createPath === null}<p class="error" role="alert">{describeError(workspace.error, workspace.errorOp)}</p>{/if}
  {#if workspace.recent.length}
    <h2>Recent</h2>
    <ul class="recent">
      {#each workspace.recent as r (r.path)}
        <li>
          <button type="button" class="btn" onclick={() => openRecent(r.path)} disabled={workspace.busy}>
            <strong>{r.name}</strong>
            <span class="muted">{r.path}</span>
            <span class="muted">last opened {r.lastOpenedAt}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  <UpdatePanel />
  {#if createPath !== null}
    <CreateWorkspaceDialog path={createPath} oncancel={() => {
        workspace.error = null;
        createPath = null;
      }} />
  {/if}
</main>
