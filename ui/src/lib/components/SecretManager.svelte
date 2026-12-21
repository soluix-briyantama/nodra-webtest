<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  import { describeError } from '../ipc/errors';
  import { secrets } from '../state/secrets.svelte';

  let { oncancel }: { oncancel: () => void } = $props();
  const NAME_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;

  let root: HTMLDivElement;
  let name = $state('');
  let value = $state('');
  let validationError = $state<string | null>(null);
  let editingExisting = $state(false);

  const list = $derived(secrets.list);
  const readOnly = $derived(list?.readOnly ?? false);

  onMount(() => {
    secrets.reset();
    void secrets.load();
    return openFocus(root, 'input');
  });

  function startUpdate(existingName: string) {
    name = existingName;
    value = '';
    editingExisting = true;
    validationError = null;
  }

  function resetForm() {
    name = '';
    value = '';
    editingExisting = false;
    validationError = null;
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const trimmed = name.trim();
    if (!NAME_RE.test(trimmed)) {
      validationError = 'Secret name must start with a letter or _ and use ASCII letters, digits, or _.';
      return;
    }
    if (value.length < 4) {
      validationError = 'Secret value must be at least 4 characters.';
      return;
    }
    validationError = null;
    const ok = await secrets.set(trimmed, value);
    if (ok) {
      value = '';
      name = '';
      editingExisting = false;
    }
  }

  async function remove(secretName: string) {
    await secrets.remove(secretName, true);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!secrets.busy) oncancel();
    } else trapTab(root, e);
  }
</script>

<div class="backdrop">
  <div
    class="dialog wide-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="secrets-title"
    tabindex="-1"
    bind:this={root}
    {onkeydown}
  >
    <div class="dialog-head">
      <h2 id="secrets-title">Secrets</h2>
    </div>

    <div class="dialog-body">
      <p class="muted">
        Secret values are stored in your OS credential store and never written to workspace files.
        Reference them in steps as <code>&#123;&#123;name&#125;&#125;</code>.
      </p>

      {#if readOnly}
        <p class="banner is-info" role="status">Opened read-only: secrets cannot be edited.</p>
      {/if}
      {#if secrets.error}
        <p class="error" role="alert">{describeError(secrets.error, 'Secret operation')}</p>
      {/if}
      {#if validationError}
        <p class="error" role="alert">{validationError}</p>
      {/if}

      {#if list === null}
        <div class="loading-state" role="status">Loading secrets…</div>
      {:else if list.secrets.length > 0}
        <div class="table-scroll">
          <table class="data-table" aria-label="Workspace secrets">
            <thead>
              <tr>
                <th>Name</th>
                <th>Value</th>
                <th>Status</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {#each list.secrets as item (item.name)}
                <tr>
                  <td><code>{item.name}</code></td>
                  <td>{item.isSet ? '••••••' : '—'}</td>
                  <td>{item.isSet ? 'Set' : 'Not set'}</td>
                  <td>
                    <div class="btn-group">
                      <button
                        type="button"
                        class="btn sm"
                        disabled={secrets.busy || readOnly}
                        onclick={() => startUpdate(item.name)}
                      >
                        {item.isSet ? 'Update' : 'Set value'}
                      </button>
                      <button
                        type="button"
                        class="btn sm danger"
                        disabled={secrets.busy || readOnly}
                        onclick={() => void remove(item.name)}
                      >
                        Delete
                      </button>
                    </div>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {:else}
        <div class="empty-state">No secrets declared in this workspace yet.</div>
      {/if}

      <form onsubmit={submit} class="stack secret-form">
        <h3>{editingExisting ? `Update ${name}` : 'Add secret'}</h3>
        <label class="field">
          <span>Secret name</span>
          <input
            type="text"
            bind:value={name}
            placeholder="e.g. admin_password"
            readonly={editingExisting}
            disabled={secrets.busy || readOnly}
            autocomplete="off"
          />
        </label>
        <label class="field">
          <span>Secret value (min 4 characters)</span>
          <input
            type="password"
            bind:value={value}
            placeholder="Enter secret value"
            disabled={secrets.busy || readOnly}
            autocomplete="new-password"
          />
        </label>
        <div class="row">
          <button type="submit" class="btn pri" disabled={secrets.busy || readOnly}>
            {editingExisting ? 'Update secret' : 'Save secret'}
          </button>
          {#if editingExisting}
            <button type="button" class="btn" onclick={resetForm} disabled={secrets.busy}>
              Cancel edit
            </button>
          {/if}
        </div>
      </form>
    </div>

    <div class="dialog-foot">
      <button type="button" class="btn" onclick={oncancel} disabled={secrets.busy}>Close</button>
    </div>
  </div>
</div>

<style>
  .secret-form { padding-top: var(--space-2); border-top: 1px solid var(--border); }
</style>
