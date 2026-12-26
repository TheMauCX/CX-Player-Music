<script lang="ts">
  import type { TrackRow } from '../lib/ipc/types';
  import { coverSrc, windowClose } from '../lib/ipc';
  import { playerStore } from '../lib/stores';
  import PlayButton from '../lib/components/PlayButton.svelte';
  import NeuIconButton from '../lib/components/NeuIconButton.svelte';
  import Icon from '../lib/components/Icon.svelte';
  import StarIndicator from '../lib/components/StarIndicator.svelte';

  interface Props {
    track: TrackRow | null;
    isPlaying?: boolean;
    isLoading?: boolean;
    positionMs?: number;
    onTogglePlay?: () => void;
    onPrev?: () => void;
    onNext?: () => void;
    onClose?: () => void;
  }

  let {
    track,
    isPlaying = false,
    isLoading = false,
    positionMs = 0,
    onTogglePlay,
    onPrev,
    onNext,
    onClose,
  }: Props = $props();

  const artworkSrc = $derived(coverSrc(track?.artworkPath));
  const durationMs = $derived(
    (track && track.id === playerStore.currentTrack?.id ? playerStore.durationMs : null) ??
      track?.durationMs ??
      0,
  );
  const progressRatio = $derived(
    durationMs > 0 ? Math.max(0, Math.min(1, positionMs / durationMs)) : 0,
  );

  // La sincronización del tamaño de ventana se centraliza en App.svelte para evitar
  // llamadas duplicadas o carreras con los eventos del backend.
  function handleClose() {
    onClose?.();
  }

  async function handleCloseWindow() {
    await windowClose();
  }
</script>

