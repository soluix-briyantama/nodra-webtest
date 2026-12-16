<script lang="ts">
  import Banner from '../components/Banner.svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import StepTable from '../components/StepTable.svelte';
  import { describeError } from '../ipc/errors';
  import { tests } from '../state/tests.svelte';
  import '../icons.css';

  let confirming = $state(false);
  const path = $derived(tests.activePath);
  const doc = $derived(path ? tests.docs[path] : undefined);
  const file = $derived(path ? tests.fileOf(path) : '');
  const change = $derived(tests.externalChanges[file]);
  const stack = $derived(path ? tests.stack(path) : undefined);
  const ro = $derived(doc?.readOnly != null);
  const locked = $derived(ro || tests.busy);
  const idx = $derived(doc ? doc.steps.findIndex((s) => s.id === tests.selectedId) : -1);
  const sel = $derived(doc && idx >= 0 ? doc.steps[idx] : undefined);
  const canSave = $derived(!!doc && doc.dirty && !ro && !tests.busy);

  const run = (c: Parameters<typeof tests.commit>[1]) => path && void tests.commit(path, c);
  const save = () => path && canSave && void tests.save(path);

  function onkeydown(e: KeyboardEvent) {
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
</script>

<svelte:window {onkeydown} />

{#if !doc || !path}
  <p class="muted">Select a test, or create one.</p>
{:else}
  <div class="editor-head">
    <div class="row">
      <h1>{doc.name}</h1>
      <button type="button" class="btn pri" onclick={save} disabled={!canSave}>Save</button>
    </div>
    <span class="muted">Test · {doc.steps.length} steps</span>
    {#if doc.dirty}<span><i class="ic ic-dot" aria-hidden="true"></i>Unsaved changes</span>{/if}
  </div>
  <p role="status" class="sr-only">{tests.announcement}</p>
  {#if doc.readOnly}
    <Banner tone="warning" message={`Opened read-only: this file was saved by a newer Testlite (schema ${doc.readOnly.foundVersion})`} />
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
  {#if doc.readOnly}
    <pre class="raw">{doc.raw}</pre>
  {:else}
    <div class="toolbar" role="toolbar" aria-label="Step actions">
      <button type="button" class="btn" disabled={locked} onclick={() => run({ kind: 'addStep', after: sel?.id ?? null, action: 'click' })}>Add step</button>
      <button type="button" class="btn" disabled={locked || !sel} onclick={() => sel && run({ kind: 'duplicateStep', id: sel.id })}>Duplicate</button>
      <button type="button" class="btn" disabled={locked || !sel || idx === 0} onclick={() => sel && run({ kind: 'moveStep', id: sel.id, to: idx - 1 })}>Move up</button>
      <button type="button" class="btn" disabled={locked || !sel || idx === doc.steps.length - 1} onclick={() => sel && run({ kind: 'moveStep', id: sel.id, to: idx + 1 })}>Move down</button>
      <button type="button" class="btn" disabled={locked || !sel} onclick={() => sel && run({ kind: 'setEnabled', id: sel.id, enabled: !sel.enabled })}>{sel && !sel.enabled ? 'Enable' : 'Disable'}</button>
      <button type="button" class="btn" disabled={locked || !sel} onclick={() => sel && run({ kind: 'deleteStep', id: sel.id })}>Delete</button>
      <button type="button" class="btn spacer" disabled={locked || !stack?.canUndo} aria-label={stack?.canUndo ? `Undo: ${stack.nextUndoLabel}` : 'Undo'} onclick={() => void tests.undo(path)}>Undo</button>
      <button type="button" class="btn" disabled={locked || !stack?.canRedo} aria-label={stack?.canRedo ? `Redo: ${stack.nextRedoLabel}` : 'Redo'} onclick={() => void tests.redo(path)}>Redo</button>
    </div>
    {#if doc.steps.length === 0}
      <p class="muted">This test has no steps.</p>
      <div><button type="button" class="btn" disabled={locked} onclick={() => run({ kind: 'addStep', after: null, action: 'click' })}>Add step</button></div>
    {/if}
    <StepTable
      steps={doc.steps}
      issues={tests.issues[path] ?? []}
      selectedId={tests.selectedId}
      readOnly={ro}
      busy={tests.busy}
      onselect={(id) => (tests.selectedId = id)}
      oncommit={(id, f, t) => tests.edit(path, id, f, t)}
      oncommand={(c) => run(c)}
      onundo={() => void tests.undo(path)}
      onredo={() => void tests.redo(path)}
      onsave={save}
    />
  {/if}
  {#if confirming}
    <ConfirmDialog message={`Discard your unsaved edits to ${file}?`} confirmLabel="Discard edits" onconfirm={discard} oncancel={() => (confirming = false)} />
  {/if}
{/if}
