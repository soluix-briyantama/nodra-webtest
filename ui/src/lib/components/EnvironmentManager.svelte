<script lang="ts">
  import { onMount } from 'svelte';
  import { environments } from '../state/environments.svelte';
  import { describeError } from '../ipc/errors';

  let { oncancel }: { oncancel: () => void } = $props();

  let name = $state('');
  let baseUrl = $state('');
  let varsText = $state('');
  let secretsText = $state('');
  let maxLogins = $state('');
  let windowSeconds = $state('60');

  onMount(() => {
    void environments.refresh();
  });

  function editItem(env: (typeof environments.items)[number]) {
    name = env.name;
    baseUrl = env.baseUrl ?? '';
    varsText = Object.entries(env.variables)
      .map(([k, v]) => `${k}=${v}`)
      .join('\n');
    secretsText = env.secrets.join(', ');
    maxLogins = env.loginRateLimit ? String(env.loginRateLimit.maxLogins) : '';
    windowSeconds = env.loginRateLimit ? String(env.loginRateLimit.windowSeconds) : '60';
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    const variables: Record<string, string> = {};
    for (const line of varsText.split('\n')) {
      const trimmed = line.trim();
      if (!trimmed) continue;
      const eq = trimmed.indexOf('=');
      if (eq > 0) {
        variables[trimmed.slice(0, eq).trim()] = trimmed.slice(eq + 1).trim();
      }
    }
    const secrets = secretsText
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    const maxL = Number.parseInt(maxLogins, 10);
    const winS = Number.parseInt(windowSeconds, 10);
    const loginRateLimit =
      Number.isFinite(maxL) && maxL > 0
        ? { maxLogins: maxL, windowSeconds: Number.isFinite(winS) && winS > 0 ? winS : 60 }
        : null;
    const ok = await environments.save({
      name: name.trim(),
      baseUrl: baseUrl.trim() || null,
      variables,
      secrets,
      loginRateLimit,
    });
    if (ok) {
      name = '';
      baseUrl = '';
      varsText = '';
      secretsText = '';
      maxLogins = '';
      windowSeconds = '60';
    }
  }
</script>

<div class="modal-backdrop" role="dialog" aria-modal="true" aria-label="Environments">
  <div class="modal">
    <div class="row">
      <h2>Environments</h2>
      <button type="button" class="btn" style="margin-left:auto" onclick={oncancel}>Close</button>
    </div>
    {#if environments.error}
      <p class="error" role="alert">{describeError(environments.error, 'Environment')}</p>
    {/if}
    <ul>
      {#each environments.items as env (env.name)}
        <li class="row">
          <strong>{env.name}</strong>
          <span class="muted">{env.baseUrl ?? ''}</span>
          <button type="button" class="btn" style="margin-left:auto" onclick={() => editItem(env)}>Edit</button>
          <button type="button" class="btn" onclick={() => void environments.remove(env.name)}>Delete</button>
        </li>
      {/each}
    </ul>
    <form onsubmit={save}>
      <label>
        Name
        <input type="text" bind:value={name} placeholder="staging" required />
      </label>
      <label>
        Base URL
        <input type="text" bind:value={baseUrl} placeholder="https://example.com" />
      </label>
      <label>
        Variables (one key=value per line)
        <textarea rows="3" bind:value={varsText}></textarea>
      </label>
      <label>
        Declared secret names (comma-separated)
        <input type="text" bind:value={secretsText} placeholder="admin_password, api_key" />
      </label>
      <div class="row">
        <label>
          Login rate limit (max)
          <input type="number" min="1" bind:value={maxLogins} placeholder="10" />
        </label>
        <label>
          Window (sec)
          <input type="number" min="1" bind:value={windowSeconds} placeholder="60" />
        </label>
      </div>
      <div class="row">
        <button type="submit" class="btn pri">Save environment</button>
      </div>
    </form>
  </div>
</div>
