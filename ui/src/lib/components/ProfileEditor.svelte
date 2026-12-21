<script lang="ts">
  import { onMount } from 'svelte';
  import { openFocus, trapTab } from './dialog';
  import * as ipc from '../ipc';
  import type { ProfileDto } from '../ipc';
  import { describeError } from '../ipc/errors';
  import { browsers } from '../state/browsers.svelte';
  import { profiles } from '../state/profiles.svelte';

  let { oncancel }: { oncancel: () => void } = $props();
  const NEW = '';
  const DEVICES = ['iPhone 14', 'Pixel 7', 'iPad Air', 'Galaxy S20'];
  const PERMS = [
    ['camera', 'Camera'],
    ['microphone', 'Microphone'],
    ['notifications', 'Notifications'],
    ['clipboard', 'Clipboard'],
  ] as const;

  let root: HTMLDivElement;
  let ready = false;
  let selected = $state(NEW);
  let name = $state('');
  let browser = $state('');
  let headless = $state(false);
  let vw = $state<number | null>(null);
  let vh = $state<number | null>(null);
  let device = $state('');
  let locale = $state('');
  let timezone = $state('');
  let lat = $state<number | null>(null);
  let lon = $state<number | null>(null);
  let perms = $state<Record<string, string>>({});
  let flagsText = $state('');
  let proxy = $state('');
  let persistent = $state(false);
  let dir = $state('');
  let makeDefault = $state(true);
  let fieldErrors = $state<Record<string, string>>({});
  let saved = $state(false);

  const list = $derived(profiles.list);
  const readOnly = $derived(list?.readOnly ?? false);
  const installed = $derived(browsers.detection?.browsers ?? []);
  const errors = $derived(profiles.issues.filter((i) => i.severity === 'error'));
  const warnings = $derived(profiles.issues.filter((i) => i.severity === 'warning'));

  function fill(n: string) {
    selected = n;
    const p = list?.profiles.find((x) => x.name === n)?.profile;
    name = n;
    browser = p?.browser ?? '';
    headless = p?.headless ?? false;
    vw = p?.viewport?.width ?? null;
    vh = p?.viewport?.height ?? null;
    device = p?.device ?? '';
    locale = p?.locale ?? '';
    timezone = p?.timezone ?? '';
    lat = p?.geolocation?.latitude ?? null;
    lon = p?.geolocation?.longitude ?? null;
    perms = { ...(p?.permissions ?? {}) };
    flagsText = (p?.flags ?? []).join('\n');
    proxy = p?.proxy ?? '';
    dir = p?.userDataDir ?? '';
    persistent = dir !== '';
    makeDefault = list?.defaultProfile === null || list?.defaultProfile === n;
    fieldErrors = {};
    saved = false;
    profiles.reset();
  }

  onMount(() => {
    profiles.reset();
    void profiles.load();
    if (browsers.detection === null) void browsers.detect();
    return openFocus(root, 'select');
  });

  $effect(() => {
    if (!list || ready) return;
    ready = true;
    fill(list.defaultProfile ?? list.profiles[0]?.name ?? NEW);
  });

  // A fieldset-disabled control keeps no `disabled` attribute and drops focus: move it to the dialog so Escape still works.
  $effect(() => {
    if (readOnly) root.focus();
  });

  const pair = (a: number | null, b: number | null) => (a === null) !== (b === null);

  function build(): ProfileDto | null {
    const errs: Record<string, string> = {};
    const trimmedName = name.trim();
    if (selected === NEW) {
      if (!trimmedName) errs.name = 'Enter a profile name';
      else if (list?.profiles.some((p) => p.name === trimmedName)) errs.name = 'A profile with this name already exists';
    }
    if (pair(vw, vh)) errs.viewport = 'Enter both width and height';
    if (pair(lat, lon)) {
      errs.geolocation = 'Enter both latitude and longitude';
    } else if (lat !== null && lon !== null && (lat < -90 || lat > 90 || lon < -180 || lon > 180)) {
      errs.geolocation = 'Latitude must be -90 to 90 and longitude -180 to 180';
    }
    if (persistent && !dir.trim()) errs.userDataDir = 'Enter a profile directory';
    fieldErrors = errs;
    if (Object.keys(errs).length) return null;
    const permissions: Record<string, string> = {};
    for (const [k] of PERMS) if (perms[k]) permissions[k] = perms[k];
    return {
      browser: browser || null,
      headless: headless || null,
      viewport: vw !== null && vh !== null ? { width: vw, height: vh } : null,
      device: device || null,
      locale: locale.trim() || null,
      timezone: timezone.trim() || null,
      geolocation: lat !== null && lon !== null ? { latitude: lat, longitude: lon } : null,
      permissions,
      flags: flagsText.split('\n').map((s) => s.trim()).filter(Boolean),
      proxy: proxy.trim() || null,
      userDataDir: persistent ? dir.trim() || null : null,
    };
  }

  async function submit(e: Event) {
    e.preventDefault();
    const dto = build();
    if (!dto) return;
    saved = await profiles.save(name.trim(), dto, makeDefault);
    if (saved) selected = name.trim();
  }

  async function browse() {
    try {
      const p = await ipc.pickFolder();
      if (p) dir = p;
    } catch (e) {
      fieldErrors = { ...fieldErrors, userDataDir: describeError(ipc.normalize(e), 'Browse') };
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      oncancel();
    } else trapTab(root, e);
  }
