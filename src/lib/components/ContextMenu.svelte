<script lang="ts">
  import type { Playlist, TrackRow } from '../ipc/types';
  import { queueStore } from '../stores/queue.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    visible?: boolean;
    x?: number;
    y?: number;
    track: TrackRow | null;
    playlists?: Playlist[];
    onPlayNow?: (track: TrackRow) => void;
    onPlayNext?: (track: TrackRow) => void;
    /**
     * WP50: inserta tras lo último insertado con "a continuación". Si no se pasa, el menú
     * usa `queueStore.addAfterLastInserted` directamente.
     */
    onPlayAfterLastInserted?: (track: TrackRow) => void;
    onAddToQueueEnd?: (track: TrackRow) => void;
    onToggleFavorite?: (track: TrackRow) => void;
    onAddToPlaylist?: (track: TrackRow, playlistId: number) => void;
    onEditTrack?: (track: TrackRow) => void;
    /** v5: busca álbum, año, género y portada en Deezer / iTunes. Sin él no se muestra. */
    onLookupMetadata?: (track: TrackRow) => void;
    /** v6: elimina permanentemente el archivo local del PC (con confirmación en la vista). */
    onDeleteFile?: (track: TrackRow) => void;
    /** Valoración vigente de la pista (1..5) o `null`; se marca en el submenú de valoración. */
    currentRating?: number | null;
    /** Asigna 1..5 o quita (`null`) la valoración. Si no se pasa, el submenú no se muestra. */
    onSetRating?: (track: TrackRow, value: number | null) => void;
    onClose?: () => void;
  }

  let {
    visible = false,
    x = 0,
    y = 0,
    track,
    playlists = [],
    onPlayNow,
    onPlayNext,
    onPlayAfterLastInserted,
    onAddToQueueEnd,
    onToggleFavorite,
    onAddToPlaylist,
    onEditTrack,
    onLookupMetadata,
    onDeleteFile,
    currentRating = null,
    onSetRating,
    onClose,
  }: Props = $props();

  function playAfterLastInserted(target: TrackRow) {
    if (onPlayAfterLastInserted) {
      onPlayAfterLastInserted(target);
    } else {
      void queueStore.addAfterLastInserted([target.id]).catch(() => {
        // Sin conexión con el backend la cola simplemente no cambia.
      });
    }
  }

  let showPlaylistsSubmenu = $state(false);
  let showRatingSubmenu = $state(false);
  let menuEl = $state<HTMLDivElement | null>(null);
  let measuredHeight = $state(480);
  let viewportW = $state(typeof window !== 'undefined' ? window.innerWidth : 1280);
  let viewportH = $state(typeof window !== 'undefined' ? window.innerHeight : 720);
  let ratingSubmenuTop = $state(0);
  let playlistsSubmenuTop = $state(0);

  const RATING_CHOICES = [5, 4, 3, 2, 1];

  // Posicionamiento inteligente basado en altura real del menú y viewport actual
  const menuWidth = 230;
  const submenuWidth = 200;
  const edgeMargin = 12;

  $effect(() => {
    if (!visible || !menuEl) return;
    if (typeof window !== 'undefined') {
      viewportW = window.innerWidth;
      viewportH = window.innerHeight;
    }
    // Medir altura real del menú ya montado para evitar recortes en la parte inferior
    const h = menuEl.scrollHeight || menuEl.offsetHeight;
    if (h > 0) {
      measuredHeight = h;
    }
  });

  const posX = $derived.by(() => {
    return Math.max(edgeMargin, Math.min(x, viewportW - menuWidth - edgeMargin));
  });

  const posY = $derived.by(() => {
    const maxHeight = Math.max(160, viewportH - edgeMargin * 2);
    const effectiveH = Math.min(measuredHeight, maxHeight);
    if (y + effectiveH <= viewportH - edgeMargin) {
      return Math.max(edgeMargin, y);
    }
    if (y - effectiveH >= edgeMargin) {
      return y - effectiveH;
    }
    return Math.max(edgeMargin, viewportH - effectiveH - edgeMargin);
  });

  const submenuOpensLeft = $derived(posX + menuWidth + submenuWidth > viewportW - edgeMargin);
  const submenuLeftPx = $derived(
    submenuOpensLeft ? Math.max(edgeMargin, posX - submenuWidth - 4) : posX + menuWidth + 4,
  );

  function calcSubmenuTop(triggerEl: HTMLElement, estHeight: number): number {
    const rect = triggerEl.getBoundingClientRect();
    return Math.max(edgeMargin, Math.min(rect.top, viewportH - estHeight - edgeMargin));
  }

  function handleWindowResize() {
    if (typeof window === 'undefined') return;
    viewportW = window.innerWidth;
    viewportH = window.innerHeight;
  }

  function handleAction(action: () => void) {
    if (!track) return;
    action();
    onClose?.();
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && visible) {
      e.stopPropagation();
      onClose?.();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} onresize={handleWindowResize} />

