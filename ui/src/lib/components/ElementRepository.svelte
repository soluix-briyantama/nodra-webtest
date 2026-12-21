<script lang="ts">
  import { onMount } from 'svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import LocatorTester from './LocatorTester.svelte';
  import { describeError } from '../ipc/errors';
  import * as ipc from '../ipc';
  import type { ElementEntryDto, ElementHealthDto, ElementUsageDto } from '../ipc';
  import { elements } from '../state/elements.svelte';

  const DEFAULT_LOCATORS = '[{"kind":"role","role":"button","name":"Sign in","exact":true}]';

  let search = $state('');
  let unstable = $state<ElementHealthDto[]>([]);
  let healthError = $state<string | null>(null);
  let editingKey = $state<string | null>(null);
  let key = $state('');
  let description = $state('');
  let locatorsJson = $state(DEFAULT_LOCATORS);
  let selectedUsage = $state<ElementUsageDto[]>([]);
  let pendingDelete = $state<{ key: string; count: number } | null>(null);
  let formError = $state<string | null>(null);

  const filtered = $derived(
    elements.items.filter(
      (e) =>
        !search.trim() ||
        e.key.toLowerCase().includes(search.trim().toLowerCase()) ||
        (e.description ?? '').toLowerCase().includes(search.trim().toLowerCase()),
    ),
  );

  onMount(() => {
    void elements.load();
    if (typeof ipc.locatorHealthList === 'function') {
      void ipc
        .locatorHealthList(50)
        .then((rows) => {
          unstable = rows;
          healthError = null;
        })
        .catch((e) => {
          healthError = describeError(ipc.normalize(e), 'Locator health');
        });
    }
  });

  function resetForm() {
    editingKey = null;
    key = '';
    description = '';
    locatorsJson = DEFAULT_LOCATORS;
    selectedUsage = [];
    formError = null;
  }

  async function selectElement(el: ElementEntryDto) {
    editingKey = el.key;
    key = el.key;
    description = el.description ?? '';
    locatorsJson = el.locatorsJson;
    formError = null;
    selectedUsage = await elements.usage(el.key);
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const trimmed = key.trim();
    if (!/^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/.test(trimmed)) {
      formError = 'Element key must be <file>.<name> (e.g. login.submit_btn).';
      return;
    }
    try {
      const parsed = JSON.parse(locatorsJson);
      if (!Array.isArray(parsed) || parsed.length === 0) {
        formError = 'Locators must be a non-empty JSON array.';
        return;
      }
    } catch {
      formError = 'Locators must be valid JSON.';
      return;
    }
    formError = null;
    await elements.save(trimmed, description.trim() || null, locatorsJson);
  }

  async function askDelete(elKey: string) {
    const u = await elements.usage(elKey);
    if (u.length > 0) {
      pendingDelete = { key: elKey, count: u.length };
    } else {
      await elements.remove(elKey);
    }
  }

  async function confirmDelete() {
    if (!pendingDelete) return;
    const target = pendingDelete.key;
    pendingDelete = null;
    await elements.remove(target);
  }
</script>

<section class="stack" aria-label="Element repository">
  <div class="row-between">
    <h2>Elements</h2>
    <input type="search" bind:value={search} placeholder="Filter elements..." aria-label="Filter elements" />
  </div>

  {#if elements.error}
    <p class="error" role="alert">{describeError(elements.error, 'Element operation')}</p>
  {/if}
  {#if healthError}
    <p class="error" role="alert">{healthError}</p>
  {/if}
  {#if formError}
    <p class="error" role="alert">{formError}</p>
  {/if}

  {#if filtered.length > 0}
    <div class="table-scroll">
      <table class="data-table" aria-label="Stored elements">
        <thead>
          <tr>
            <th>Key</th>
            <th>Status</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each filtered as el (el.key)}
            <tr>
              <td><code>{el.key}</code></td>
              <td>{el.fragile ? 'Fragile locator' : 'Stable'}</td>
              <td>
                <div class="btn-group">
                  <button type="button" class="btn sm" disabled={elements.busy} onclick={() => void selectElement(el)}>Edit</button>
                  <button type="button" class="btn sm danger" disabled={elements.busy} onclick={() => void askDelete(el.key)}>Delete</button>
                </div>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else if elements.items.length === 0}
    <div class="empty-state">No elements saved yet.</div>
  {:else}
    <div class="empty-state">No elements match your search.</div>
  {/if}

  {#if unstable.length > 0}
    <div class="stack">
      <h3>Unstable Elements</h3>
      <div class="table-scroll">
        <table class="data-table" aria-label="Unstable elements">
          <thead>
            <tr>
              <th>Element</th>
              <th>Runs</th>
              <th>Healed</th>
              <th>Failed</th>
              <th>Instability</th>
            </tr>
          </thead>
          <tbody>
            {#each unstable as row (row.elementKey)}
              <tr>
                <td><code>{row.elementKey}</code></td>
                <td class="tabular">{row.totalRuns}</td>
                <td class="tabular">{row.healedCount}</td>
                <td class="tabular">{row.failedCount}</td>
                <td class="tabular">{(row.instabilityRate * 100).toFixed(0)}%</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </div>
  {/if}

  {#if selectedUsage.length > 0}
    <div class="stack">
      <h3>Referenced in ({selectedUsage.length})</h3>
      <ul>
        {#each selectedUsage as u (`${u.testPath}:${u.stepId}`)}
          <li><code>{u.testPath}</code> step #{u.stepIndex + 1} (<code>{u.stepId}</code>)</li>
        {/each}
      </ul>
    </div>
  {/if}

  <form onsubmit={submit} class="stack">
    <h3>{editingKey ? `Edit ${editingKey}` : 'Save element'}</h3>
    <label class="field">
      <span>Element key</span>
      <input type="text" bind:value={key} placeholder="login.submit_btn" disabled={elements.busy} />
    </label>
    <label class="field">
      <span>Description</span>
      <input type="text" bind:value={description} placeholder="Optional description" disabled={elements.busy} />
    </label>
    <label class="field">
      <span>Locators (JSON array)</span>
      <textarea bind:value={locatorsJson} rows="3" disabled={elements.busy}></textarea>
    </label>
    <div class="row">
      <button type="submit" class="btn pri" disabled={elements.busy}>
        {editingKey ? 'Update element' : 'Save element'}
      </button>
      {#if editingKey}
        <button type="button" class="btn" onclick={resetForm} disabled={elements.busy}>Cancel edit</button>
      {/if}
    </div>
  </form>

  <details>
    <summary>Locator tester</summary>
    <LocatorTester />
  </details>
</section>

{#if pendingDelete}
  <ConfirmDialog
    title="Delete element"
    message={`Element ${pendingDelete.key} is used in ${pendingDelete.count} step(s). Delete anyway?`}
    confirmLabel="Delete element"
    destructive={true}
    busy={elements.busy}
    onconfirm={() => void confirmDelete()}
    oncancel={() => (pendingDelete = null)}
  />
{/if}

<style>
  input[type='search'] {
    width: 100%;
    min-width: 0;
  }
  ul {
    padding-left: var(--space-4);
    margin: 0;
  }
  code {
    overflow-wrap: anywhere;
  }
  .data-table th,
  .data-table td {
    padding: var(--space-1) var(--space-2);
  }
</style>
