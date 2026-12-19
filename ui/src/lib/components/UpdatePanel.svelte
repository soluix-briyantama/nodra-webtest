<script lang="ts">
  import { update } from '../state/update.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';

  function ontoggle(e: Event) {
    void update.setAuto((e.target as HTMLInputElement).checked);
  }
</script>

<section class="updates">
  <label class="chk">
    <input type="checkbox" checked={update.settings.updateCheck} onchange={ontoggle} />
    Check for updates automatically
  </label>
  <button type="button" class="btn" onclick={() => update.checkNow()} disabled={update.busy}>
    {update.busy ? 'Checking…' : 'Check for updates'}
  </button>
  {#if update.message}<p class="muted" role="status">{update.message}</p>{/if}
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
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-top: 1.5rem;
  }
  .chk {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
</style>
