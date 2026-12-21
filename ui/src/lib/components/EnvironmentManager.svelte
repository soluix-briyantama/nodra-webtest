<script lang="ts">
  import { onMount } from 'svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import { openFocus, trapTab } from './dialog';
  import { environments } from '../state/environments.svelte';
  import { describeError } from '../ipc/errors';

  let { oncancel }: { oncancel: () => void } = $props();

  let root: HTMLDivElement;
  let name = $state('');
  let baseUrl = $state('');
  let varsText = $state('');
  let secretsText = $state('');
  let maxLogins = $state('');
  let windowSeconds = $state('60');
  let editingName = $state<string | null>(null);
  let pendingDelete = $state<string | null>(null);
  let validationError = $state<string | null>(null);
  let busy = $state(false);

  onMount(() => {
    void environments.refresh();
    return openFocus(root, 'input');
  });

  function onkeydown(e: KeyboardEvent) {
    if (pendingDelete) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!busy) oncancel();
    } else trapTab(root, e);
  }

  function resetForm() {
    name = '';
    baseUrl = '';
    varsText = '';
    secretsText = '';
    maxLogins = '';
    windowSeconds = '60';
    editingName = null;
    validationError = null;
  }

  function editItem(env: (typeof environments.items)[number]) {
    editingName = env.name;
    name = env.name;
    baseUrl = env.baseUrl ?? '';
    varsText = Object.entries(env.variables)
      .map(([k, v]) => `${k}=${v}`)
      .join('\n');
    secretsText = env.secrets.join(', ');
    maxLogins = env.loginRateLimit ? String(env.loginRateLimit.maxLogins) : '';
    windowSeconds = env.loginRateLimit ? String(env.loginRateLimit.windowSeconds) : '60';
    validationError = null;
  }

  function isValidHttpUrl(raw: string): boolean {
    try {
      const parsed = new URL(raw);
      return parsed.protocol === 'http:' || parsed.protocol === 'https:';
    } catch {
      return false;
    }
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    const trimmedName = name.trim();
    if (!trimmedName) {
      validationError = 'Enter an environment name.';
      return;
    }
    const trimmedUrl = baseUrl.trim();
    if (trimmedUrl && !isValidHttpUrl(trimmedUrl)) {
      validationError = 'Base URL must be a valid http:// or https:// URL.';
      return;
    }
    const rawMax = maxLogins.trim();
    const rawWin = windowSeconds.trim();
    let loginRateLimit: { maxLogins: number; windowSeconds: number } | null = null;
    if (rawMax) {
      const maxL = Number(rawMax);
      const winS = rawWin ? Number(rawWin) : 60;
      if (!Number.isInteger(maxL) || maxL < 1) {
        validationError = 'Login rate limit must be a positive whole number.';
        return;
      }
      if (!Number.isInteger(winS) || winS < 1) {
        validationError = 'Rate limit window must be a positive whole number of seconds.';
        return;
      }
      loginRateLimit = { maxLogins: maxL, windowSeconds: winS };
    }
    validationError = null;
    const variables: Record<string, string> = {};
    for (const line of varsText.split('\n')) {
      const trimmed = line.trim();
      if (!trimmed) continue;
      const eq = trimmed.indexOf('=');
      if (eq > 0) {
        variables[trimmed.slice(0, eq).trim()] = trimmed.slice(eq + 1).trim();
      }
    }
    const secrets = secretsText
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);

    busy = true;
    try {
      const ok = await environments.save({
        name: trimmedName,
        baseUrl: trimmedUrl || null,
        variables,
        secrets,
        loginRateLimit,
      });
      if (ok) resetForm();
    } finally {
      busy = false;
    }
  }

  async function confirmDelete() {
    if (!pendingDelete) return;
    const target = pendingDelete;
    pendingDelete = null;
    busy = true;
    try {
      await environments.remove(target);
      if (editingName === target) resetForm();
    } finally {
      busy = false;
    }
  }
</script>

<div class="backdrop">
  <div
    class="dialog wide-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="environments-title"
    tabindex="-1"
    bind:this={root}
    {onkeydown}
  >
    <div class="dialog-head">
      <h2 id="environments-title">Environments</h2>
    </div>

    <div class="dialog-body">
      {#if environments.error}
        <p class="error" role="alert">{describeError(environments.error, 'Environment')}</p>
      {/if}
      {#if validationError}
        <p class="error" role="alert">{validationError}</p>
      {/if}

      {#if environments.loading && environments.items.length === 0}
        <div class="loading-state" role="status">Loading environments…</div>
      {:else if environments.items.length === 0}
        <div class="empty-state">No environments configured yet.</div>
      {:else}
        <ul class="env-list">
          {#each environments.items as env (env.name)}
            <li class="row-between env-item">
              <div class="env-meta">
                <strong>{env.name}</strong>
                {#if env.baseUrl}<span class="muted mono">{env.baseUrl}</span>{/if}
              </div>
              <div class="btn-group">
                <button type="button" class="btn sm" disabled={busy} onclick={() => editItem(env)}>Edit</button>
                <button type="button" class="btn sm danger" disabled={busy} onclick={() => (pendingDelete = env.name)}>Delete</button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}

      <form onsubmit={save} class="stack">
        <h3>{editingName ? `Edit ${editingName}` : 'Add environment'}</h3>
        <label class="field">
          <span>Name</span>
          <input type="text" bind:value={name} placeholder="staging" required disabled={busy} />
        </label>
        <label class="field">
          <span>Base URL</span>
          <input type="text" bind:value={baseUrl} placeholder="https://example.com" disabled={busy} />
        </label>
        <label class="field">
          <span>Variables (one key=value per line)</span>
          <textarea rows="3" bind:value={varsText} disabled={busy}></textarea>
        </label>
        <label class="field">
          <span>Declared secret names (comma-separated)</span>
          <input type="text" bind:value={secretsText} placeholder="admin_password, api_key" disabled={busy} />
        </label>
        <div class="rate-row">
          <label class="field">
            <span>Login rate limit (max)</span>
            <input type="number" min="1" bind:value={maxLogins} placeholder="10" disabled={busy} />
          </label>
          <label class="field">
            <span>Window (sec)</span>
            <input type="number" min="1" bind:value={windowSeconds} placeholder="60" disabled={busy} />
          </label>
        </div>
        <div class="row">
          <button type="submit" class="btn pri" disabled={busy}>
            {busy ? 'Saving…' : editingName ? 'Update environment' : 'Save environment'}
          </button>
          {#if editingName}
            <button type="button" class="btn" onclick={resetForm} disabled={busy}>Cancel edit</button>
          {/if}
        </div>
      </form>
    </div>

    <div class="dialog-foot">
      <button type="button" class="btn" onclick={oncancel} disabled={busy}>Close</button>
    </div>
  </div>
</div>

{#if pendingDelete}
  <ConfirmDialog
    title="Delete environment"
    message={`Delete environment "${pendingDelete}"?`}
    confirmLabel="Delete environment"
    destructive={true}
    {busy}
    onconfirm={() => void confirmDelete()}
    oncancel={() => (pendingDelete = null)}
  />
{/if}

<style>
  .env-list { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: minmax(0, 1fr); min-width: 0; gap: var(--space-2); }
  .env-item {
    padding: var(--space-2) var(--space-3);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  .env-meta { display: grid; gap: 2px; min-width: 0; overflow-wrap: anywhere; }
  .rate-row { display: grid; grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); gap: var(--space-3); }
</style>
