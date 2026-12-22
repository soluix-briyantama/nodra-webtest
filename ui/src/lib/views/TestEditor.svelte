<script lang="ts">
  import { PRODUCT_NAME } from '../product';
  import Banner from '../components/Banner.svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import { openFocus, trapTab } from '../components/dialog';
  import StepTable from '../components/StepTable.svelte';
  import { describeError } from '../ipc/errors';
  import RunPanel from '../components/RunPanel.svelte';
  import { onMount } from 'svelte';
  import * as ipc from '../ipc';
  import type { ScreenshotMode, SnippetExport, VideoMode } from '../ipc';
  import { environments } from '../state/environments.svelte';
  import { run as runState } from '../state/run.svelte';
  import { tests } from '../state/tests.svelte';
  import '../icons.css';

  let confirming = $state(false);
  let snippetModal = $state<SnippetExport | null>(null);
  let snippetDlg = $state<HTMLDivElement>();
  let snippetErr = $state<string | null>(null);
  let dataPath = $state('');
  let videoMode = $state<VideoMode>('off');
  let screenshotMode = $state<ScreenshotMode>('on-failure');
  let ffmpegState = $state<'checking' | 'ready' | 'missing' | 'unknown'>('checking');
  const ffmpegMissing = $derived(ffmpegState === 'missing' || ffmpegState === 'unknown');
  onMount(() => {
    void ipc
      .detectFfmpeg()
      .then((s) => (ffmpegState = s.available ? 'ready' : 'missing'))
      .catch(() => (ffmpegState = 'unknown'));
  });
  $effect(() => {
    if (!snippetModal || !snippetDlg) return;
    return openFocus(snippetDlg, 'button');
  });
  const path = $derived(tests.activePath);
  const doc = $derived(path ? tests.docs[path] : undefined);
  const file = $derived(path ? tests.fileOf(path) : '');
  const change = $derived(tests.externalChanges[file]);
  const stack = $derived(path ? tests.stack(path) : undefined);
  const ro = $derived(doc?.readOnly != null);
  /** Run results belong to one test; other tests show none. */
  const ran = $derived(path !== null && runState.path === path);
  const active = $derived(runState.phase === 'running' || runState.phase === 'paused');
  const locked = $derived(ro || tests.busy || active);
  const idx = $derived(doc ? doc.steps.findIndex((s) => s.id === tests.selectedId) : -1);
  const sel = $derived(doc && idx >= 0 ? doc.steps[idx] : undefined);
  const canSave = $derived(!!doc && doc.dirty && !ro && !tests.busy);

  const run = (c: Parameters<typeof tests.commit>[1]) => path && void tests.commit(path, c);
  const save = () => path && canSave && void tests.save(path);

  const phaseLabel = $derived({ idle: 'Idle', running: 'Running', paused: 'Paused', finished: 'Finished' }[runState.phase]);
  const canRun = $derived(!!doc && !ro && !active);
  const ids = () => (doc ? doc.steps.map((s) => s.id) : []);
  const go = (selection: Parameters<typeof runState.start>[1]) =>
    path &&
    canRun &&
    void runState.start(path, selection, ids(), {
      environment: environments.active || null,
      dataPath: dataPath.trim() || null,
      recordVideo: videoMode !== 'off',
      videoMode,
      screenshotMode,
    });
  const runAll = () => go({ kind: 'all' });
  const runFrom = () => sel && go({ kind: 'from', stepId: sel.id });
  const runOne = () => sel && go({ kind: 'steps', stepIds: [sel.id] });
  const ctl = (c: Parameters<typeof runState.control>[0]) => void runState.control(c);

  let runBtn = $state<HTMLButtonElement>();
  let stopBtn = $state<HTMLButtonElement>();
  let wasActive = false;
  $effect(() => {
    const a = active;
    const f = document.activeElement;
    if (a && !wasActive) stopBtn?.focus();
    else if (!a && wasActive && (!f || f === document.body || f === stopBtn)) runBtn?.focus();
    wasActive = a;
  });

  function runKey(e: KeyboardEvent): boolean {
    if (e.altKey || e.metaKey) return false;
    const k = e.key;
    const c = e.ctrlKey;
    const s = e.shiftKey;
    if (k === 'F5' && !c && !s) {
      if (runState.phase === 'paused') ctl('resume');
      else runAll();
    } else if (k === 'F5' && c && !s) runFrom();
    else if (k === 'F5' && c && s) {
      if (runState.phase === 'running') ctl('pause');
    }
    else if (k === 'F5' && s && !c) {
      if (active) ctl('stop');
    }
    else if (k === 'F10' && !c && !s) {
      if (runState.phase === 'paused') ctl('stepOver');
    }
    else if (k === 'Enter' && c && s) runOne();
    else return false;
    return true;
  }

  function onkeydown(e: KeyboardEvent) {
    const t = e.target instanceof Element ? e.target : null;
    if (doc && !ro && !e.defaultPrevented && !document.querySelector('[role=dialog]') && !t?.closest('.cell-edit') && runKey(e)) {
      e.preventDefault();
      return;
    }
    if (!e.defaultPrevented && (e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === 's' && path) {
      e.preventDefault();
      save();
    }
  }
  function reload() {
    if (!path) return;
    if (change?.conflict) confirming = true;
    else void tests.reload(path, false);
  }
  async function discard() {
    if (path) await tests.reload(path, true);
    confirming = false;
  }
  async function openSnippet(lang: 'playwright-ts' | 'selenium-py') {
    if (!path) return;
    snippetErr = null;
    try {
      snippetModal = await ipc.exportSnippet(path, lang);
    } catch (e) {
      snippetErr = ipc.normalize(e).message;
    }
  }
</script>

<svelte:window {onkeydown} />

{#if !doc || !path}
  <div class="empty-state">
    <p class="muted">Select a test, or create one.</p>
  </div>
{:else}
  <div class="editor-head">
    <div class="row-between">
      <h1>{doc.name}</h1>
      <div class="btn-group">
        <button type="button" class="btn pri" onclick={save} disabled={!canSave}>Save</button>
        <button type="button" class="btn" onclick={() => void openSnippet('playwright-ts')}>Export Playwright TS</button>
        <button type="button" class="btn" onclick={() => void openSnippet('selenium-py')}>Export Selenium Py</button>
      </div>
    </div>
    <div class="row">
      <span class="muted">Test · {doc.steps.length} steps</span>
      {#if doc.dirty}<span class="badge"><i class="ic ic-dot" aria-hidden="true"></i>Unsaved changes</span>{/if}
    </div>
  </div>
  <p role="status" class="sr-only">{tests.announcement}</p>
  {#if doc.readOnly}
    <Banner tone="warning" message={`Opened read-only: this file was saved by a newer ${PRODUCT_NAME} (schema ${doc.readOnly.foundVersion})`} />
  {/if}
  {#if change}
    <Banner
      tone="warning"
      message="File changed on disk. Reload or keep your edits"
      disabled={tests.busy}
      actions={[
        { label: 'Reload', onclick: reload },
        { label: 'Keep my edits', onclick: () => void tests.keepMine(path) },
      ]}
    />
  {/if}
  {#if tests.error}<p class="error" role="alert">{describeError(tests.error, tests.errorOp)}</p>{/if}
  {#if ran && runState.error}<p class="error" role="alert">{describeError(runState.error, 'Run')}</p>{/if}
  {#if runState.phase === 'paused' && runState.pauseReason === 'manualStep'}
    <Banner
      tone="info"
      message={runState.pausePrompt ?? 'Complete manual step in browser, then click Resume'}
      actions={[{ label: 'Resume', onclick: () => ctl('resume') }]}
    />
  {/if}
  <p role="status" class="sr-only">{runState.announcement}</p>
  {#if doc.readOnly}
    <pre class="raw">{doc.raw}</pre>
  {:else}
    <div class="toolbar run-toolbar" role="toolbar" aria-label="Run">
      <div class="run-actions">
        <span>Run: {phaseLabel}</span>
        <button type="button" class="btn pri" bind:this={runBtn} disabled={!canRun} title="Runs the steps shown here, including unsaved edits" aria-keyshortcuts="F5" onclick={runAll}>Run</button>
        <button type="button" class="btn" disabled={!canRun || !sel} aria-keyshortcuts="Control+F5" onclick={runFrom}>Run from here</button>
        <button type="button" class="btn" disabled={!canRun || !sel} aria-keyshortcuts="Control+Shift+Enter" onclick={runOne}>Run selected step</button>
        <button type="button" class="btn" disabled={runState.phase !== 'running'} aria-keyshortcuts="Control+Shift+F5" onclick={() => ctl('pause')}>Pause</button>
        <button type="button" class="btn" disabled={runState.phase !== 'paused'} aria-keyshortcuts="F5" onclick={() => ctl('resume')}>Resume</button>
        <button type="button" class="btn" disabled={runState.phase !== 'paused'} aria-keyshortcuts="F10" onclick={() => ctl('stepOver')}>Step over</button>
        <button type="button" class="btn stop" bind:this={stopBtn} disabled={!active} aria-keyshortcuts="Shift+F5" onclick={() => ctl('stop')}>Stop</button>
      </div>
      <div class="run-options">
        <input
          type="text"
          aria-label="Data file path"
          placeholder="data/rows.csv"
          bind:value={dataPath}
          disabled={active}
        />
        <label
          class="capture-select"
          title={ffmpegMissing ? 'Install ffmpeg to enable video recording' : 'Video pixels cannot be auto-masked'}
        >
          Video
          <select aria-label="Video" bind:value={videoMode} disabled={active || ffmpegMissing}>
            <option value="off">Off</option>
            <option value="on-failure">On failure</option>
            <option value="always">Always</option>
          </select>
        </label>
        <label class="capture-select">
          Screenshot
          <select aria-label="Screenshot" bind:value={screenshotMode} disabled={active}>
            <option value="on-failure">On failure</option>
            <option value="on-finish">On finish</option>
            <option value="always">Every step</option>
          </select>
        </label>
        {#if videoMode !== 'off'}<span class="muted">Note: video pixels cannot be auto-masked</span>{/if}
      </div>
    </div>
    <div class="toolbar step-toolbar" role="toolbar" aria-label="Step actions">
      <button type="button" class="btn" disabled={locked} onclick={() => run({ kind: 'addStep', after: sel?.id ?? null, action: 'click' })}>Add step</button>
      <button type="button" class="btn" disabled={locked || !sel} onclick={() => sel && run({ kind: 'duplicateStep', id: sel.id })}>Duplicate</button>
      <button type="button" class="btn" disabled={locked || !sel || idx === 0} onclick={() => sel && run({ kind: 'moveStep', id: sel.id, to: idx - 1 })}>Move up</button>
      <button type="button" class="btn" disabled={locked || !sel || idx === doc.steps.length - 1} onclick={() => sel && run({ kind: 'moveStep', id: sel.id, to: idx + 1 })}>Move down</button>
      <button type="button" class="btn" disabled={locked || !sel} onclick={() => sel && run({ kind: 'setEnabled', id: sel.id, enabled: !sel.enabled })}>{sel && !sel.enabled ? 'Enable' : 'Disable'}</button>
      <button type="button" class="btn" disabled={locked || !sel} onclick={() => sel && run({ kind: 'deleteStep', id: sel.id })}>Delete</button>
      <button type="button" class="btn spacer" disabled={locked || !stack?.canUndo} aria-label={stack?.canUndo ? `Undo: ${stack.nextUndoLabel}` : 'Undo'} onclick={() => void tests.undo(path)}>Undo</button>
      <button type="button" class="btn" disabled={locked || !stack?.canRedo} aria-label={stack?.canRedo ? `Redo: ${stack.nextRedoLabel}` : 'Redo'} onclick={() => void tests.redo(path)}>Redo</button>
    </div>
    {#key path}
      <StepTable
        steps={doc.steps}
        issues={tests.issues[path] ?? []}
        selectedId={tests.selectedId}
        readOnly={ro}
        busy={tests.busy || active}
        results={ran ? runState.results : {}}
        running={ran ? (runState.current?.stepId ?? null) : null}
        onselect={(id) => (tests.selectedId = id)}
        oncommit={(id, f, t) => tests.edit(path, id, f, t)}
        oncommand={(c) => run(c)}
        onundo={() => void tests.undo(path)}
        onredo={() => void tests.redo(path)}
        onsave={save}
      />
    {/key}
    {#if ran && runState.summary}
      <RunPanel
        summary={runState.summary}
        summaryText={runState.summaryText()}
        results={[...Object.values(runState.results), ...runState.nested]}
        selectedStepId={tests.selectedId}
        attempt={runState.attempt}
      />
    {/if}
  {/if}
  {#if snippetErr}<p class="error" role="alert">{snippetErr}</p>{/if}
  {#if snippetModal}
    <div class="backdrop">
      <div
        class="dialog wide-dialog"
        role="dialog"
        aria-modal="true"
        aria-label="Exported code snippet"
        tabindex="-1"
        bind:this={snippetDlg}
        onkeydown={(e) => {
          if (e.key === 'Escape') {
            e.preventDefault();
            snippetModal = null;
          } else if (snippetDlg) {
            trapTab(snippetDlg, e);
          }
        }}
      >
        <div class="dialog-head">
          <h2>Snippet export ({snippetModal.language}) — Lossy</h2>
        </div>
        <div class="dialog-body stack">
          <p class="muted">Lossy export: review locators, secret placeholders, and skipped steps before running.</p>
          {#if snippetModal.skippedSteps.length > 0}
            <ul>
              {#each snippetModal.skippedSteps as sk (sk.stepId)}
                <li>Skipped <code>{sk.stepId}</code> ({sk.action}): {sk.reason}</li>
              {/each}
            </ul>
          {/if}
          <pre class="raw">{snippetModal.code}</pre>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn" onclick={() => (snippetModal = null)}>Close</button>
        </div>
      </div>
    </div>
  {/if}
  {#if confirming}
    <ConfirmDialog message={`Discard your unsaved edits to ${file}?`} confirmLabel="Discard edits" onconfirm={discard} oncancel={() => (confirming = false)} />
  {/if}
{/if}

<style>
  .run-toolbar {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    background: var(--panel);
    border: 1px solid var(--border-soft);
    border-radius: var(--radius-md);
  }
  .run-actions,
  .run-options {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .run-options input[type='text'] {
    width: 100%;
    max-width: 220px;
  }
  .step-toolbar {
    padding-top: var(--space-2);
    border-top: 1px solid var(--border-soft);
  }
</style>
