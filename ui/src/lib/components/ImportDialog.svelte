<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  import * as ipc from '../ipc';
  import type {
    ImportCommitSummaryDto,
    ImportPreviewDto,
    ZipExportSummaryDto,
    ZipImportSummaryDto,
    ZipPreviewDto,
  } from '../ipc';
  import { tests } from '../state/tests.svelte';

  let { onclose }: { onclose: () => void } = $props();

  let root: HTMLDivElement;
  let tab = $state<'side' | 'katalon' | 'zip'>('side');
  let katalonName = $state('Imported Katalon Test');
  let payload = $state('');
  let preview = $state<ImportPreviewDto | null>(null);
  let overwrite = $state<Record<string, boolean>>({});
  let commitSummary = $state<ImportCommitSummaryDto | null>(null);

  let exportZipPath = $state('');
  let exportSummary = $state<ZipExportSummaryDto | null>(null);
  let importZipPath = $state('');
  let zipPreview = $state<ZipPreviewDto | null>(null);
  let zipOverwrite = $state<Record<string, boolean>>({});
  let zipSummary = $state<ZipImportSummaryDto | null>(null);

  let error = $state<string | null>(null);
  let busy = $state(false);

  onMount(() => openFocus(root, '[role="tab"][aria-selected="true"]'));

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!busy) onclose();
    } else trapTab(root, e);
  }

  async function runPreview() {
    error = null;
    commitSummary = null;
    busy = true;
    try {
      const res =
        tab === 'side'
          ? await ipc.importPreviewSide(payload)
          : await ipc.importPreviewKatalon(katalonName, payload);
      preview = res;
      overwrite = Object.fromEntries(res.conflicts.map((c) => [c, false]));
    } catch (e) {
      error = ipc.normalize(e).message;
    } finally {
      busy = false;
    }
  }

  async function runCommit() {
    if (!preview) return;
    error = null;
    busy = true;
    try {
      commitSummary = await ipc.importCommit(
        tab === 'side' ? 'side' : 'katalon',
        tab === 'katalon' ? katalonName : null,
        payload,
        overwrite,
      );
      await tests.refreshList();
    } catch (e) {
      error = ipc.normalize(e).message;
    } finally {
      busy = false;
    }
  }

  async function doExportZip() {
    error = null;
    exportSummary = null;
    busy = true;
    try {
      exportSummary = await ipc.workspaceExportZip(exportZipPath.trim());
    } catch (e) {
      error = ipc.normalize(e).message;
    } finally {
      busy = false;
    }
  }

  async function doPreviewZip() {
    error = null;
    zipSummary = null;
    busy = true;
    try {
      const res = await ipc.workspacePreviewZip(importZipPath.trim());
      zipPreview = res;
      zipOverwrite = Object.fromEntries(res.conflicts.map((c) => [c, false]));
    } catch (e) {
      error = ipc.normalize(e).message;
    } finally {
      busy = false;
    }
  }

  async function doImportZip() {
    error = null;
    busy = true;
    try {
      zipSummary = await ipc.workspaceImportZip(importZipPath.trim(), zipOverwrite);
      await tests.refreshList();
    } catch (e) {
      error = ipc.normalize(e).message;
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
    aria-labelledby="import-dialog-title"
    tabindex="-1"
    bind:this={root}
    {onkeydown}
  >
    <div class="dialog-head">
      <h2 id="import-dialog-title">Import &amp; Export</h2>
      <div role="tablist" aria-label="Import and export mode">
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'side'}
          disabled={busy}
          onclick={() => { tab = 'side'; preview = null; error = null; }}
        >
          Selenium IDE (.side)
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'katalon'}
          disabled={busy}
          onclick={() => { tab = 'katalon'; preview = null; error = null; }}
        >
          Katalon (Best-effort)
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'zip'}
          disabled={busy}
          onclick={() => { tab = 'zip'; error = null; }}
        >
          Workspace Zip
        </button>
      </div>
    </div>

    <div class="dialog-body">
      {#if error}<p class="error" role="alert">{error}</p>{/if}

      {#if tab === 'side' || tab === 'katalon'}
        {#if tab === 'katalon'}
          <label class="field">
            <span>Test name</span>
            <input type="text" bind:value={katalonName} disabled={busy} />
          </label>
        {/if}
        <label class="field">
          <span>{tab === 'side' ? 'Paste .side JSON' : 'Paste Katalon Groovy script'}</span>
          <textarea rows="6" bind:value={payload} disabled={busy}></textarea>
        </label>
        <div class="row">
          <button type="button" class="btn pri" disabled={busy || !payload.trim()} onclick={runPreview}>
            {busy ? 'Working…' : 'Preview import'}
          </button>
          {#if preview}
            <button type="button" class="btn pri" disabled={busy || preview.tests.length === 0} onclick={runCommit}>
              Import ({preview.tests.length} test{preview.tests.length === 1 ? '' : 's'})
            </button>
          {/if}
        </div>

        {#if preview}
          <div class="stack">
            <h3>Mapped Tests ({preview.tests.length})</h3>
            {#if preview.tests.length === 0}
              <div class="empty-state">No mappable tests found in this input.</div>
            {:else}
              <ul>
                {#each preview.tests as t (t.relPath)}
                  <li><code>{t.relPath}</code> — {t.name} ({t.stepCount} steps)</li>
                {/each}
              </ul>
            {/if}
            {#if preview.warnings.length > 0}
              <h3>Warnings</h3>
              <ul>
                {#each preview.warnings as w, i (i)}<li>{w}</li>{/each}
              </ul>
            {/if}
            {#if preview.unmapped.length > 0}
              <h3>Unmapped Commands ({preview.unmapped.length})</h3>
              <div class="table-scroll">
                <table class="data-table">
                  <thead><tr><th>Test</th><th>Command</th><th>Target</th><th>Reason</th></tr></thead>
                  <tbody>
                    {#each preview.unmapped as u, i (i)}
                      <tr>
                        <td>{u.testName}</td>
                        <td><code>{u.command}</code></td>
                        <td><code>{u.target}</code></td>
                        <td>{u.reason}</td>
                      </tr>
                    {/each}
                  </tbody>
                </table>
              </div>
            {/if}
            {#if preview.conflicts.length > 0}
              <h3>Conflicting Files (check to overwrite)</h3>
              {#each preview.conflicts as c (c)}
                <label>
                  <input type="checkbox" bind:checked={overwrite[c]} disabled={busy} />
                  <code>{c}</code>
                </label>
              {/each}
            {/if}
          </div>
        {/if}
        {#if commitSummary}
          <p role="status">
            Written: {commitSummary.writtenTests.length} tests; skipped: {commitSummary.skipped.length}.
          </p>
        {/if}
      {:else}
        <div class="stack">
          <h3>Export Workspace (.zip)</h3>
          <p class="muted">Excludes <code>.testlite/</code> history, artifacts, and secret values.</p>
          <div class="zip-row">
            <label class="field zip-field">
              <span>Export zip path</span>
              <input
                type="text"
                placeholder="Absolute path e.g. C:\exports\workspace.zip"
                bind:value={exportZipPath}
                disabled={busy}
              />
            </label>
            <button type="button" class="btn pri" disabled={busy || !exportZipPath.trim()} onclick={doExportZip}>
              Export Zip
            </button>
          </div>
          {#if exportSummary}
            <p role="status">Exported {exportSummary.fileCount} files to <code>{exportSummary.outPath}</code>.</p>
          {/if}

          <h3>Import Workspace (.zip)</h3>
          <div class="zip-row">
            <label class="field zip-field">
              <span>Import zip path</span>
              <input
                type="text"
                placeholder="Absolute path to .zip"
                bind:value={importZipPath}
                disabled={busy}
              />
            </label>
            <div class="btn-group">
              <button type="button" class="btn" disabled={busy || !importZipPath.trim()} onclick={doPreviewZip}>
                Preview Zip
              </button>
              {#if zipPreview}
                <button type="button" class="btn pri" disabled={busy} onclick={doImportZip}>
                  Import Zip
                </button>
              {/if}
            </div>
          </div>
          {#if zipPreview}
            <p>Archive contains {zipPreview.files.length} files.</p>
            {#if zipPreview.conflicts.length > 0}
              <h4>Conflicting Files (check to overwrite)</h4>
              {#each zipPreview.conflicts as c (c)}
                <label>
                  <input type="checkbox" bind:checked={zipOverwrite[c]} disabled={busy} />
                  <code>{c}</code>
                </label>
              {/each}
            {/if}
          {/if}
          {#if zipSummary}
            <p role="status">Written: {zipSummary.written.length}; skipped: {zipSummary.skipped.length}.</p>
          {/if}
        </div>
      {/if}
    </div>

    <div class="dialog-foot">
      <button type="button" class="btn" onclick={onclose} disabled={busy}>Close</button>
    </div>
  </div>
</div>

<style>
  .zip-row { display: flex; gap: var(--space-2); align-items: flex-end; flex-wrap: wrap; }
  .zip-field { flex: 1; min-width: 220px; }
  .dialog-body code { overflow-wrap: anywhere; }
</style>
