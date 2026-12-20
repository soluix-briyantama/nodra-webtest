<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  import { describeError } from '../ipc/errors';
  import { recorder } from '../state/recorder.svelte';
  import { secrets } from '../state/secrets.svelte';
  import { tests } from '../state/tests.svelte';

  let { oncancel }: { oncancel: () => void } = $props();

  let root: HTMLDivElement;
  let url = $state('https://tujupan.vercel.app/');
  let draftTestName = $state('Recorded flow');

  onMount(() => {
    void recorder.loadDrafts();
    return openFocus(root, 'input');
  });

  async function saveDraft(draftId: string) {
    const ok = await recorder.commitDraft(draftId, draftTestName.trim() || 'Recorded flow');
    if (ok) {
      await tests.refreshList();
    }
  }
</script>

<div
  class="backdrop"
  role="dialog"
  aria-modal="true"
  aria-labelledby="recorder-title"
  tabindex="-1"
  bind:this={root}
  onkeydown={(e) => {
    trapTab(root, e);
    if (e.key === 'Escape' && !recorder.active) oncancel();
  }}
>
  <div class="dialog wide-dialog">
    <div class="row" style="justify-content:space-between">
      <h2 id="recorder-title">Recorder</h2>
      <button type="button" class="btn" onclick={oncancel} disabled={recorder.active}>Close</button>
    </div>

    {#if recorder.error}
      <p class="error" role="alert">{describeError(recorder.error, 'Recorder')}</p>
    {/if}

    <div class="row">
      <label class="field" style="flex:1">
        <span>Start URL</span>
        <input type="url" bind:value={url} disabled={recorder.active} />
      </label>
      {#if !recorder.active}
        <button type="button" class="btn primary" onclick={() => void recorder.start(url)}>
          Start recording
        </button>
      {:else}
        {#if recorder.paused}
          <button type="button" class="btn" onclick={() => void recorder.control('resume')}>
            Resume
          </button>
        {:else}
          <button type="button" class="btn" onclick={() => void recorder.control('pause')}>
            Pause
          </button>
        {/if}
        <button type="button" class="btn" onclick={() => void recorder.control('undoLast')}>
          Undo last
        </button>
        <button type="button" class="btn primary" onclick={() => void recorder.control('stop')}>
          Stop &amp; save draft
        </button>
      {/if}
    </div>

    {#if recorder.suggestedSecrets.length > 0}
      <div class="stack" role="status">
        <strong>Password fields detected (values never captured):</strong>
        <div class="row">
          {#each recorder.suggestedSecrets as name (name)}
            <button type="button" class="btn" onclick={() => void secrets.bind(name)}>
              Bind &#123;&#123;{name}&#125;&#125;
            </button>
          {/each}
        </div>
      </div>
    {/if}

    {#if recorder.steps.length > 0}
      <ol aria-label="Recorded steps">
        {#each recorder.steps as s (s.stepId)}
          <li><code>{s.action}</code> — {s.summary}</li>
        {/each}
      </ol>
    {:else if recorder.active}
      <p class="muted">Interact with the browser window. Right-click any element to insert an assertion.</p>
    {/if}

    {#if recorder.pendingDraftId}
      <div class="stack" style="margin-top:1rem">
        <h3>Save recorded draft</h3>
        <label class="field">
          <span>Test name</span>
          <input type="text" bind:value={draftTestName} />
        </label>
        <div class="row">
          <button
            type="button"
            class="btn primary"
            onclick={() => recorder.pendingDraftId && void saveDraft(recorder.pendingDraftId)}
          >
            Save as test
          </button>
          <button
            type="button"
            class="btn"
            onclick={() => recorder.pendingDraftId && void recorder.discardDraft(recorder.pendingDraftId)}
          >
            Discard draft
          </button>
        </div>
      </div>
    {/if}
  </div>
</div>
