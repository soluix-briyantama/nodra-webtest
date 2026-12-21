<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  import { describeError } from '../ipc/errors';
  import { recorder } from '../state/recorder.svelte';
  import { secrets } from '../state/secrets.svelte';
  import { tests } from '../state/tests.svelte';
  import { view } from '../state/view.svelte';

  let { oncancel }: { oncancel: () => void } = $props();

  let root: HTMLDivElement;
  let url = $state('');
  let draftTestName = $state('Recorded flow');
  let validationError = $state<string | null>(null);
  let busy = $state(false);

  const otherDrafts = $derived(recorder.drafts.filter((d) => d.id !== recorder.pendingDraftId));

  onMount(() => {
    void recorder.loadDrafts();
    return openFocus(root, 'input');
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!recorder.active && !busy) oncancel();
    } else trapTab(root, e);
  }

  function isValidStartUrl(raw: string): boolean {
    try {
      const parsed = new URL(raw);
      return parsed.protocol === 'http:' || parsed.protocol === 'https:';
    } catch {
      return false;
    }
  }

  async function startRecording() {
    const trimmed = url.trim();
    if (!trimmed || !isValidStartUrl(trimmed)) {
      validationError = 'Enter a valid http:// or https:// start URL.';
      return;
    }
    validationError = null;
    busy = true;
    try {
      await recorder.start(trimmed);
    } finally {
      busy = false;
    }
  }

  async function sendControl(ctrl: 'pause' | 'resume' | 'undoLast' | 'stop') {
    busy = true;
    try {
      await recorder.control(ctrl);
    } finally {
      busy = false;
    }
  }

  async function saveDraft(draftId: string) {
    busy = true;
    try {
      const doc = await recorder.commitDraft(draftId, draftTestName.trim() || 'Recorded flow');
      if (doc) {
        await tests.refreshList();
        await tests.open(doc.path);
        view.showEditor();
        oncancel();
      }
    } finally {
      busy = false;
    }
  }

  async function discard(draftId: string) {
    busy = true;
    try {
      await recorder.discardDraft(draftId);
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
    aria-labelledby="recorder-title"
    tabindex="-1"
    bind:this={root}
    {onkeydown}
  >
    <div class="dialog-head">
      <h2 id="recorder-title">Recorder</h2>
    </div>

    <div class="dialog-body">
      {#if recorder.error}
        <p class="error" role="alert">{describeError(recorder.error, 'Recorder')}</p>
      {/if}
      {#if validationError}
        <p class="error" role="alert">{validationError}</p>
      {/if}

      <div class="url-row">
        <label class="field url-field">
          <span>Start URL</span>
          <input
            type="url"
            bind:value={url}
            placeholder="https://example.com"
            disabled={recorder.active || busy}
            oninput={() => (validationError = null)}
          />
        </label>
        <div class="btn-group">
          {#if !recorder.active}
            <button type="button" class="btn pri" disabled={busy} onclick={() => void startRecording()}>
              {busy ? 'Starting…' : 'Start recording'}
            </button>
          {:else}
            {#if recorder.paused}
              <button type="button" class="btn" disabled={busy} onclick={() => void sendControl('resume')}>
                Resume
              </button>
            {:else}
              <button type="button" class="btn" disabled={busy} onclick={() => void sendControl('pause')}>
                Pause
              </button>
            {/if}
            <button type="button" class="btn" disabled={busy} onclick={() => void sendControl('undoLast')}>
              Undo last
            </button>
            <button type="button" class="btn pri" disabled={busy} onclick={() => void sendControl('stop')}>
              Stop &amp; save draft
            </button>
          {/if}
        </div>
      </div>

      {#if recorder.suggestedSecrets.length > 0}
        <div class="stack card" role="status">
          <strong>Password fields detected (values never captured):</strong>
          <div class="row">
            {#each recorder.suggestedSecrets as name (name)}
              <button type="button" class="btn sm" disabled={busy} onclick={() => void secrets.bind(name)}>
                Bind &#123;&#123;{name}&#125;&#125;
              </button>
            {/each}
          </div>
        </div>
      {/if}

      {#if recorder.steps.length > 0}
        <ol class="steps-list" aria-label="Recorded steps">
          {#each recorder.steps as s (s.stepId)}
            <li><code>{s.action}</code> — {s.summary}</li>
          {/each}
        </ol>
      {:else if recorder.active}
        <div class="empty-state">Interact with the browser window. Right-click any element to insert an assertion.</div>
      {/if}

      {#if recorder.pendingDraftId}
        <div class="stack draft-box">
          <h3>Save recorded draft</h3>
          <label class="field">
            <span>Test name</span>
            <input type="text" bind:value={draftTestName} disabled={busy} />
          </label>
          <div class="row">
            <button
              type="button"
              class="btn pri"
              disabled={busy}
              onclick={() => recorder.pendingDraftId && void saveDraft(recorder.pendingDraftId)}
            >
              {busy ? 'Saving…' : 'Save as test'}
            </button>
            <button
              type="button"
              class="btn danger"
              disabled={busy}
              onclick={() => recorder.pendingDraftId && void discard(recorder.pendingDraftId)}
            >
              Discard draft
            </button>
          </div>
        </div>
      {/if}

      {#if otherDrafts.length > 0}
        <div class="stack draft-box">
          <h3>Saved drafts ({otherDrafts.length})</h3>
          <ul class="draft-list">
            {#each otherDrafts as d (d.id)}
              <li class="row-between draft-item">
                <div class="draft-meta">
                  <span class="mono">{d.startUrl}</span>
                  <span class="meta">{d.stepCount} step{d.stepCount === 1 ? '' : 's'} · {d.createdAt}</span>
                </div>
                <div class="btn-group">
                  <button type="button" class="btn sm pri" disabled={busy || recorder.active} onclick={() => void saveDraft(d.id)}>
                    Save as test
                  </button>
                  <button type="button" class="btn sm danger" disabled={busy || recorder.active} onclick={() => void discard(d.id)}>
                    Discard
                  </button>
                </div>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </div>

    <div class="dialog-foot">
      <button type="button" class="btn" onclick={oncancel} disabled={recorder.active || busy}>Close</button>
    </div>
  </div>
</div>

<style>
  .url-row { display: flex; gap: var(--space-2); align-items: flex-end; flex-wrap: wrap; }
  .url-field { flex: 1; min-width: 220px; }
  .steps-list {
    margin: 0;
    padding: var(--space-2) var(--space-3) var(--space-2) var(--space-6);
    max-height: 220px;
    overflow-y: auto;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    overflow-wrap: anywhere;
    gap: var(--space-1);
  }
  .draft-box { padding-top: var(--space-2); border-top: 1px solid var(--border); }
  .draft-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    overflow-wrap: anywhere;
    gap: var(--space-2);
  }
  .draft-item {
    padding: var(--space-2) var(--space-3);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  .draft-meta { display: grid; gap: 2px; min-width: 0; overflow-wrap: anywhere; }
</style>
