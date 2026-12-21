<script lang="ts">
  let { size = 24, accent = true }: { size?: number; accent?: boolean } = $props();
  const acc = $derived(accent ? 'var(--focus)' : 'currentColor');
</script>

<svg
  xmlns="http://www.w3.org/2000/svg"
  viewBox="62 62 384 384"
  width={size}
  height={size}
  aria-hidden="true"
  class="brand-mark"
>
  <g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round">
    <path d="M150 380 L366 380" stroke-width="17" stroke-opacity="0.3" />
    <path d="M126.61 350.74 L169.39 161.26" stroke-width="27" />
    <path d="M206 132 L306 132" stroke-width="27" />
    <path d="M195.7 154.62 L392 380" stroke-width="28" stroke={acc} />
    <path d="M385.39 350.74 L342.61 161.26" stroke-width="28" stroke={acc} />
    <circle cx="120" cy="380" r="23" stroke-width="14" />
    <circle cx="176" cy="132" r="23" stroke-width="14" />
    <circle cx="336" cy="132" r="23" stroke-width="14" stroke={acc} />
    <circle cx="392" cy="380" r="26" stroke="none" fill={acc} />
  </g>
</svg>
