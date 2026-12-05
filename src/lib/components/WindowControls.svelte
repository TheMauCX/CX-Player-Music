<script lang="ts">
  import {
    listenWindowResized,
    windowClose,
    windowIsMaximized,
    windowMinimize,
    windowToggleMaximize,
  } from '../ipc';

  interface Props {
    compact?: boolean;
  }

  let { compact = false }: Props = $props();

  let isMaximized = $state(false);

  async function syncMaximizedState() {
    try {
      isMaximized = await windowIsMaximized();
    } catch {
      // Mantiene el último estado conocido fuera de Tauri.
    }
  }

  $effect(() => {
    void syncMaximizedState();
    let unlisten: (() => void) | null = null;
    let active = true;

    void listenWindowResized(() => {
      if (active) {
        void syncMaximizedState();
      }
    }).then((fn) => {
      if (active) {
        unlisten = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlisten?.();
    };
  });

  async function handleMinimize() {
    await windowMinimize();
  }

  async function handleToggleMaximize() {
    try {
      isMaximized = await windowToggleMaximize();
    } catch {
      // Sin ventana nativa en modo navegador.
    }
  }

  async function handleClose() {
    await windowClose();
  }
</script>

<div
  class="window-controls"
  class:is-compact={compact}
  role="group"
  aria-label="Controles de ventana"
>
  <button
    type="button"
    class="win-btn win-btn-minimize"
    onclick={() => void handleMinimize()}
    aria-label="Minimizar ventana"
    title="Minimizar (Mini-player)"
  >
    <svg width="11" height="11" viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <line
        x1="2"
        y1="6"
        x2="10"
        y2="6"
        stroke="currentColor"
        stroke-width="1.4"
        stroke-linecap="round"
      />
    </svg>
  </button>

  <button
    type="button"
    class="win-btn win-btn-maximize"
    onclick={() => void handleToggleMaximize()}
    aria-label={isMaximized ? 'Restaurar ventana' : 'Maximizar ventana'}
    title={isMaximized ? 'Restaurar' : 'Maximizar'}
  >
    {#if isMaximized}
      <svg width="11" height="11" viewBox="0 0 12 12" fill="none" aria-hidden="true">
        <path
          d="M3.5 3.5V2.2C3.5 1.81 3.81 1.5 4.2 1.5H9.8C10.19 1.5 10.5 1.81 10.5 2.2V7.8C10.5 8.19 10.19 8.5 9.8 8.5H8.5"
          stroke="currentColor"
          stroke-width="1.2"
          stroke-linecap="round"
        />
        <rect
          x="1.5"
          y="3.5"
          width="7"
          height="7"
          rx="0.9"
          stroke="currentColor"
          stroke-width="1.2"
        />
      </svg>
    {:else}
      <svg width="11" height="11" viewBox="0 0 12 12" fill="none" aria-hidden="true">
        <rect x="2" y="2" width="8" height="8" rx="1" stroke="currentColor" stroke-width="1.3" />
      </svg>
    {/if}
  </button>

  <button
    type="button"
    class="win-btn win-btn-close"
    onclick={() => void handleClose()}
    aria-label="Cerrar ventana"
    title="Cerrar"
  >
    <svg width="11" height="11" viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <line
        x1="2.5"
        y1="2.5"
        x2="9.5"
        y2="9.5"
        stroke="currentColor"
        stroke-width="1.4"
        stroke-linecap="round"
      />
      <line
        x1="9.5"
        y1="2.5"
        x2="2.5"
        y2="9.5"
        stroke="currentColor"
        stroke-width="1.4"
        stroke-linecap="round"
      />
    </svg>
  </button>
</div>

<style>
  .window-controls {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding-left: var(--space-2);
    margin-left: var(--space-1);
    border-left: 1px solid var(--divider);
    flex-shrink: 0;
  }

  .win-btn {
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    padding: 0;
    outline: none;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  .window-controls.is-compact .win-btn {
    width: 24px;
    height: 24px;
  }

  .win-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  .win-btn-close:hover {
    background-color: color-mix(in srgb, var(--status-danger) 18%, transparent);
    color: var(--status-danger);
    border-color: color-mix(in srgb, var(--status-danger) 40%, transparent);
  }

  .win-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-contrast='high']) .win-btn {
    border-color: var(--border-contrast);
  }

  /* Retro JP */
  :global([data-style='retro-jp']) .window-controls {
    gap: 4px;
    border-left: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .win-btn {
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    background-color: var(--surface);
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .win-btn:hover {
    background-color: var(--surface-row-hover);
    border-color: var(--text-primary);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .win-btn-close:hover {
    background-color: var(--status-danger);
    border-color: var(--status-danger);
    color: var(--surface);
  }

  /* B&W */
  :global([data-style='bw']) .window-controls {
    gap: 2px;
    border-left: 1px solid var(--divider);
  }

  :global([data-style='bw']) .win-btn {
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    background-color: var(--surface);
    color: var(--text-secondary);
    transition: none;
  }

  :global([data-style='bw']) .win-btn:hover {
    background-color: var(--surface-contrast);
    border-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw'][data-contrast='high']) .win-btn {
    border-color: var(--border-contrast);
  }
</style>
