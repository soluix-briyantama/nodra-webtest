<script lang="ts">
  import { tick, untrack } from 'svelte';
  import type { EditCommand, StepDto, StepField, ValidationIssueDto } from '../ipc';
  import { ACTION_LABELS, EDITOR_ACTIONS } from './ActionLabels';
  import ContextMenu from './ContextMenu.svelte';
  import StepBadge from './StepBadge.svelte';
  import type { StepResult } from '../ipc/generated/StepResult';
  import '../icons.css';
  import '../table.css';

  let {
    steps,
    issues,
    selectedId,
    readOnly,
    busy,
    results = {},
    running = null,
    onselect,
    oncommit,
    oncommand,
    onundo,
    onredo,
    onsave,
  }: {
    steps: StepDto[];
    issues: ValidationIssueDto[];
    selectedId: string | null;
    readOnly: boolean;
    busy: boolean;
    results?: Record<string, StepResult>;
    running?: string | null;
    onselect: (id: string) => void;
    oncommit: (id: string, field: StepField, text: string) => Promise<string | null>;
    oncommand: (cmd: EditCommand) => void;
    onundo: () => void;
    onredo: () => void;
    onsave: () => void;
  } = $props();

  const ROW_H = 36;
  const OVERSCAN = 10;
  const VIRTUAL_ABOVE = 200;
  const HEADERS = ['#', 'Action', 'Target', 'Value', 'Options'];
  const FIELDS: (StepField | null)[] = [null, 'action', 'target', 'value', 'options'];
  const LAST_COL = 5;

  let wrap = $state() as HTMLDivElement;
  let curRow = $state(0);
  let col = $state(1);
  let scrollTop = $state(0);
  let viewport = $state(600);
  let inside = false;
  let editing = $state<{ id: string; col: number; draft: string; error: string | null } | null>(null);
  let menu = $state<{ x: number; y: number; row: number } | null>(null);
  let dragId: string | null = null;
  let dropRow = $state<number | null>(null);

  const locked = $derived(readOnly || busy);
  const virtual = $derived(steps.length > VIRTUAL_ABOVE);
  const start = $derived(virtual ? Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN) : 0);
  const end = $derived(virtual ? Math.min(steps.length, Math.ceil((scrollTop + viewport) / ROW_H) + OVERSCAN) : steps.length);

  $effect(() => {
    if (!wrap) return;
    viewport = wrap.clientHeight || 600;
    if (typeof ResizeObserver === 'undefined') return;
    const obs = new ResizeObserver(() => {
      viewport = wrap.clientHeight || 600;
    });
    obs.observe(wrap);
    return () => obs.disconnect();
  });
  const visible = $derived(steps.slice(start, end));
  const issuesByStep = $derived.by(() => {
    const m: Record<string, ValidationIssueDto[]> = {};
    for (const i of issues) if (i.stepId !== null) (m[i.stepId] ??= []).push(i);
    return m;
  });
  const selectedIndex = $derived(selectedId === null ? -1 : steps.findIndex((s) => s.id === selectedId));
  const selectedIssues = $derived(selectedIndex < 0 ? [] : (issuesByStep[selectedId ?? ''] ?? []));

  $effect(() => {
    const len = steps.length;
    const sel = selectedIndex;
    untrack(() => {
      curRow = sel >= 0 ? sel : Math.min(curRow, Math.max(0, len - 1));
      if (inside) reveal(curRow);
      if (inside) void tick().then(focusCell);
    });
  });

  // A step deleted under an open editor closes it.
  $effect(() => {
    if (editing && !steps.some((s) => s.id === editing?.id)) editing = null;
  });

  function focusCell() {
    wrap?.querySelector<HTMLElement>(`td[data-row="${curRow}"][data-col="${col}"]`)?.focus();
  }

  function reveal(row: number) {
    if (virtual && (row < start + 1 || row >= end - 1)) {
      const top = Math.max(0, row * ROW_H - 3 * ROW_H);
      wrap.scrollTop = top;
      scrollTop = top;
    }
  }

  async function moveTo(row: number, c: number) {
    if (steps.length === 0) return;
    row = Math.max(0, Math.min(steps.length - 1, row));
    c = Math.max(0, Math.min(LAST_COL, c));
    reveal(row);
    curRow = row;
    col = c;
    const s = steps[row];
    if (s && s.id !== selectedId) onselect(s.id);
    await tick();
    focusCell();
  }

  function startEdit(row: number, c: number) {
    const s = steps[row];
    const f = FIELDS[c];
    if (locked || !s || !f) return;
    editing = { id: s.id, col: c, draft: f === 'action' ? s.action : s[f], error: null };
  }

  async function commitEdit() {
    if (locked) return;
    const ed = editing;
    const s = ed && steps.find((x) => x.id === ed.id);
    const f = ed && FIELDS[ed.col];
    if (!ed || !s || !f) return;
    const original = f === 'action' ? s.action : s[f];
    if (ed.draft !== original) {
      const err = await oncommit(s.id, f, ed.draft);
      if (err !== null) {
        if (editing) editing.error = err;
        return;
      }
    }
    editing = null;
    await tick();
    focusCell();
  }

  function cancelEdit() {
    editing = null;
    void tick().then(focusCell);
  }

  function moveCmd(i: number, delta: number): EditCommand | null {
    const s = steps[i];
    const to = i + delta;
    return s && to >= 0 && to < steps.length ? { kind: 'moveStep', id: s.id, to } : null;
  }

  function toggleCmd(i: number): EditCommand | null {
    const s = steps[i];
    return s ? { kind: 'setEnabled', id: s.id, enabled: !s.enabled } : null;
  }

  function run(cmd: EditCommand | null) {
    if (cmd && !locked) oncommand(cmd);
  }

  const addCmd = (i: number): EditCommand => ({ kind: 'addStep', after: steps[i]?.id ?? null, action: 'click' });
  const dupCmd = (i: number): EditCommand | null => {
    const s = steps[i];
    return s ? { kind: 'duplicateStep', id: s.id } : null;
  };
  const delCmd = (i: number): EditCommand | null => {
    const s = steps[i];
    return s ? { kind: 'deleteStep', id: s.id } : null;
  };

  function openMenuAt(row: number, x: number, y: number) {
    if (locked) return;
    menu = { x, y, row };
  }

  function closeMenu() {
    menu = null;
    void tick().then(focusCell);
  }

  const menuItems = $derived.by(() => {
    if (!menu) return [];
    const i = menu.row;
    const s = steps[i];
    const act = (cmd: EditCommand | null) => () => run(cmd);
    return [
      { label: 'Add step below', run: act(addCmd(i)) },
      { label: 'Duplicate', run: act(dupCmd(i)) },
      { label: 'Move up', disabled: i === 0, run: act(moveCmd(i, -1)) },
      { label: 'Move down', disabled: i === steps.length - 1, run: act(moveCmd(i, 1)) },
      { label: s?.enabled === false ? 'Enable' : 'Disable', run: act(toggleCmd(i)) },
      { label: 'Delete', run: act(delCmd(i)) },
    ];
  });

  function onkeydown(e: KeyboardEvent) {
    if (menu) return;
    if (editing) {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        e.stopPropagation();
      } else if (e.key === 'Enter') {
        e.preventDefault();
        void commitEdit();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        cancelEdit();
      }
      return;
    }
    if (e.target instanceof HTMLButtonElement) return;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    const i = curRow;
    const handled = () => e.preventDefault();

    if (e.key === 'Insert' || (e.key === 'F10' && e.shiftKey) || e.key === 'ContextMenu') {
      handled();
      if (e.key === 'Insert') return run(addCmd(steps.length ? i : -1));
      const r = (e.target as HTMLElement).getBoundingClientRect();
      return openMenuAt(i, r.left, r.bottom);
    }
    if (mod && k === 's') return (handled(), locked || onsave());
    if (mod && k === 'z') return (handled(), locked || (e.shiftKey ? onredo() : onundo()));
    if (mod && k === 'd') return (handled(), run(e.shiftKey ? toggleCmd(i) : dupCmd(i)));
    if (e.key === 'Delete') return (handled(), run(delCmd(i)));
    if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      handled();
      return run(moveCmd(i, e.key === 'ArrowUp' ? -1 : 1));
    }
    const plain = !e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey;
    if ((e.key === 'Enter' && plain) || e.key === 'F2') return (handled(), startEdit(i, col));
    if (e.key === 'ArrowUp') return (handled(), void moveTo(i - 1, col));
    if (e.key === 'ArrowDown') return (handled(), void moveTo(i + 1, col));
    if (e.key === 'ArrowLeft') return (handled(), void moveTo(i, col - 1));
    if (e.key === 'ArrowRight') return (handled(), void moveTo(i, col + 1));
    if (e.key === 'Home') return (handled(), void (mod ? moveTo(0, 0) : moveTo(i, 0)));
    if (e.key === 'End') return (handled(), void (mod ? moveTo(steps.length - 1, LAST_COL) : moveTo(i, LAST_COL)));
  }

  function onfocusin(e: FocusEvent) {
    inside = true;
    const td = (e.target as HTMLElement).closest<HTMLElement>('td[data-row]');
    if (!td || editing) return;
    curRow = Number(td.dataset.row);
    col = Number(td.dataset.col);
    const s = steps[curRow];
    if (s && s.id !== selectedId) onselect(s.id);
  }

  function onfocusout(e: FocusEvent) {
    const to = e.relatedTarget;
    if (to instanceof Node && !wrap.contains(to)) inside = false;
  }

  function ondragover(e: DragEvent, row: number) {
    if (dragId === null || locked) return;
    e.preventDefault();
    dropRow = row;
  }

  function ondrop(e: DragEvent, row: number) {
    const id = dragId;
    dragId = null;
    dropRow = null;
    if (id === null || locked) return;
    e.preventDefault();
    const from = steps.findIndex((s) => s.id === id);
    if (from >= 0 && from !== row) oncommand({ kind: 'moveStep', id, to: row });
  }

  function init(node: HTMLElement) {
    node.focus();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="table-wrap"
  role="group"
  aria-label="Step table"
  tabindex={steps.length === 0 ? 0 : -1}
  bind:this={wrap}
  {onkeydown}
  {onfocusin}
  {onfocusout}
  onscroll={() => (scrollTop = wrap.scrollTop)}
>
  <table class="steps step-grid" role="grid" aria-label="Steps" aria-rowcount={steps.length + 1}>
    <thead>
      <tr aria-rowindex="1">
        {#each HEADERS as h (h)}
          <th role="columnheader" scope="col">{h}</th>
        {/each}
        <th role="columnheader" scope="col"><span class="sr-only">Row actions</span></th>
      </tr>
    </thead>
    <tbody>
      {#if start > 0}
        <tr class="spacer" aria-hidden="true" style:height="{start * ROW_H}px"><td colspan="6"></td></tr>
      {/if}
      {#each visible as step, v (step.id)}
        {@const i = start + v}
        {@const stepIssues = issuesByStep[step.id] ?? []}
        <!-- svelte-ignore a11y_role_supports_aria_props_implicit -->
        <tr
          aria-rowindex={i + 2}
          aria-selected={step.id === selectedId}
          aria-invalid={stepIssues.length > 0 ? 'true' : undefined}
          class:sel={step.id === selectedId}
          class:off={!step.enabled}
          class:drop={dropRow === i}
          oncontextmenu={(e) => {
            e.preventDefault();
            curRow = i;
            if (step.id !== selectedId) onselect(step.id);
            openMenuAt(i, e.clientX, e.clientY);
          }}
          ondragover={(e) => ondragover(e, i)}
          ondrop={(e) => ondrop(e, i)}
        >
          <td role="gridcell" data-row={i} data-col="0" tabindex={i === curRow && col === 0 ? 0 : -1}>
            <span
              class="drag"
              class:locked
              draggable={!locked}
              aria-hidden="true"
              title={locked ? undefined : 'Drag to reorder'}
              ondragstart={(e) => {
                if (locked) return e.preventDefault();
                dragId = step.id;
                e.dataTransfer?.setData('text/plain', step.id);
              }}
              ondragend={() => {
                dragId = null;
                dropRow = null;
              }}>⋮⋮</span
            >
            {#if stepIssues.length > 0}<i class="ic ic-alert" aria-hidden="true"></i><span class="sr-only">Invalid</span>{/if}
            {i + 1}
          </td>
          {#each [1, 2, 3, 4] as c (c)}
            {@const f = FIELDS[c] as StepField}
            {@const text = f === 'action' ? ACTION_LABELS[step.action] : step[f]}
            <td role="gridcell" class:a-cell={f === 'action'} data-row={i} data-col={c} tabindex={i === curRow && col === c ? 0 : -1} title={text} ondblclick={() => startEdit(i, c)}>
              {#if editing && editing.id === step.id && editing.col === c}
                {#if f === 'action'}
                  <select class="cell-edit" aria-label="{HEADERS[c]} of step {i + 1}" aria-invalid={editing.error ? 'true' : undefined} aria-describedby={editing.error ? 'step-edit-error' : undefined} bind:value={editing.draft} use:init>
                    {#each step.action === 'widget' || step.action === 'script' ? [step.action, ...EDITOR_ACTIONS] : EDITOR_ACTIONS as a (a)}
                      <option value={a}>{ACTION_LABELS[a]}</option>
                    {/each}
                  </select>
                {:else}
                  <input class="cell-edit" aria-label="{HEADERS[c]} of step {i + 1}" aria-invalid={editing.error ? 'true' : undefined} aria-describedby={editing.error ? 'step-edit-error' : undefined} bind:value={editing.draft} use:init />
                {/if}
              {:else if f === 'action'}
                {#if step.action === 'script'}<span class="b" title="Sandboxed JavaScript step" aria-label="Script step">&lt;/&gt;</span>{/if}<span class="a-text">{text}</span>{#if !step.enabled}<span class="b off"><i class="ic ic-ban" aria-hidden="true"></i>Disabled</span>{/if}{@const r = results[step.id]}{#if step.id === running}<StepBadge kind="running" />{:else if r}<StepBadge kind={r.status} soft={r.soft} durationMs={r.durationMs} />{/if}
              {:else}
                {text}
              {/if}
            </td>
          {/each}
          <td role="gridcell" data-row={i} data-col="5" tabindex={i === curRow && col === 5 ? 0 : -1}>
            <div role="group" aria-label="Actions for step {i + 1}" class="row-actions">
              <button type="button" class="btn icon" tabindex="-1" aria-label="Move step {i + 1} up" disabled={locked || i === 0} onclick={() => run(moveCmd(i, -1))}><i class="ic ic-up" aria-hidden="true"></i></button>
              <button type="button" class="btn icon" tabindex="-1" aria-label="Move step {i + 1} down" disabled={locked || i === steps.length - 1} onclick={() => run(moveCmd(i, 1))}><i class="ic ic-down" aria-hidden="true"></i></button>
              <button type="button" class="btn icon" tabindex="-1" aria-label="Duplicate step {i + 1}" disabled={locked} onclick={() => run(dupCmd(i))}><i class="ic ic-copy" aria-hidden="true"></i></button>
              <button type="button" class="btn icon" tabindex="-1" aria-label="{step.enabled ? 'Disable' : 'Enable'} step {i + 1}" disabled={locked} onclick={() => run(toggleCmd(i))}><i class="ic ic-ban" aria-hidden="true"></i></button>
              <button type="button" class="btn icon" tabindex="-1" aria-label="Delete step {i + 1}" disabled={locked} onclick={() => run(delCmd(i))}><i class="ic ic-x" aria-hidden="true"></i></button>
            </div>
          </td>
        </tr>
      {/each}
      {#if end < steps.length}
        <tr class="spacer" aria-hidden="true" style:height="{(steps.length - end) * ROW_H}px"><td colspan="6"></td></tr>
      {/if}
    </tbody>
  </table>
  {#if steps.length === 0}
    <div class="empty-state">
      <p class="muted">No steps yet. Press Insert or use Add step to begin.</p>
    </div>
  {/if}
</div>
{#if editing?.error}
  <p id="step-edit-error" class="edit-error-bar" role="alert">{editing.error}</p>
{/if}
<p role="status" class="step-status">
  {#each selectedIssues as issue, n (n)}<span>Step {selectedIndex + 1}: {issue.message}</span>{/each}
</p>
{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menuItems} onclose={closeMenu} />
{/if}
