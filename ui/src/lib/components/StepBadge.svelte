<script lang="ts">
  import type { StepStatus } from '../ipc/generated/StepStatus';
  import '../icons.css';
  import '../table.css';

  type Kind = StepStatus | 'running' | 'paused' | 'cancelled';
  let { kind, durationMs = null, soft = false }: { kind: Kind; durationMs?: number | null; soft?: boolean } = $props();

  const VIEW: Record<Kind, { icon: string; text: string; cls: string }> = {
    passed: { icon: 'ic-check', text: 'Passed', cls: 'pass' },
    healed: { icon: 'ic-check', text: 'Healed', cls: 'heal' },
    failed: { icon: 'ic-x', text: 'Failed', cls: 'fail' },
    errored: { icon: 'ic-alert', text: 'Errored', cls: 'err' },
    skipped: { icon: 'ic-circle', text: 'Skipped', cls: 'skip' },
    running: { icon: 'ic-circle-dashed', text: 'Running', cls: 'run' },
    paused: { icon: 'ic-pause', text: 'Paused', cls: 'pause' },
    cancelled: { icon: 'ic-ban', text: 'Stopped', cls: 'off' },
  };
  const view = $derived(VIEW[kind] ?? { icon: 'ic-circle', text: String(kind || 'Unknown'), cls: 'off' });
</script>

<span class="b {view.cls}"><i class="ic {view.icon}" aria-hidden="true"></i>{view.text}{soft && kind === "failed" ? " (Soft)" : ""}{#if durationMs !== null}<span class="dur">{` ${durationMs} ms`}</span>{/if}</span>

<style>
  .dur { font-variant-numeric: tabular-nums; }
</style>