{#if visible && track}
  <!-- Capa invisible para atrapar clics fuera del menú -->
  <div
    class="menu-backdrop"
    tabindex="-1"
    role="presentation"
    onclick={() => onClose?.()}
    oncontextmenu={(e) => {
      e.preventDefault();
      onClose?.();
    }}
  ></div>

  <!-- Contenedor del menú neumórfico -->
  <div
    bind:this={menuEl}
    class="context-menu-card"
    style="left: {posX}px; top: {posY}px;"
    role="menu"
    tabindex="-1"
    aria-label="Opciones de la pista"
  >
    <!-- Cabecera de contexto breve: Título y artista de la pista -->
    <div class="menu-track-header">
      <span class="track-title-label">{track.title || 'Pista sin título'}</span>
      <span class="track-artist-label">{track.artist || 'Artista desconocido'}</span>
    </div>

    <div class="menu-divider"></div>

    <!-- 1. Reproducir ahora -->
    <button
      type="button"
      class="menu-item-btn"
      role="menuitem"
      onclick={() => handleAction(() => onPlayNow?.(track))}
    >
      <span class="item-icon">
        <Icon name="play" size={15} />
      </span>
      <span class="item-label">Reproducir ahora</span>
    </button>

    <!-- 2. Reproducir a continuación -->
    <button
      type="button"
      class="menu-item-btn"
      role="menuitem"
      onclick={() => handleAction(() => onPlayNext?.(track))}
    >
      <span class="item-icon">
        <Icon name="skip-forward" size={15} />
      </span>
      <span class="item-label">Reproducir a continuación</span>
    </button>

    <!-- 2b. Insertar tras lo último insertado (WP50): encadena varias pistas "a continuación" -->
    <button
      type="button"
      class="menu-item-btn"
      role="menuitem"
      onclick={() => handleAction(() => playAfterLastInserted(track))}
    >
      <span class="item-icon">
        <Icon name="plus" size={15} />
      </span>
      <span class="item-label">Insertar tras lo último insertado</span>
    </button>

    <!-- 3. Añadir al final de la cola -->
    <button
      type="button"
      class="menu-item-btn"
      role="menuitem"
      onclick={() => handleAction(() => onAddToQueueEnd?.(track))}
    >
      <span class="item-icon">
        <Icon name="queue" size={15} />
      </span>
      <span class="item-label">Añadir al final de la cola</span>
    </button>

    <div class="menu-divider"></div>

    <!-- 4. Marcar / Quitar favorito -->
    <button
      type="button"
      class="menu-item-btn"
      role="menuitem"
      onclick={() => handleAction(() => onToggleFavorite?.(track))}
    >
      <span class="item-icon" class:is-fav={track.favorite}>
        <Icon name={track.favorite ? 'heart-fill' : 'heart'} size={15} />
      </span>
      <span class="item-label">
        {track.favorite ? 'Quitar de favoritos' : 'Marcar como favorito'}
      </span>
    </button>

    <!-- 4b. Valoración (v3): submenú con 5..1 estrellas y "sin valoración" -->
    {#if onSetRating}
      <div
        class="submenu-trigger-wrapper"
        role="none"
        onmouseenter={(e) => {
          ratingSubmenuTop = calcSubmenuTop(e.currentTarget, 220);
          showRatingSubmenu = true;
          showPlaylistsSubmenu = false;
        }}
        onmouseleave={() => (showRatingSubmenu = false)}
      >
        <button
          type="button"
          class="menu-item-btn has-submenu"
          role="menuitem"
          aria-haspopup="menu"
          aria-expanded={showRatingSubmenu}
          onclick={(e) => {
            ratingSubmenuTop = calcSubmenuTop(e.currentTarget, 220);
            showRatingSubmenu = !showRatingSubmenu;
          }}
        >
          <span class="item-icon">
            <Icon name="star" size={15} />
          </span>
          <span class="item-label">
            Valoración{currentRating ? ` (${currentRating}/5)` : ''}
          </span>
          <span class="submenu-arrow">
            <Icon name="arrow-down" size={11} />
          </span>
        </button>

        {#if showRatingSubmenu}
          <div
            class="submenu-card"
            class:opens-left={submenuOpensLeft}
            style="left: {submenuLeftPx}px; top: {ratingSubmenuTop}px;"
            role="menu"
            aria-label="Valorar la pista"
          >
            {#each RATING_CHOICES as n (n)}
              <button
                type="button"
                class="submenu-item-btn"
                class:is-current={currentRating === n}
                role="menuitemradio"
                aria-checked={currentRating === n}
                onclick={() => handleAction(() => onSetRating?.(track, n))}
              >
                <span class="rating-stars" aria-hidden="true">{'★'.repeat(n)}</span>
                <span class="pl-name">{n === 1 ? '1 estrella' : `${n} estrellas`}</span>
                {#if currentRating === n}
                  <Icon name="check" size={12} />
                {/if}
              </button>
            {/each}
            <button
              type="button"
              class="submenu-item-btn"
              role="menuitem"
              disabled={!currentRating}
              onclick={() => handleAction(() => onSetRating?.(track, null))}
            >
              <Icon name="close" size={12} />
              <span class="pl-name">Quitar valoración</span>
            </button>
          </div>
        {/if}
      </div>
    {/if}

    <!-- 5. Añadir a playlist (con submenú desplegable) -->
    <div
      class="submenu-trigger-wrapper"
      role="none"
      onmouseenter={(e) => {
        playlistsSubmenuTop = calcSubmenuTop(e.currentTarget, 220);
        showPlaylistsSubmenu = true;
        showRatingSubmenu = false;
      }}
      onmouseleave={() => (showPlaylistsSubmenu = false)}
    >
      <button
        type="button"
        class="menu-item-btn has-submenu"
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={showPlaylistsSubmenu}
        onclick={(e) => {
          playlistsSubmenuTop = calcSubmenuTop(e.currentTarget, 220);
          showPlaylistsSubmenu = !showPlaylistsSubmenu;
        }}
      >
        <span class="item-icon">
          <Icon name="music" size={15} />
        </span>
        <span class="item-label">Añadir a playlist</span>
        <span class="submenu-arrow">
          <Icon name="arrow-down" size={11} />
        </span>
      </button>

      {#if showPlaylistsSubmenu}
        <div
          class="submenu-card"
          class:opens-left={submenuOpensLeft}
          style="left: {submenuLeftPx}px; top: {playlistsSubmenuTop}px;"
          role="menu"
          aria-label="Listas de reproducción disponibles"
        >
          {#if playlists.length === 0}
            <div class="empty-submenu-msg">Sin playlists creadas</div>
          {:else}
            {#each playlists as pl (pl.id)}
              <button
                type="button"
                class="submenu-item-btn"
                role="menuitem"
                onclick={() => handleAction(() => onAddToPlaylist?.(track, pl.id))}
              >
                <span class="playlist-dot"></span>
                <span class="pl-name">{pl.name}</span>
                <span class="pl-count">{pl.trackCount}</span>
              </button>
            {/each}
          {/if}
        </div>
      {/if}
    </div>

    <div class="menu-divider"></div>

    <!-- 6. Editar información (preparado para WP12 drawer) -->
    <button
      type="button"
      class="menu-item-btn edit-action"
      role="menuitem"
      onclick={() => handleAction(() => onEditTrack?.(track))}
    >
      <span class="item-icon">
        <Icon name="sliders" size={15} />
      </span>
      <span class="item-label">Editar información…</span>
    </button>

    {#if onLookupMetadata}
      <button
        type="button"
        class="menu-item-btn"
        role="menuitem"
        onclick={() => handleAction(() => onLookupMetadata?.(track))}
      >
        <span class="item-icon">
          <Icon name="search" size={15} />
        </span>
        <span class="item-label">Buscar metadatos en línea…</span>
      </button>
    {/if}

    {#if onDeleteFile && track.id > 0}
      <div class="menu-divider"></div>
      <button
        type="button"
        class="menu-item-btn danger-action"
        role="menuitem"
        onclick={() => handleAction(() => onDeleteFile?.(track))}
      >
        <span class="item-icon">
          <Icon name="trash" size={15} />
        </span>
        <span class="item-label">Eliminar archivo del PC…</span>
      </button>
    {/if}
  </div>
{/if}

<style>
  .menu-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1000;
    background: transparent;
    cursor: default;
  }

  .context-menu-card {
    position: fixed;
    z-index: 1001;
    width: 230px;
    max-height: calc(100vh - 24px);
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: thin;
    scrollbar-color: var(--divider) transparent;
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-control);
    padding: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: 2px;
    box-sizing: border-box;
    user-select: none;
    outline: none;
    animation: menu-appear var(--dur-fast) var(--ease-out);
  }

  @keyframes menu-appear {
    from {
      opacity: 0;
      transform: scale(0.96) translateY(-4px);
    }
    to {
      opacity: 1;
      transform: scale(1) translateY(0);
    }
  }

  .menu-track-header {
    display: flex;
    flex-direction: column;
    padding: var(--space-2) var(--space-3);
    gap: 2px;
  }

  .track-title-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track-artist-label {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .menu-divider {
    height: 1px;
    background-color: var(--divider);
    margin: var(--space-1) var(--space-2);
  }

  .menu-item-btn {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    padding: var(--space-2) var(--space-3);
    border: none;
    outline: none;
    background: transparent;
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    text-align: left;
    box-sizing: border-box;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .menu-item-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  .menu-item-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .item-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
    transition: color var(--dur-fast) var(--ease-out);
  }

  .menu-item-btn:hover .item-icon {
    color: var(--brand-magenta);
  }

  .item-icon.is-fav {
    color: var(--brand-magenta-soft);
  }

  .menu-item-btn.danger-action,
  .menu-item-btn.danger-action .item-icon {
    color: var(--status-danger);
  }

  .menu-item-btn.danger-action:hover,
  .menu-item-btn.danger-action:hover .item-icon {
    background-color: color-mix(in srgb, var(--status-danger) 14%, transparent);
    color: var(--status-danger);
  }

  .item-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .has-submenu {
    position: relative;
    justify-content: space-between;
  }

  .submenu-arrow {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    transform: rotate(-90deg);
  }

  .submenu-trigger-wrapper {
    position: relative;
    width: 100%;
  }

  /* Submenú desplegable de playlists y valoración (fixed para no recortarse al hacer scroll) */
  .submenu-card {
    position: fixed;
    width: 200px;
    max-height: min(220px, calc(100vh - 24px));
    overflow-y: auto;
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-control);
    padding: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: 2px;
    box-sizing: border-box;
    z-index: 1002;
    animation: menu-appear var(--dur-fast) var(--ease-out);
  }

  .submenu-item-btn {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: var(--space-2) var(--space-3);
    border: none;
    outline: none;
    background: transparent;
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    text-align: left;
    box-sizing: border-box;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .submenu-item-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--brand-magenta-soft);
  }

  .playlist-dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-round);
    background-color: var(--brand-magenta);
    flex-shrink: 0;
  }

  .pl-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pl-count {
    font-family: var(--font-mono);
    font-size: 10px;
    color: var(--text-muted);
  }

  .empty-submenu-msg {
    padding: var(--space-3);
    text-align: center;
    font-size: var(--fs-xs);
    color: var(--text-muted);
    font-style: italic;
  }

  .edit-action:hover {
    color: var(--brand-magenta-soft);
  }

  .rating-stars {
    min-width: 54px;
    font-size: 11px;
    letter-spacing: 1px;
    color: var(--text-accent);
    white-space: nowrap;
  }

  .submenu-item-btn.is-current {
    color: var(--text-primary);
    font-weight: var(--fw-bold);
  }

  .submenu-item-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .submenu-item-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-contrast='high']) .context-menu-card,
  :global([data-contrast='high']) .submenu-card {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: menu modular con borde nitido */
  :global([data-style='retro-jp']) .context-menu-card,
  :global([data-style='retro-jp']) .submenu-card {
    box-shadow: 3px 3px 0 0 var(--shadow-hard);
    border: var(--border-retro);
    border-radius: var(--radius-panel);
    background-color: var(--surface-elevated);
  }
  :global([data-style='retro-jp']) .menu-item-btn,
  :global([data-style='retro-jp']) .submenu-item-btn {
    border-radius: 999px;
  }
  :global([data-style='retro-jp']) .menu-item-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* B&W: menu editorial con marco 1px e inversion binaria en hover */
  :global([data-style='bw']) .context-menu-card,
  :global([data-style='bw']) .submenu-card {
    box-shadow: none;
    border: 1px solid var(--text-primary);
    border-radius: var(--radius-panel);
    background-color: var(--surface);
    animation: none;
  }
  :global([data-style='bw']) .menu-item-btn,
  :global([data-style='bw']) .submenu-item-btn {
    border-radius: 0;
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    transition: none;
  }
  :global([data-style='bw']) .menu-item-btn:hover,
  :global([data-style='bw']) .submenu-item-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }
  :global([data-style='bw']) .menu-item-btn:hover .item-icon,
  :global([data-style='bw']) .menu-item-btn:hover .submenu-arrow,
  :global([data-style='bw']) .submenu-item-btn:hover .pl-count,
  :global([data-style='bw']) .submenu-item-btn:hover .playlist-dot {
    color: var(--text-on-contrast);
  }
  :global([data-style='bw']) .submenu-item-btn:hover .rating-stars {
    color: var(--text-on-contrast);
  }
  :global([data-style='bw']) .playlist-dot {
    border-radius: 0;
  }
  :global([data-style='bw']) .submenu-item-btn:hover .playlist-dot {
    background-color: var(--text-on-contrast);
  }
  :global([data-style='bw']) .menu-item-btn:focus-visible {
    box-shadow: var(--glow-active);
  }
  :global([data-style='bw']) .edit-action:hover {
    color: var(--text-on-contrast);
  }
</style>
