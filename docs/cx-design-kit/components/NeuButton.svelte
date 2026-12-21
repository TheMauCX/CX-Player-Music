<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    variant?: 'default' | 'accent' | 'ghost';
    size?: 'sm' | 'md' | 'lg';
    disabled?: boolean;
    type?: 'button' | 'submit' | 'reset';
    ariaLabel?: string;
    onclick?: (e: MouseEvent) => void;
    children?: Snippet;
  }

  let {
    variant = 'default',
    size = 'md',
    disabled = false,
    type = 'button',
    ariaLabel,
    onclick,
    children,
  }: Props = $props();
</script>

<button
  {type}
  class="neu-button variant-{variant} size-{size}"
  {disabled}
  aria-label={ariaLabel}
  {onclick}
>
  <span class="neu-button-content">
    {@render children?.()}
  </span>
</button>

<style>
  .neu-button {
    position: relative;
    border: none;
    outline: none;
    background-color: var(--surface);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-weight: var(--fw-medium);
    border-radius: var(--radius-control);
    cursor: pointer;
    user-select: none;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    box-sizing: border-box;
  }

  /* Sizes */
  .size-sm {
    height: 32px;
    padding: 0 var(--space-3);
    font-size: var(--fs-xs);
    border-radius: var(--radius-sm);
  }

  .size-md {
    height: 40px;
    padding: 0 var(--space-4);
    font-size: var(--fs-sm);
    border-radius: var(--radius-control);
  }

  .size-lg {
    height: 48px;
    padding: 0 var(--space-5);
    font-size: var(--fs-md);
    border-radius: var(--radius-control);
  }

  /* Pseudo-elementos para transición neumórfica sin animar box-shadow */
  .neu-button::before,
  .neu-button::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    pointer-events: none;
    transition: opacity var(--dur-press) var(--ease-out);
  }

  .neu-button::before {
    box-shadow: var(--neu-raised);
    opacity: 1;
  }

  .size-sm::before {
    box-shadow: var(--neu-raised-sm);
  }

  .neu-button::after {
    box-shadow: var(--neu-inset);
    opacity: 0;
  }

  /* Pressed state (active) */
  .neu-button:active:not(:disabled)::before {
    opacity: 0;
  }

  .neu-button:active:not(:disabled)::after {
    opacity: 1;
  }

  /* Keyboard focus */
  .neu-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Variants */
  .variant-accent {
    color: var(--text-accent);
  }

  .variant-ghost {
    background-color: transparent;
  }

  .variant-ghost::before {
    opacity: 0;
  }

  .variant-ghost:hover:not(:disabled) {
    background-color: var(--surface-row-hover);
  }

  .variant-ghost:active:not(:disabled)::after {
    opacity: 1;
  }

  /* Disabled state */
  .neu-button:disabled {
    cursor: not-allowed;
    color: var(--text-muted);
    opacity: 0.6;
  }

  .neu-button:disabled::before {
    opacity: 0.4;
  }

  /* Content wrapper */
  .neu-button-content {
    position: relative;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
  }

  /* High contrast mode */
  :global([data-contrast='high']) .neu-button {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: capsula con borde nitido y respuesta solida */
  :global([data-style='retro-jp']) .neu-button {
    border: var(--control-border);
    border-radius: var(--radius-control);
    background-color: var(--surface-elevated);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    transition:
      transform var(--dur-press) var(--ease-out),
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }
  :global([data-style='retro-jp']) .neu-button::before {
    border-radius: inherit;
    inset: -1.5px;
  }
  :global([data-style='retro-jp']) .neu-button::after {
    display: none;
  }
  :global([data-style='retro-jp']) .neu-button:active:not(:disabled) {
    transform: translate(1px, 1px);
  }
  :global([data-style='retro-jp']) .neu-button:active:not(:disabled)::before {
    opacity: 1;
    box-shadow: 0 0 0 1.5px var(--divider);
  }
  :global([data-style='retro-jp']) .variant-accent {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }
  :global([data-style='retro-jp']) .variant-accent:hover:not(:disabled) {
    background-color: var(--brand-magenta);
    color: var(--surface);
  }
  :global([data-style='retro-jp']) .variant-ghost {
    background-color: transparent;
  }
  :global([data-style='retro-jp']) .neu-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* B&W: bloque rectangular afilado con inversion binaria instantanea */
  :global([data-style='bw']) .neu-button {
    border: var(--control-border);
    border-radius: var(--radius-control);
    background-color: transparent;
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.08em;
    transition: none;
  }
  :global([data-style='bw']) .neu-button::before,
  :global([data-style='bw']) .neu-button::after {
    display: none;
  }
  :global([data-style='bw']) .neu-button:hover:not(:disabled),
  :global([data-style='bw']) .neu-button:active:not(:disabled) {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }
  :global([data-style='bw']) .variant-accent {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }
  :global([data-style='bw']) .variant-accent:hover:not(:disabled),
  :global([data-style='bw']) .variant-accent:active:not(:disabled) {
    background-color: transparent;
    color: var(--text-primary);
    border-color: var(--text-primary);
  }
  :global([data-style='bw']) .variant-ghost {
    border-color: transparent;
  }
  :global([data-style='bw']) .neu-button:disabled {
    background-color: transparent;
    color: var(--text-muted);
    border-style: dashed;
    opacity: 1;
  }
  :global([data-style='bw']) .neu-button:focus-visible {
    box-shadow: var(--glow-active);
  }
</style>
