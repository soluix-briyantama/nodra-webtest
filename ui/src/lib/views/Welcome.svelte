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
  import { theme } from '../theme.svelte';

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

<header class="topbar welcome-bar">
  <button
    type="button"
    class="btn icon"
    aria-label={theme.current === 'dark' ? 'Switch to light theme' : 'Switch to dark theme'}
    title={theme.current === 'dark' ? 'Switch to light theme' : 'Switch to dark theme'}
    onclick={() => theme.toggle()}
  ><i class="ic {theme.current === 'dark' ? 'ic-sun' : 'ic-moon'}" aria-hidden="true"></i></button>
</header>

<main class="welcome-main">
  <div class="welcome-hero">
    <div class="brand-head">
      <BrandMark size={32} />
      <h1>{PRODUCT_NAME}</h1>
    </div>
    <p class="muted">A workspace is a folder that holds your tests.</p>
  </div>
  <div class="row">
    <button type="button" class="btn pri" onclick={create} disabled={workspace.busy}>Create workspace</button>
    <button type="button" class="btn" onclick={open} disabled={workspace.busy}>Open workspace</button>
  </div>
  {#if workspace.busy}<p class="meta" role="status">Working…</p>{/if}
  {#if workspace.error && createPath === null}<p class="error" role="alert">{describeError(workspace.error, workspace.errorOp)}</p>{/if}
  <BrowserStatus />
  <section class="card" aria-label="Recent workspaces">
    <h2>Recent</h2>
    {#if workspace.recent.length}
      <ul class="recent">
        {#each workspace.recent as r (r.path)}
          <li>
            <button type="button" class="btn" onclick={() => openRecent(r.path)} disabled={workspace.busy}>
              <strong>{r.name}</strong>
              <span class="mono muted recent-path">{r.path}</span>
              <span class="meta tabular">last opened {r.lastOpenedAt}</span>
            </button>
          </li>
        {/each}
      </ul>
    {:else}
      <div class="empty-state">
        <p>No recent workspaces yet.</p>
        <p class="meta">Create a workspace or open an existing folder to get started.</p>
      </div>
    {/if}
  </section>
  <UpdatePanel />
  {#if createPath !== null}
    <CreateWorkspaceDialog path={createPath} oncancel={() => {
        workspace.error = null;
        createPath = null;
      }} />
  {/if}
</main>

<style>
  .welcome-bar {
    max-width: 760px;
    margin: 0 auto;
    padding: var(--space-3) var(--space-4) 0;
    border-bottom: 0;
    min-height: auto;
    justify-content: flex-end;
  }
  .welcome-main {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-4);
    padding-top: var(--space-3);
  }
  .welcome-hero {
    display: grid;
    gap: var(--space-2);
  }
  .recent-path {
    overflow-wrap: anywhere;
  }
</style>
