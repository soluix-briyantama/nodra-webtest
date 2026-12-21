<script lang="ts">
  import { update } from '../state/update.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';

  function ontoggle(e: Event) {
    void update.setAuto((e.target as HTMLInputElement).checked);
  }
</script>

<section class="card updates" aria-label="Updates">
  <div class="row-between">
    <label>
      <input type="checkbox" checked={update.settings.updateCheck} onchange={ontoggle} />
      Check for updates automatically
    </label>
    <button type="button" class="btn sm" onclick={() => update.checkNow()} disabled={update.busy}>
      {update.busy ? 'Checking…' : 'Check for updates'}
    </button>
  </div>
  {#if update.message}<p class="meta" role="status">{update.message}</p>{/if}
  {#if update.error}<p class="error" role="alert">{update.error}</p>{/if}
  {#if update.available}
    <ConfirmDialog
      message={`Version ${update.available.version} is available. Install and restart?`}
      confirmLabel="Install"
      onconfirm={() => update.install()}
      oncancel={() => update.dismiss()}
    />
  {/if}
</section>

<style>
  .updates {
    gap: var(--space-2);
  }
  .updates .meta,
  .updates .error {
    overflow-wrap: anywhere;
  }
</style>
