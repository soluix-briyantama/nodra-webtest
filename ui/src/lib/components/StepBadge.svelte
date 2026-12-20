<script lang="ts">
  import type { StepStatus } from '../ipc/generated/StepStatus';
  import '../icons.css';
  import '../table.css';

  type Kind = StepStatus | 'running' | 'paused' | 'cancelled';
  let { kind, durationMs = null, soft = false }: { kind: Kind; durationMs?: number | null; soft?: boolean } = $props();

  const VIEW: Record<Kind, { icon: string; text: string }> = {
    passed: { icon: 'ic-check', text: 'Passed' },
    healed: { icon: 'ic-check', text: 'Healed' },
    failed: { icon: 'ic-x', text: 'Failed' },
    errored: { icon: 'ic-alert', text: 'Errored' },
    skipped: { icon: 'ic-circle', text: 'Skipped' },
    running: { icon: 'ic-circle-dashed', text: 'Running' },
    paused: { icon: 'ic-pause', text: 'Paused' },
    cancelled: { icon: 'ic-ban', text: 'Stopped' },
  };
  const view = $derived(VIEW[kind]);
</script>

<span class="b badge"><i class="ic {view.icon}" aria-hidden="true"></i>{view.text}{soft && kind === "failed" ? " (Soft)" : ""}{#if durationMs !== null}<span class="dur">{` ${durationMs} ms`}</span>{/if}</span>

<style>
  .dur { font-variant-numeric: tabular-nums; }
</style>