<div class="mini-view-shell">
  <div class="mini-stage">
    <!-- El widget Mini-player exactamente dimensionado a 320x96 px (§4.6) -->
    <div
      class="mini-player-card"
      role="region"
      aria-label="Reproductor compacto"
      data-tauri-drag-region
    >
      <!-- Portada raised -->
      <div class="mini-cover" data-tauri-drag-region>
        {#if artworkSrc}
          <img class="mini-cover-img" src={artworkSrc} alt="" draggable="false" />
        {:else if track?.artist === 'MauCX'}
          <StarIndicator active={isPlaying} size={20} />
        {:else}
          <Icon name="music" size={18} />
        {/if}
      </div>

      <!-- Info del track (título + artista truncados, área de arrastre) -->
      <div class="mini-meta" data-tauri-drag-region>
        <span
          class="mini-title truncate"
          title={track?.title ?? 'Sin reproducción'}
          data-tauri-drag-region
        >
          {track?.title ?? 'Sin reproducción'}
        </span>
        <div class="mini-artist-row" data-tauri-drag-region>
          <span
            class="mini-artist truncate"
            title={track ? track.artist?.trim() || 'Sin artista' : 'Elige una pista'}
            data-tauri-drag-region
          >
            {track ? track.artist?.trim() || 'Sin artista' : 'Elige una pista'}
          </span>
          {#if isLoading}
            <span class="mini-loading-tag">Descargando…</span>
          {/if}
        </div>
      </div>

      <!-- Controles de transporte con PlayButton de tamaño compacto (40px) -->
      <div class="mini-controls">
        <NeuIconButton size="sm" ariaLabel="Pista anterior" onclick={onPrev}>
          <Icon name="skip-back" size={14} />
        </NeuIconButton>

        <PlayButton
          size={40}
          playing={isPlaying}
          loading={isLoading}
          progress={progressRatio}
          onclick={onTogglePlay}
        />

        <NeuIconButton size="sm" ariaLabel="Pista siguiente" onclick={onNext}>
          <Icon name="skip-forward" size={14} />
        </NeuIconButton>
      </div>

      <!-- Botones discretos de restaurar / cerrar ventana en esquina superior derecha -->
      <div class="mini-window-actions">
        <button
          type="button"
          class="mini-expand-btn"
          onclick={handleClose}
          aria-label="Restaurar ventana completa"
          title="Restaurar ventana"
        >
          <Icon name="expand" size={11} />
        </button>
        <button
          type="button"
          class="mini-close-btn"
          onclick={() => void handleCloseWindow()}
          aria-label="Cerrar ventana"
          title="Cerrar"
        >
          <Icon name="close" size={11} />
        </button>
      </div>
    </div>
  </div>
</div>

<style>
  @keyframes mini-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .mini-view-shell {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    background-color: var(--surface);
    box-sizing: border-box;
    overflow: hidden;
    animation: mini-fade-in var(--dur-fast) var(--ease-out);
  }

  @media (prefers-reduced-motion: reduce) {
    .mini-view-shell {
      animation: none;
    }
  }

  .mini-stage {
    flex: 1;
    min-height: 0;
    display: flex;
  }

  /* El widget ocupa por completo la ventana nativa del mini-player (320x96) */
  .mini-player-card {
    position: relative;
    flex: 1;
    min-width: 0;
    background-color: var(--surface);
    padding: var(--space-3) var(--space-4);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    box-sizing: border-box;
    user-select: none;
  }

  .mini-cover {
    width: 48px;
    height: 48px;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--brand-magenta);
    overflow: hidden;
  }

  .mini-cover-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .mini-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .mini-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .mini-artist-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
  }

  .mini-artist {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .mini-loading-tag {
    font-size: 9px;
    font-weight: var(--fw-bold);
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    padding: 0 4px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
  }

  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mini-controls {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    flex-shrink: 0;
  }

  .mini-window-actions {
    position: absolute;
    top: 4px;
    right: 6px;
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }

  .mini-expand-btn,
  .mini-close-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    color: var(--text-muted);
    padding: 2px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-round);
    transition: color var(--dur-fast) var(--ease-out);
  }

  .mini-expand-btn:hover {
    color: var(--text-primary);
  }

  .mini-close-btn:hover {
    color: var(--status-danger);
  }

  .mini-expand-btn:focus-visible,
  .mini-close-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-contrast='high']) .mini-player-card {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: tarjeta compacta 320x96 con borde arquitectónico de 1.5px y alto contraste */
  :global([data-style='retro-jp']) .mini-view-shell {
    background-color: var(--surface);
  }

  :global([data-style='retro-jp']) .mini-player-card {
    background-color: var(--surface-elevated);
    border: 1.5px solid var(--text-secondary);
    border-left: 4px solid var(--brand-magenta);
    padding: var(--space-2) var(--space-3);
    gap: var(--space-2);
  }

  :global([data-style='retro-jp']) .mini-cover {
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: none;
    border: 1.5px solid var(--text-secondary);
  }

  :global([data-style='retro-jp']) .mini-title {
    color: var(--text-primary);
    letter-spacing: -0.01em;
  }

  :global([data-style='retro-jp']) .mini-artist {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .mini-loading-tag {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    background-color: var(--retro-amber);
    color: var(--brand-ink);
    border-radius: var(--radius-control);
    padding: 1px 6px;
  }

  :global([data-style='retro-jp']) .mini-window-actions {
    top: 4px;
    right: 4px;
    gap: 3px;
  }

  :global([data-style='retro-jp']) .mini-expand-btn,
  :global([data-style='retro-jp']) .mini-close-btn {
    width: 20px;
    height: 20px;
    padding: 0;
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-sm);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .mini-expand-btn:hover {
    background-color: var(--brand-magenta);
    color: var(--surface);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .mini-close-btn:hover {
    background-color: var(--status-danger);
    color: var(--surface);
    border-color: var(--status-danger);
  }

  :global([data-style='retro-jp']) .mini-expand-btn:focus-visible,
  :global([data-style='retro-jp']) .mini-close-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .mini-player-card {
    border: 2px solid var(--border-contrast);
    border-left: 4px solid var(--brand-magenta);
  }

  /* B&W: tarjeta compacta 320x96 afilada, borde 1px de alto contraste y botón invertir */
  :global([data-style='bw']) .mini-view-shell {
    background-color: var(--surface);
  }

  :global([data-style='bw']) .mini-player-card {
    background-color: var(--surface);
    border: 1px solid var(--border-contrast);
    border-radius: var(--radius-sm);
    padding: var(--space-2) var(--space-3);
    gap: var(--space-2);
  }

  :global([data-style='bw']) .mini-cover {
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--border-contrast);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .mini-title {
    font-family: var(--font-display);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    letter-spacing: -0.02em;
    text-transform: uppercase;
  }

  :global([data-style='bw']) .mini-artist {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .mini-loading-tag {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-radius: var(--radius-sm);
    padding: 1px 5px;
  }

  :global([data-style='bw']) .mini-window-actions {
    top: 4px;
    right: 4px;
    gap: 2px;
  }

  :global([data-style='bw']) .mini-expand-btn,
  :global([data-style='bw']) .mini-close-btn {
    width: 20px;
    height: 20px;
    padding: 0;
    border: 1px solid var(--border-contrast);
    border-radius: var(--radius-sm);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    transition: none;
  }

  :global([data-style='bw']) .mini-expand-btn:hover,
  :global([data-style='bw']) .mini-close-btn:hover {
    background-color: var(--surface);
    color: var(--text-primary);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .mini-expand-btn:focus-visible,
  :global([data-style='bw']) .mini-close-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw'][data-contrast='high']) .mini-player-card {
    border: 2px solid var(--border-contrast);
  }
</style>
