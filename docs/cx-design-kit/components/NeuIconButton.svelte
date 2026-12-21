<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    ariaLabel: string;
    active?: boolean;
    disabled?: boolean;
    size?: 'sm' | 'md' | 'lg';
    onclick?: (e: MouseEvent) => void;
    children?: Snippet;
  }

  let {
    ariaLabel,
    active = false,
    disabled = false,
    size = 'md',
    onclick,
    children,
  }: Props = $props();
</script>

<button
  type="button"
  class="neu-icon-button size-{size}"
  class:is-active={active}
  {disabled}
  aria-label={ariaLabel}
  aria-pressed={active}
  {onclick}
>
  <span class="icon-wrapper">
    {@render children?.()}
  </span>
</button>

<style>
  .neu-icon-button {
    position: relative;
    border: none;
    outline: none;
    background-color: var(--surface);
    color: var(--text-secondary);
    border-radius: var(--radius-round);
    cursor: pointer;
    user-select: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    box-sizing: border-box;
    transition: color var(--dur-fast) var(--ease-out);
  }

  /* Sizes */
  .size-sm {
    width: 32px;
    height: 32px;
  }

  .size-md {
    width: 42px;
    height: 42px;
  }

  .size-lg {
    width: 52px;
    height: 52px;
  }

  /* Pseudo-elementos para relieve sin animar box-shadow */
  .neu-icon-button::before,
  .neu-icon-button::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: var(--radius-round);
    pointer-events: none;
    transition: opacity var(--dur-press) var(--ease-out);
  }

  .neu-icon-button::before {
    box-shadow: var(--neu-raised);
    opacity: 1;
  }

  .size-sm::before {
    box-shadow: var(--neu-raised-sm);
  }

  .neu-icon-button::after {
    box-shadow: var(--neu-inset);
    opacity: 0;
  }

  /* Hover */
  .neu-icon-button:hover:not(:disabled):not(.is-active) {
    color: var(--text-primary);
  }

  /* Pressed state (active click) */
  .neu-icon-button:active:not(:disabled)::before {
    opacity: 0;
  }

  .neu-icon-button:active:not(:disabled)::after {
    opacity: 1;
  }

  /* Doble codificación para estado activo permanente (ej. toggle button) */
  .neu-icon-button.is-active {
    color: var(--brand-magenta);
  }

  .neu-icon-button.is-active::before {
    opacity: 0;
  }

  .neu-icon-button.is-active::after {
    opacity: 1;
  }

  /* Focus visible */
  .neu-icon-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Disabled */
  .neu-icon-button:disabled {
    cursor: not-allowed;
    color: var(--text-muted);
    opacity: 0.6;
  }

  .neu-icon-button:disabled::before {
    opacity: 0.4;
  }

  .icon-wrapper {
    position: relative;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  /* High contrast */
  :global([data-contrast='high']) .neu-icon-button {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: aro tecnico fino; activo invertido */
  :global([data-style='retro-jp']) .neu-icon-button {
    border: var(--control-border);
    background-color: var(--surface-elevated);
  }
  :global([data-style='retro-jp']) .neu-icon-button::before {
    inset: -1.5px;
  }
  :global([data-style='retro-jp']) .neu-icon-button::after {
    display: none;
  }
  :global([data-style='retro-jp']) .neu-icon-button:active:not(:disabled) {
    transform: translate(1px, 1px);
  }
  :global([data-style='retro-jp']) .neu-icon-button:active:not(:disabled)::before {
    opacity: 1;
  }
  :global([data-style='retro-jp']) .neu-icon-button.is-active {
    background-color: var(--surface-contrast);
    color: var(--brand-magenta);
  }
  :global([data-style='retro-jp']) .neu-icon-button.is-active::before {
    opacity: 1;
    box-shadow: 0 0 0 1.5px var(--brand-magenta);
  }
  :global([data-style='retro-jp']) .neu-icon-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* B&W: marco wireframe cuadrado con inversion binaria */
  :global([data-style='bw']) .neu-icon-button {
    border: var(--control-border);
    border-radius: var(--radius-control);
    background-color: transparent;
    color: var(--text-primary);
    transition: none;
  }
  :global([data-style='bw']) .neu-icon-button::before,
  :global([data-style='bw']) .neu-icon-button::after {
    display: none;
  }
  :global([data-style='bw']) .neu-icon-button:hover:not(:disabled),
  :global([data-style='bw']) .neu-icon-button:active:not(:disabled),
  :global([data-style='bw']) .neu-icon-button.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }
  :global([data-style='bw']) .neu-icon-button:disabled {
    color: var(--text-muted);
    border-style: dashed;
    opacity: 1;
  }
  :global([data-style='bw']) .neu-icon-button:focus-visible {
    box-shadow: var(--glow-active);
  }
</style>
