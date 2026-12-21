<script lang="ts">
  let { size = 24, accent = true }: { size?: number; accent?: boolean } = $props();
</script>

<svg
  xmlns="http://www.w3.org/2000/svg"
  viewBox="0 0 128 128"
  width={size}
  height={size}
  aria-hidden="true"
  class="brand-mark"
>
  <g fill="none" stroke-width="10" stroke-linecap="round" stroke-linejoin="round">
    <path d="M16 104 L36 24 L92 24 L112 104" stroke="currentColor" />
    <path d="M36 24 L64 104" stroke="currentColor" />
    <path d="M51.4 68 L64 104 L92 24" stroke={accent ? 'var(--focus)' : 'currentColor'} />
  </g>
</svg>
