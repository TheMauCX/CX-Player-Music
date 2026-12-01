<script lang="ts">
  import Icon from './Icon.svelte';

  interface Props {
    visible?: boolean;
    message?: string;
    undoLabel?: string;
    durationMs?: number;
    onUndo?: () => void;
    onDismiss?: () => void;
  }

  let {
    visible = false,
    message = '',
    undoLabel = 'Deshacer',
    durationMs = 6000,
    onUndo,
    onDismiss,
  }: Props = $props();

  let timer: ReturnType<typeof setTimeout> | null = null;
  let progressKey = $state(0);

  $effect(() => {
    if (visible) {
      progressKey += 1;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => {
        onDismiss?.();
      }, durationMs);
    } else {
      if (timer) {
        clearTimeout(timer);
        timer = null;
      }
    }

    return () => {
      if (timer) {
        clearTimeout(timer);
        timer = null;
      }
    };
  });

  function handleUndoClick() {
    if (timer) {
      clearTimeout(timer);
      timer = null;
    }
    onUndo?.();
  }

  function handleCloseClick() {
    if (timer) {
      clearTimeout(timer);
      timer = null;
    }
    onDismiss?.();
  }
</script>

{#if visible}
  <aside
    class="neu-toast-card"
    role="alert"
    aria-live="polite"
    aria-atomic="true"
    aria-label="Aviso del sistema"
  >
    <!-- Contenido principal del toast -->
    <div class="toast-content">
      <span class="toast-message" title={message}>{message}</span>

      <div class="toast-actions">
        {#if onUndo}
          <button
            type="button"
            class="undo-button"
            onclick={handleUndoClick}
            aria-label="{undoLabel} la última acción"
          >
            {undoLabel}
          </button>
        {/if}

        <button
          type="button"
          class="close-button"
          onclick={handleCloseClick}
          aria-label="Cerrar notificación"
        >
          <Icon name="close" size={14} />
        </button>
      </div>
    </div>

    <!-- Barra de progreso de cuenta regresiva (6s) -->
    <div class="progress-track" aria-hidden="true">
      {#key progressKey}
        <div class="progress-fill" style="animation-duration: {durationMs}ms;"></div>
      {/key}
    </div>
  </aside>
{/if}

<style>
  .neu-toast-card {
    position: fixed;
    bottom: 84px;
    right: var(--space-5);
    z-index: 1100;
    min-width: 300px;
    max-width: 440px;
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    user-select: none;
    animation: toast-slide-in var(--dur-normal) var(--ease-out);
  }

  @keyframes toast-slide-in {
    from {
      opacity: 0;
      transform: translateY(12px) scale(0.97);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .toast-content {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
  }

  .toast-message {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex: 1;
  }

  .toast-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .undo-button {
    border: none;
    outline: none;
    background-color: var(--brand-magenta-subtle);
    color: var(--brand-magenta-soft);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-sm);
    cursor: pointer;
    box-shadow: var(--neu-raised-sm);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out),
      transform var(--dur-press) var(--ease-out);
  }

  .undo-button:hover {
    background-color: var(--brand-magenta);
    color: var(--brand-paper);
    transform: translateY(-1px);
  }

  .undo-button:active {
    box-shadow: var(--neu-inset);
    transform: translateY(0);
  }

  .undo-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  .close-button {
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: var(--space-1);
    border-radius: var(--radius-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: color var(--dur-fast) var(--ease-out);
  }

  .close-button:hover {
    color: var(--text-primary);
  }

  .close-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Barra de progreso de cuenta regresiva */
  .progress-track {
    width: 100%;
    height: 3px;
    background-color: var(--divider);
    overflow: hidden;
  }

  .progress-fill {
    width: 100%;
    height: 100%;
    background-color: var(--brand-magenta-soft);
    transform-origin: left center;
    animation-name: progress-drain;
    animation-timing-function: linear;
    animation-fill-mode: forwards;
  }

  @keyframes progress-drain {
    from {
      transform: scaleX(1);
    }
    to {
      transform: scaleX(0);
    }
  }

  :global([data-contrast='high']) .neu-toast-card {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: ficha de contraste con borde nitido */
  :global([data-style='retro-jp']) .neu-toast-card {
    box-shadow: 3px 3px 0 0 var(--shadow-hard);
    border: var(--border-retro);
    border-radius: var(--radius-panel);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }
  :global([data-style='retro-jp']) .neu-toast-card .toast-message {
    color: var(--text-on-contrast);
  }
  :global([data-style='retro-jp']) .undo-button {
    box-shadow: none;
    border: 1.5px solid var(--text-on-contrast);
    border-radius: 999px;
    background-color: transparent;
    color: var(--text-on-contrast);
  }
  :global([data-style='retro-jp']) .undo-button:active {
    box-shadow: none;
    transform: translate(1px, 1px);
  }
  :global([data-style='retro-jp']) .undo-button:focus-visible,
  :global([data-style='retro-jp']) .close-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* B&W: ficha invertida 1px, etiquetas mono */
  :global([data-style='bw']) .neu-toast-card {
    box-shadow: none;
    border: 1px solid var(--surface-contrast);
    border-radius: var(--radius-panel);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    animation: none;
  }
  :global([data-style='bw']) .neu-toast-card .toast-message {
    color: var(--text-on-contrast);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  :global([data-style='bw']) .neu-toast-card .close-button {
    color: var(--text-on-contrast);
    border-radius: 0;
  }
  :global([data-style='bw']) .neu-toast-card .progress-track {
    background-color: transparent;
    border-top: 1px solid var(--text-on-contrast);
    height: 4px;
  }
  :global([data-style='bw']) .neu-toast-card .progress-fill {
    background-color: var(--text-on-contrast);
  }
  :global([data-style='bw']) .undo-button {
    box-shadow: none;
    border: 1px solid var(--text-on-contrast);
    border-radius: 0;
    background-color: transparent;
    color: var(--text-on-contrast);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    transition: none;
  }
  :global([data-style='bw']) .undo-button:hover,
  :global([data-style='bw']) .undo-button:active {
    background-color: var(--text-on-contrast);
    color: var(--surface-contrast);
    box-shadow: none;
    transform: none;
  }
  :global([data-style='bw']) .undo-button:focus-visible,
  :global([data-style='bw']) .close-button:focus-visible {
    box-shadow: var(--glow-active);
  }
</style>
