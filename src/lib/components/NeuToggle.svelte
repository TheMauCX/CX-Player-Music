<script lang="ts">
  interface Props {
    checked?: boolean;
    disabled?: boolean;
    ariaLabel?: string;
    onchange?: (checked: boolean) => void;
  }

  let {
    checked = $bindable(false),
    disabled = false,
    ariaLabel = 'Interruptor',
    onchange,
  }: Props = $props();

  function toggle() {
    if (disabled) return;
    checked = !checked;
    onchange?.(checked);
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (disabled) return;
    if (e.key === ' ' || e.key === 'Enter') {
      e.preventDefault();
      toggle();
    }
  }
</script>

<button
  type="button"
  role="switch"
  class="neu-toggle-track"
  class:is-checked={checked}
  class:is-disabled={disabled}
  aria-checked={checked}
  aria-label={ariaLabel}
  {disabled}
  onclick={toggle}
  onkeydown={handleKeyDown}
>
  <span class="toggle-thumb">
    {#if checked}
      <!-- Icono/indicador activo codificado en brand-magenta -->
      <span class="thumb-indicator is-on"></span>
    {:else}
      <!-- Indicador inactivo codificado en text-muted -->
      <span class="thumb-indicator is-off"></span>
    {/if}
  </span>
</button>

<style>
  .neu-toggle-track {
    position: relative;
    width: 48px;
    height: 26px;
    flex-shrink: 0;
    border-radius: 13px;
    border: none;
    outline: none;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    cursor: pointer;
    user-select: none;
    padding: 0;
    margin: 0;
    transition: background-color var(--dur-normal) var(--ease-out);
    box-sizing: border-box;
    display: inline-flex;
    align-items: center;
  }

  .neu-toggle-track.is-checked {
    background-color: var(--brand-magenta-subtle);
  }

  .toggle-thumb {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 20px;
    height: 20px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    transition:
      transform var(--dur-normal) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
    box-sizing: border-box;
  }

  .neu-toggle-track.is-checked .toggle-thumb {
    transform: translateX(22px);
  }

  /* Doble codificación: color e icono/indicador explícito dentro del thumb */
  .thumb-indicator {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-round);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .thumb-indicator.is-off {
    background-color: var(--text-muted);
  }

  .thumb-indicator.is-on {
    background-color: var(--brand-magenta);
    transform: scale(1.25);
  }

  /* Focus visible */
  .neu-toggle-track:focus-visible {
    box-shadow: var(--neu-inset), var(--glow-active);
  }

  /* Disabled */
  .neu-toggle-track.is-disabled {
    cursor: not-allowed;
    opacity: 0.5;
  }

  /* High contrast */
  :global([data-contrast='high']) .neu-toggle-track {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .toggle-thumb {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: interruptor mecanico bicolor */
  :global([data-style='retro-jp']) .neu-toggle-track {
    box-shadow: none;
    border: 1.5px solid var(--text-secondary);
    background-color: var(--surface-elevated);
    box-sizing: border-box;
  }
  :global([data-style='retro-jp']) .neu-toggle-track.is-checked {
    background-color: var(--surface-contrast);
    border-color: var(--retro-amber);
  }
  :global([data-style='retro-jp']) .toggle-thumb {
    box-shadow: none;
    background-color: var(--surface-contrast);
    border: 1.5px solid var(--text-secondary);
    box-sizing: border-box;
  }
  :global([data-style='retro-jp']) .neu-toggle-track.is-checked .toggle-thumb {
    background-color: var(--retro-amber);
    border-color: var(--surface-contrast);
  }
  :global([data-style='retro-jp']) .neu-toggle-track:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* B&W: interruptor rectangular; el bloque interior se invierte al activarse */
  :global([data-style='bw']) .neu-toggle-track {
    border-radius: 0;
    box-shadow: none;
    border: var(--control-border);
    background-color: transparent;
    transition: none;
  }
  :global([data-style='bw']) .neu-toggle-track.is-checked {
    background-color: var(--surface-contrast);
    border-color: var(--surface-contrast);
  }
  :global([data-style='bw']) .toggle-thumb {
    border-radius: 0;
    box-shadow: none;
    background-color: var(--text-primary);
    transition: none;
  }
  :global([data-style='bw']) .neu-toggle-track.is-checked .toggle-thumb {
    background-color: var(--text-on-contrast);
    box-shadow: none;
  }
  :global([data-style='bw']) .neu-toggle-track:focus-visible {
    box-shadow: var(--glow-active);
  }
</style>
