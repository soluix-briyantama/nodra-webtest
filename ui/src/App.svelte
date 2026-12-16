<script lang="ts">
  import './lib/styles.css';
  import Welcome from './lib/views/Welcome.svelte';
  import Workspace from './lib/views/Workspace.svelte';
  import { workspace } from './lib/state/workspace.svelte';

  $effect(() => {
    const unsub = workspace.init();
    return () => void unsub.then((f) => f());
  });
</script>

{#if workspace.info}<Workspace />{:else}<Welcome />{/if}
