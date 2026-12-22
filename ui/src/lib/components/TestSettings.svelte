<script lang="ts">
  import type { Param, TestMeta } from '../ipc';
  import { tests } from '../state/tests.svelte';

  const doc = $derived(tests.activePath ? tests.docs[tests.activePath] : undefined);
  const locked = $derived(!doc || doc.readOnly !== null || tests.busy);

  let name = $state('');
  let description = $state('');
  let tags = $state('');
  let timeout = $state('');
  let retries = $state('');
  let params = $state<{ name: string; default: string }[]>([]);
  let fieldError = $state<{ field: string; message: string } | null>(null);

  $effect(() => {
    if (!doc) return;
    name = doc.name;
    description = doc.description ?? '';
    tags = doc.tags.join(', ');
    timeout = doc.timeoutMs === null ? '' : String(doc.timeoutMs);
    retries = doc.retries === null ? '' : String(doc.retries);
    params = doc.params.map((p) => ({ name: p.name, default: p.default ?? '' }));
    fieldError = null;
  });

  const whole = (s: string): number | null | undefined => {
    const t = s.trim();
    if (t === '') return null;
    const n = Number(t);
    return Number.isInteger(n) && n >= 0 ? n : undefined;
  };

  async function commit(field: string, patch: Partial<TestMeta>) {
    if (!doc) return;
    const current: TestMeta = {
      name: doc.name,
      description: doc.description,
      tags: doc.tags,
      timeoutMs: doc.timeoutMs,
      retries: doc.retries,
      params: doc.params,
    };
    const meta: TestMeta = { ...current, ...patch };
    fieldError = null;
    // A blur without a change must not dirty the test or drop redo history.
    if (JSON.stringify(meta) === JSON.stringify(current)) return;
    if (!(await tests.commit(doc.path, { kind: 'setMeta', meta }))) {
      fieldError = { field, message: tests.error?.message ?? 'Edit failed' };
      tests.error = null;
    }
  }
  function numeric(field: 'timeoutMs' | 'retries', text: string) {
    const n = whole(text);
    if (n === undefined) fieldError = { field, message: 'Enter a whole number' };
    else void commit(field, { [field]: n });
  }
  const paramList = (): Param[] =>
    params.filter((p) => p.name.trim() !== '').map((p) => ({ name: p.name.trim(), default: p.default === '' ? null : p.default }));
  const enter = (fn: () => void) => (e: KeyboardEvent) => {
    if (e.key === 'Enter' && !(e.target instanceof HTMLTextAreaElement)) {
      e.preventDefault();
      fn();
    }
  };
  const bad = (f: string) => (fieldError?.field === f ? 'true' : undefined);
</script>

{#snippet err(f: string)}
  {#if fieldError?.field === f}<p class="field-error" id={`err-${f}`} role="alert">{fieldError.message}</p>{/if}
{/snippet}

{#if doc && !doc.readOnly}
  <div class="settings">
    <h2>Settings</h2>
    <label>Name
      <input bind:value={name} disabled={locked} aria-invalid={bad('name')} aria-describedby={bad('name') ? 'err-name' : undefined} onblur={() => void commit('name', { name })} onkeydown={enter(() => void commit('name', { name }))} />
    </label>
    {@render err('name')}
    <label>Description
      <textarea bind:value={description} disabled={locked} aria-invalid={bad('description')} aria-describedby={bad('description') ? 'err-description' : undefined} onblur={() => void commit('description', { description: description.trim() === '' ? null : description })}></textarea>
    </label>
    {@render err('description')}
    <label>Tags
      <input bind:value={tags} disabled={locked} aria-invalid={bad('tags')} aria-describedby={bad('tags') ? 'err-tags hint-tags' : 'hint-tags'} onblur={() => void commit('tags', { tags: tags.split(',').map((t) => t.trim()).filter(Boolean) })} onkeydown={enter(() => void commit('tags', { tags: tags.split(',').map((t) => t.trim()).filter(Boolean) }))} />
    </label>
    <p id="hint-tags" class="meta">Separate tags with commas.</p>
    {@render err('tags')}
    <label>Timeout (ms)
      <input bind:value={timeout} inputmode="numeric" disabled={locked} aria-invalid={bad('timeoutMs')} aria-describedby={bad('timeoutMs') ? 'err-timeoutMs' : undefined} onblur={() => numeric('timeoutMs', timeout)} onkeydown={enter(() => numeric('timeoutMs', timeout))} />
    </label>
    {@render err('timeoutMs')}
    <label>Retries
      <input bind:value={retries} inputmode="numeric" disabled={locked} aria-invalid={bad('retries')} aria-describedby={bad('retries') ? 'err-retries' : undefined} onblur={() => numeric('retries', retries)} onkeydown={enter(() => numeric('retries', retries))} />
    </label>
    {@render err('retries')}
    <fieldset aria-describedby={bad('params') ? 'err-params' : params.length === 0 ? 'hint-params' : undefined}>
      <legend>Parameters</legend>
      {#if params.length === 0}
        <p id="hint-params" class="muted">No parameters defined.</p>
      {/if}
      {#each params as p, i (i)}
        <div class="param-row">
          <label>Name <input bind:value={p.name} disabled={locked} aria-invalid={bad('params')} aria-describedby={bad('params') ? 'err-params' : undefined} onblur={() => void commit('params', { params: paramList() })} onkeydown={enter(() => void commit('params', { params: paramList() }))} /></label>
          <label>Default <input bind:value={p.default} disabled={locked} aria-describedby={bad('params') ? 'err-params' : undefined} onblur={() => void commit('params', { params: paramList() })} onkeydown={enter(() => void commit('params', { params: paramList() }))} /></label>
          <button type="button" class="btn" disabled={locked} onclick={() => { params.splice(i, 1); void commit('params', { params: paramList() }); }}>Remove</button>
        </div>
      {/each}
      {@render err('params')}
      <button type="button" class="btn" disabled={locked} onclick={() => params.push({ name: '', default: '' })}>Add parameter</button>
    </fieldset>
  </div>
{:else}
  <p class="muted">Open a test to edit its settings.</p>
{/if}