</script>

<div class="backdrop">
  <div
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-label="Browser profiles"
    tabindex="-1"
    bind:this={root}
    {onkeydown}
  >
    <div class="dialog-head">
      <h2 id="profiles-title">Browser profiles</h2>
    </div>
    <form class="dialog-form" onsubmit={submit}>
    <div class="dialog-body">
      {#if readOnly}<p class="muted" role="status">Opened read-only: profiles cannot be edited</p>{/if}
      <fieldset class="profile-fields" disabled={readOnly}>
        <label>Profile
          <select value={selected} onchange={(e) => fill(e.currentTarget.value)}>
            {#each list?.profiles ?? [] as p (p.name)}<option value={p.name}>{p.name}</option>{/each}
            <option value={NEW}>New profile</option>
          </select>
        </label>
        {#if selected === NEW}
          <label>Name <input bind:value={name} required maxlength="64" /></label>
          {#if fieldErrors.name}<p class="error" role="alert">{fieldErrors.name}</p>{/if}
        {/if}
        <label>Browser
          <select bind:value={browser}>
            <option value="">Any detected browser</option>
            {#each installed as b (b.kind)}<option value={b.kind}>{b.version ? `${b.name} ${b.version}` : b.name}</option>{/each}
            {#if browser && !installed.some((b) => b.kind === browser)}<option value={browser}>{browser} (not installed)</option>{/if}
          </select>
        </label>
        <label><input type="checkbox" bind:checked={headless} /> Headless</label>
        <label>Viewport width <input type="number" min="1" bind:value={vw} /></label>
        <label>Viewport height <input type="number" min="1" bind:value={vh} /></label>
        {#if fieldErrors.viewport}<p class="error" role="alert">{fieldErrors.viewport}</p>{/if}
        <label>Device
          <select bind:value={device}>
            <option value="">None</option>
            {#each DEVICES as d (d)}<option value={d}>{d}</option>{/each}
          </select>
        </label>
        <label>Locale <input bind:value={locale} /></label>
        <label>Timezone <input bind:value={timezone} /></label>
        <label>Latitude <input type="number" step="any" bind:value={lat} /></label>
        <label>Longitude <input type="number" step="any" bind:value={lon} /></label>
        {#if fieldErrors.geolocation}<p class="error" role="alert">{fieldErrors.geolocation}</p>{/if}
        {#each PERMS as [key, label] (key)}
          <label>{label}
            <select value={perms[key] ?? ''} onchange={(e) => (perms[key] = e.currentTarget.value)}>
              <option value="">Default</option>
              <option value="allow">Allow</option>
              <option value="deny">Deny</option>
            </select>
          </label>
        {/each}
        <label>Extra launch flags <textarea bind:value={flagsText} rows="3"></textarea></label>
        <label>Proxy <input bind:value={proxy} /></label>
        <label><input type="checkbox" bind:checked={persistent} /> Persistent profile (keeps cookies and history)</label>
        {#if persistent}
          <div class="dir-row">
            <label class="dir-field">Profile directory <input bind:value={dir} /></label>
            <button type="button" class="btn" onclick={browse}>Browse</button>
          </div>
          {#if fieldErrors.userDataDir}<p class="error" role="alert">{fieldErrors.userDataDir}</p>{/if}
        {:else}
          <p class="muted">A fresh temporary profile is used for every run</p>
        {/if}
        <label><input type="checkbox" bind:checked={makeDefault} /> Use for runs</label>
      </fieldset>
      {#if profiles.error}<p class="error" role="alert">{describeError(profiles.error, 'Save profile')}</p>{/if}
      {#if errors.length}
        <ul class="error" role="alert">{#each errors as i, n (n)}<li>{i.field}: {i.message}</li>{/each}</ul>
      {/if}
      {#if warnings.length}
        <ul role="status">{#each warnings as i, n (n)}<li>{i.field}: {i.message}</li>{/each}</ul>
      {/if}
      {#if saved && !errors.length && !warnings.length}<p role="status">Profile saved</p>{/if}
    </div>
    <div class="dialog-foot">
      <button type="button" class="btn" onclick={oncancel}>Close</button>
      <button type="submit" class="btn pri" disabled={profiles.busy || readOnly}>Save profile</button>
    </div>
    </form>
  </div>
</div>

<style>
  .dialog-form { display: flex; flex-direction: column; gap: var(--space-3); min-height: 0; flex: 1; }
  .profile-fields { border: 0; padding: 0; margin: 0; display: grid; grid-template-columns: minmax(0, 1fr); min-width: 0; gap: var(--space-3); }
  .dir-row { display: flex; gap: var(--space-2); align-items: flex-end; }
  .dir-field { flex: 1; grid-template-columns: minmax(0, 1fr); min-width: 0; }
  ul.error, ul[role="status"] { overflow-wrap: anywhere; }
</style>
