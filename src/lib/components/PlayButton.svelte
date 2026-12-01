<script lang="ts">
  import Icon from './Icon.svelte';

  interface Props {
    progress?: number; // 0..1
    playing?: boolean;
    loading?: boolean;
    disabled?: boolean;
    size?: number;
    ariaLabel?: string;
    onclick?: (e: MouseEvent) => void;
  }

  let {
    progress = 0,
    playing = false,
    loading = false,
    disabled = false,
    size = 64,
    ariaLabel,
    onclick,
  }: Props = $props();

  const clampedProgress = $derived(Math.max(0, Math.min(1, progress)));
  const radius = 45;
  const circumference = 2 * Math.PI * radius;
  const dashOffset = $derived(circumference * (1 - clampedProgress));
  const defaultLabel = $derived(loading ? 'Cargando audio…' : playing ? 'Pausar' : 'Reproducir');
</script>

<div
  class="play-button-container"
  style="--btn-size: {size}px;"
  class:is-playing={playing}
  class:is-loading={loading}
  class:is-disabled={disabled}
>
  <!-- Outer SVG Progress Ring -->
  <svg class="progress-ring" viewBox="0 0 100 100" aria-hidden="true">
    <circle class="ring-bg" cx="50" cy="50" r={radius} stroke-width="5" fill="none" />
    <circle
      class="ring-progress"
      cx="50"
      cy="50"
      r={radius}
      stroke-width="5"
      stroke-dasharray={circumference}
      stroke-dashoffset={loading ? circumference * 0.75 : dashOffset}
      stroke-linecap="round"
      fill="none"
    />
  </svg>

  <!-- Central Neumorphic Button -->
  <button
    type="button"
    class="inner-button"
    {disabled}
    aria-label={ariaLabel || defaultLabel}
    {onclick}
  >
    <span class="icon-slot">
      {#if loading}
        <span class="spin-icon">
          <Icon name="refresh" size={Math.round(size * 0.38)} />
        </span>
      {:else if playing}
        <Icon name="pause" size={Math.round(size * 0.38)} />
      {:else}
        <span class="play-icon-offset">
          <Icon name="play" size={Math.round(size * 0.38)} />
        </span>
      {/if}
    </span>
  </button>
</div>

<style>
  .play-button-container {
    position: relative;
    width: var(--btn-size);
    height: var(--btn-size);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  /* Progress ring */
  .progress-ring {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
    pointer-events: none;
    z-index: 1;
  }

  .ring-bg {
    stroke: var(--divider);
  }

  .ring-progress {
    stroke: var(--brand-magenta);
    transition: stroke-dashoffset var(--dur-normal) var(--ease-out);
  }

  .is-loading .progress-ring {
    animation: ring-spin 1.4s linear infinite;
  }

  @keyframes ring-spin {
    from {
      transform: rotate(-90deg);
    }
    to {
      transform: rotate(270deg);
    }
  }

  /* Inner button */
  .inner-button {
    position: relative;
    width: calc(var(--btn-size) - 12px);
    height: calc(var(--btn-size) - 12px);
    padding: 0;
    line-height: 0;
    border-radius: var(--radius-round);
    border: none;
    outline: none;
    background-color: var(--surface);
    color: var(--text-primary);
    cursor: pointer;
    user-select: none;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: color var(--dur-fast) var(--ease-out);
    box-sizing: border-box;
  }

  /* Pseudo-elementos neumórficos sin animar box-shadow */
  .inner-button::before,
  .inner-button::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: var(--radius-round);
    pointer-events: none;
    transition: opacity var(--dur-press) var(--ease-out);
  }

  .inner-button::before {
    box-shadow: var(--neu-raised);
    opacity: 1;
  }

  .inner-button::after {
    box-shadow: var(--neu-inset);
    opacity: 0;
  }

  .inner-button:active:not(:disabled)::before {
    opacity: 0;
  }

  .inner-button:active:not(:disabled)::after {
    opacity: 1;
  }

  /* State when playing or loading */
  .is-playing .inner-button,
  .is-loading .inner-button {
    color: var(--brand-magenta);
  }

  /* Focus visible */
  .inner-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  .inner-button:disabled {
    cursor: not-allowed;
    color: var(--text-muted);
    opacity: 0.6;
  }

  .inner-button:disabled::before {
    opacity: 0.4;
  }

  .icon-slot {
    position: relative;
    z-index: 2;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    line-height: 0;
  }

  .spin-icon {
    display: inline-flex;
    animation: icon-spin 1s linear infinite;
  }

  @keyframes icon-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  /* Centrado óptico proporcional incluido en el viewBox de Icon.svelte (play) */
  .play-icon-offset {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    line-height: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .is-loading .progress-ring,
    .spin-icon {
      animation: none !important;
    }
  }

  /* High contrast */
  :global([data-contrast='high']) .inner-button {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: dial de telemetria segmentado */
  :global([data-style='retro-jp']) .ring-bg {
    stroke-width: 7;
    stroke-dasharray: 1.6 3.2;
    stroke: var(--text-secondary);
    opacity: 0.75;
  }
  :global([data-style='retro-jp']) .ring-progress {
    stroke-width: 7;
    stroke-linecap: butt;
  }
  :global([data-style='retro-jp']) .inner-button {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: var(--control-border);
  }
  :global([data-style='retro-jp']) .inner-button::before {
    box-shadow: 0 0 0 1.5px var(--text-secondary);
    inset: -1.5px;
  }
  :global([data-style='retro-jp']) .inner-button::after {
    display: none;
  }
  :global([data-style='retro-jp']) .inner-button:active:not(:disabled) {
    transform: translate(1px, 1px);
  }
  :global([data-style='retro-jp']) .inner-button:active:not(:disabled)::before {
    opacity: 1;
  }
  :global([data-style='retro-jp']) .is-playing .inner-button,
  :global([data-style='retro-jp']) .is-loading .inner-button {
    background-color: var(--brand-magenta);
    color: var(--surface);
  }
  :global([data-style='retro-jp']) .inner-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* B&W: anillo wireframe fino y nucleo invertido (el glifo conserva su centrado optico) */
  :global([data-style='bw']) .ring-bg {
    stroke-width: 1;
    stroke: var(--text-secondary);
  }
  :global([data-style='bw']) .ring-progress {
    stroke-width: 3;
    stroke-linecap: butt;
    stroke: var(--brand-magenta);
    transition: none;
  }
  :global([data-style='bw']) .inner-button {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--surface-contrast);
    transition: none;
  }
  :global([data-style='bw']) .inner-button::before,
  :global([data-style='bw']) .inner-button::after {
    display: none;
  }
  :global([data-style='bw']) .inner-button:hover:not(:disabled),
  :global([data-style='bw']) .inner-button:active:not(:disabled),
  :global([data-style='bw']) .is-playing .inner-button,
  :global([data-style='bw']) .is-loading .inner-button {
    background-color: var(--surface);
    color: var(--text-primary);
    border-color: var(--text-primary);
  }
  :global([data-style='bw']) .inner-button:disabled {
    background-color: transparent;
    color: var(--text-muted);
    border-color: var(--divider);
    opacity: 1;
  }
  :global([data-style='bw']) .inner-button:focus-visible {
    box-shadow: var(--glow-active);
  }
</style>
