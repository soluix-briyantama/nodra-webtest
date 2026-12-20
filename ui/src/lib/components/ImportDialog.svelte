<script lang="ts">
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

<div class="modal-backdrop" role="dialog" aria-modal="true" aria-label="Import and export">
  <div class="modal stack">
    <div class="row" style="justify-content:space-between">
      <h2>Import &amp; Export</h2>
      <button type="button" class="btn" onclick={onclose}>Close</button>
    </div>

    <div class="row" role="tablist">
      <button type="button" role="tab" class="btn" aria-selected={tab === 'side'} onclick={() => { tab = 'side'; preview = null; error = null; }}>
        Selenium IDE (.side)
      </button>
      <button type="button" role="tab" class="btn" aria-selected={tab === 'katalon'} onclick={() => { tab = 'katalon'; preview = null; error = null; }}>
        Katalon (Best-effort)
      </button>
      <button type="button" role="tab" class="btn" aria-selected={tab === 'zip'} onclick={() => { tab = 'zip'; error = null; }}>
        Workspace Zip
      </button>
    </div>

    {#if error}<p class="error" role="alert">{error}</p>{/if}

    {#if tab === 'side' || tab === 'katalon'}
      {#if tab === 'katalon'}
        <label>
          Test name
          <input type="text" bind:value={katalonName} />
        </label>
      {/if}
      <label>
        {tab === 'side' ? 'Paste .side JSON' : 'Paste Katalon Groovy script'}
        <textarea rows="6" bind:value={payload}></textarea>
      </label>
      <div class="row">
        <button type="button" class="btn pri" disabled={busy || !payload.trim()} onclick={runPreview}>
          Preview import
        </button>
        {#if preview}
          <button type="button" class="btn pri" disabled={busy} onclick={runCommit}>
            Import ({preview.tests.length} test{preview.tests.length === 1 ? '' : 's'})
          </button>
        {/if}
      </div>

      {#if preview}
        <div class="stack">
          <h3>Mapped Tests ({preview.tests.length})</h3>
          <ul>
            {#each preview.tests as t (t.relPath)}
              <li><code>{t.relPath}</code> — {t.name} ({t.stepCount} steps)</li>
            {/each}
          </ul>
          {#if preview.warnings.length > 0}
            <h3>Warnings</h3>
            <ul>
              {#each preview.warnings as w, i (i)}<li>{w}</li>{/each}
            </ul>
          {/if}
          {#if preview.unmapped.length > 0}
            <h3>Unmapped Commands ({preview.unmapped.length})</h3>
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
          {/if}
          {#if preview.conflicts.length > 0}
            <h3>Conflicting Files (check to overwrite)</h3>
            {#each preview.conflicts as c (c)}
              <label class="row">
                <input type="checkbox" bind:checked={overwrite[c]} />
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
        <div class="row">
          <input type="text" placeholder="Absolute path e.g. C:\exports\workspace.zip" bind:value={exportZipPath} />
          <button type="button" class="btn pri" disabled={busy || !exportZipPath.trim()} onclick={doExportZip}>
            Export Zip
          </button>
        </div>
        {#if exportSummary}
          <p role="status">Exported {exportSummary.fileCount} files to <code>{exportSummary.outPath}</code>.</p>
        {/if}

        <h3>Import Workspace (.zip)</h3>
        <div class="row">
          <input type="text" placeholder="Absolute path to .zip" bind:value={importZipPath} />
          <button type="button" class="btn" disabled={busy || !importZipPath.trim()} onclick={doPreviewZip}>
            Preview Zip
          </button>
          {#if zipPreview}
            <button type="button" class="btn pri" disabled={busy} onclick={doImportZip}>
              Import Zip
            </button>
          {/if}
        </div>
        {#if zipPreview}
          <p>Archive contains {zipPreview.files.length} files.</p>
          {#if zipPreview.conflicts.length > 0}
            <h4>Conflicting Files (check to overwrite)</h4>
            {#each zipPreview.conflicts as c (c)}
              <label class="row">
                <input type="checkbox" bind:checked={zipOverwrite[c]} />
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
</div>

<style>
  .modal-backdrop { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.45); display: grid; place-items: center; z-index: 40; }
  .modal { background: var(--bg, #fff); color: var(--fg, #111); padding: var(--space-3, 1rem); border-radius: 8px; width: min(760px, 92vw); max-height: 86vh; overflow: auto; }
  textarea, input[type='text'] { width: 100%; }
</style>
