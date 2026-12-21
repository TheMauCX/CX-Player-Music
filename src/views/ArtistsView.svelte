<script lang="ts">
  import type { ArtistSummary } from '../lib/ipc/types';
  import { formatDuration } from '../lib/mock/data';
  import { coverSrc } from '../lib/ipc';
  import Icon from '../lib/components/Icon.svelte';
  import VirtualGrid from '../lib/components/VirtualGrid.svelte';

  interface Props {
    artists: ArtistSummary[];
    onSelectArtist: (artist: string) => void;
    onPlayArtist?: (artist: string) => void;
    onChangeCover?: (artist: string) => void;
  }

  let { artists = [], onSelectArtist, onPlayArtist, onChangeCover }: Props = $props();

  let searchQuery = $state('');

  const filteredArtists = $derived(
    searchQuery.trim().length === 0
      ? artists
      : artists.filter((a) => a.artist.toLowerCase().includes(searchQuery.toLowerCase())),
  );

  const resolveArtworkSrc = coverSrc;
</script>

<div class="artists-view-container">
  <!-- Cabecera de la vista -->
  <header class="artists-header">
    <div class="title-block">
      <h1 class="view-title">Artistas</h1>
      <span class="count-badge">{filteredArtists.length} artistas</span>
    </div>

    <!-- Barra de filtro rápido -->
    <div class="search-box">
      <Icon name="search" size={15} class="search-icon" />
      <input
        type="search"
        class="neu-search-input"
        placeholder="Buscar artista…"
        bind:value={searchQuery}
        aria-label="Buscar artistas"
      />
      {#if searchQuery}
        <button
          type="button"
          class="clear-search-btn"
          onclick={() => (searchQuery = '')}
          aria-label="Limpiar búsqueda"
        >
          <Icon name="close" size={13} />
        </button>
      {/if}
    </div>
  </header>

  {#if filteredArtists.length === 0}
    <div class="empty-state">
      <div class="empty-icon-ring">
        <Icon name="user" size={40} />
      </div>
      <h2 class="empty-title">
        {searchQuery ? 'No se encontraron artistas' : 'No hay artistas en la biblioteca'}
      </h2>
      <p class="empty-desc">
        {searchQuery
          ? 'Prueba con otro término de búsqueda.'
          : 'Añade carpetas a la biblioteca para indexar tu colección de artistas.'}
      </p>
    </div>
  {:else}
    <!-- Cuadrícula neumórfica virtualizada de tarjetas de artistas -->
    <VirtualGrid
      items={filteredArtists}
      minColWidth={180}
      gap={24}
      rowHeight={254}
      ariaLabel="Lista de artistas"
    >
      {#snippet children({ item: artist })}
        {@const artworkSrc = resolveArtworkSrc(artist.artworkPath)}
        <div
          class="artist-card"
          role="button"
          tabindex="0"
          onclick={() => onSelectArtist(artist.artist)}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              onSelectArtist(artist.artist);
            }
          }}
          aria-label="{artist.artist}: {artist.trackCount} canciones, {artist.albumCount} álbumes"
        >
          <!-- Avatar circular neumórfico (--neu-inset) -->
          <div class="artist-avatar-frame">
            {#if artworkSrc}
              <img
                src={artworkSrc}
                alt={artist.artist}
                class="artist-avatar-img"
                loading="lazy"
                decoding="async"
              />
            {:else}
              <div class="artist-avatar-placeholder">
                <Icon name="user" size={44} />
              </div>
            {/if}

            {#if onChangeCover}
              <button
                type="button"
                class="cover-edit-btn"
                onclick={(e) => {
                  e.stopPropagation();
                  onChangeCover?.(artist.artist);
                }}
                aria-label="Cambiar imagen de {artist.artist}"
                title="Cambiar imagen"
              >
                <Icon name="pencil" size={13} />
              </button>
            {/if}

            {#if onPlayArtist}
              <button
                type="button"
                class="floating-play-btn"
                onclick={(e) => {
                  e.stopPropagation();
                  onPlayArtist?.(artist.artist);
                }}
                aria-label="Reproducir canciones de {artist.artist}"
                title="Reproducir canciones de {artist.artist}"
              >
                <Icon name="play" size={16} />
              </button>
            {/if}
          </div>

          <!-- Información del Artista -->
          <div class="artist-info">
            <span class="artist-name" title={artist.artist}>{artist.artist}</span>
            <div class="artist-counts-row">
              <span class="count-pill mono-num">
                {artist.albumCount}
                {artist.albumCount === 1 ? 'álbum' : 'álbumes'}
              </span>
              <span class="meta-dot">·</span>
              <span class="count-pill mono-num">
                {artist.trackCount}
                {artist.trackCount === 1 ? 'canción' : 'canciones'}
              </span>
            </div>
            {#if artist.durationMs > 0}
              <span class="artist-duration mono-num">
                {formatDuration(artist.durationMs)} total
              </span>
            {/if}
          </div>
        </div>
      {/snippet}
    </VirtualGrid>
  {/if}
</div>

<style>
  .artists-view-container {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    padding: var(--space-5) var(--space-6) 0;
    box-sizing: border-box;
    overflow: hidden;
    user-select: none;
    background-color: var(--surface);
  }

  .artists-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
    flex-wrap: wrap;
  }

  .title-block {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
  }

  .view-title {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
    letter-spacing: -0.02em;
  }

  .count-badge {
    font-size: var(--fs-xs);
    font-family: var(--font-mono);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .search-box {
    display: flex;
    align-items: center;
    position: relative;
    width: 260px;
  }

  :global(.search-box .search-icon) {
    position: absolute;
    left: var(--space-3);
    color: var(--text-muted);
    pointer-events: none;
  }

  .neu-search-input {
    width: 100%;
    height: 36px;
    padding: 0 var(--space-6) 0 var(--space-6);
    background-color: var(--surface);
    color: var(--text-primary);
    border: none;
    outline: none;
    border-radius: var(--radius-control);
    box-shadow: var(--neu-inset);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    box-sizing: border-box;
  }

  .neu-search-input:focus-visible {
    box-shadow: var(--glow-active);
  }

  .clear-search-btn {
    position: absolute;
    right: var(--space-2);
    background: none;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    padding: var(--space-1);
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-round);
  }

  .clear-search-btn:hover {
    color: var(--text-primary);
  }

  .artist-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    padding: var(--space-4) var(--space-3);
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    cursor: pointer;
    box-sizing: border-box;
    transition: transform var(--dur-fast) var(--ease-out);
    position: relative;
    contain: layout style;
  }

  .artist-card:hover {
    transform: translateY(-2px);
  }

  .artist-card:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  /* Avatar circular con relieve inset */
  .artist-avatar-frame {
    width: 110px;
    height: 110px;
    border-radius: var(--radius-round);
    overflow: hidden;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: var(--space-3);
  }

  .artist-avatar-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .artist-avatar-placeholder {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    background-color: var(--surface-row-hover);
  }

  /* Botón flotante para cambiar la imagen del artista */
  .cover-edit-btn {
    position: absolute;
    left: 4px;
    bottom: 4px;
    width: 30px;
    height: 30px;
    border-radius: var(--radius-round);
    border: none;
    background-color: var(--surface);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    opacity: 0;
    box-shadow: var(--neu-raised-sm);
    transition: opacity var(--dur-normal) var(--ease-out);
  }

  .artist-card:hover .cover-edit-btn,
  .artist-card:focus-within .cover-edit-btn {
    opacity: 1;
  }

  .cover-edit-btn:hover {
    color: var(--brand-magenta);
  }

  .cover-edit-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Botón flotante de play sobre el avatar */
  .floating-play-btn {
    position: absolute;
    right: 4px;
    bottom: 4px;
    width: 34px;
    height: 34px;
    border-radius: var(--radius-round);
    border: none;
    background-color: var(--brand-magenta);
    color: var(--text-primary);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    opacity: 0;
    transform: scale(0.85);
    transition:
      opacity var(--dur-normal) var(--ease-out),
      transform var(--dur-normal) var(--ease-out);
    box-shadow: var(--neu-raised-sm);
  }

  .artist-card:hover .floating-play-btn,
  .artist-card:focus-within .floating-play-btn {
    opacity: 1;
    transform: scale(1);
  }

  .floating-play-btn:hover {
    background-color: var(--brand-magenta-soft);
    transform: scale(1.08);
  }

  .floating-play-btn:active {
    transform: scale(0.95);
  }

  .artist-info {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    width: 100%;
    min-width: 0;
  }

  .artist-name {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    width: 100%;
  }

  .artist-counts-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .count-pill {
    font-size: var(--fs-xs);
  }

  .artist-duration {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    font-family: var(--font-mono);
  }

  .meta-dot {
    opacity: 0.6;
  }

  .mono-num {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  /* Estado vacío */
  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    margin: auto;
    padding: var(--space-7) var(--space-4);
    text-align: center;
  }

  .empty-icon-ring {
    width: 80px;
    height: 80px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    margin-bottom: var(--space-4);
  }

  .empty-title {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0 0 var(--space-2) 0;
  }

  .empty-desc {
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    max-width: 400px;
    margin: 0;
    line-height: 1.5;
  }

  /* Retro JP: tarjetas modulares de artistas con borde arquitectónico y desplazamiento sólido */
  :global([data-style='retro-jp']) .artists-header {
    padding-bottom: var(--space-4);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .view-title {
    font-size: var(--fs-lg);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='retro-jp']) .count-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 10px;
    border-radius: 999px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.04em;
  }

  :global([data-style='retro-jp']) .neu-search-input {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface-elevated);
    border-radius: 999px;
    transition: border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .neu-search-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .clear-search-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .artist-card {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    border-radius: var(--radius-panel);
    box-shadow: none;
    transition:
      transform var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .artist-card:hover {
    transform: translate(-2px, -2px);
    border-color: var(--brand-magenta);
    box-shadow: var(--neu-raised-sm);
  }

  :global([data-style='retro-jp']) .artist-card:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .artist-avatar-frame {
    box-shadow: none;
    border: 2px solid var(--divider);
    background-color: var(--surface);
    transition: border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .artist-card:hover .artist-avatar-frame {
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .cover-edit-btn {
    box-shadow: none;
    border: 1.5px solid var(--divider);
    background-color: var(--surface-elevated);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .cover-edit-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='retro-jp']) .floating-play-btn {
    box-shadow: 2px 2px 0 0 var(--shadow-hard);
    border: 1.5px solid var(--surface);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='retro-jp']) .floating-play-btn:hover {
    background-color: var(--brand-magenta);
    color: var(--surface);
    transform: scale(1.06);
  }

  :global([data-style='retro-jp']) .floating-play-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .artist-counts-row {
    gap: var(--space-1);
    flex-wrap: wrap;
    justify-content: center;
  }

  :global([data-style='retro-jp']) .count-pill {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: 999px;
    padding: 1px 8px;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .meta-dot {
    display: none;
  }

  :global([data-style='retro-jp']) .artist-duration {
    letter-spacing: 0.03em;
  }

  :global([data-style='retro-jp']) .empty-icon-ring {
    box-shadow: none;
    border: var(--border-retro);
    background-color: var(--surface-elevated);
  }

  /* B&W: tarjetas wireframe 0px con borde 1px, inversión binaria en hover y contadores tabulares */
  :global([data-style='bw']) .artists-header {
    padding-bottom: var(--space-4);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .view-title {
    font-family: var(--font-display);
    font-size: 28px;
    font-weight: 800;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    line-height: 1.1;
    -webkit-text-stroke: var(--outline-stroke-width, 1.15px) var(--text-primary);
    -webkit-text-fill-color: transparent;
    color: transparent;
  }

  :global([data-style='bw'][data-contrast='high']) .view-title {
    -webkit-text-stroke: 0px transparent;
    -webkit-text-fill-color: var(--text-primary);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .count-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .neu-search-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .neu-search-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .clear-search-btn {
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .clear-search-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .clear-search-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .artist-card {
    background-color: var(--surface-elevated);
    border: 1px solid var(--divider);
    border-radius: var(--radius-panel);
    box-shadow: none;
    transition: none;
  }

  :global([data-style='bw']) .artist-card:hover {
    transform: none;
    background-color: var(--surface-contrast);
    border-color: var(--surface-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .artist-card:hover .artist-name {
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .artist-card:hover .artist-counts-row,
  :global([data-style='bw']) .artist-card:hover .artist-duration {
    color: var(--text-on-contrast);
    opacity: 0.85;
  }

  :global([data-style='bw']) .artist-card:hover .count-pill {
    background-color: transparent;
    border-color: var(--text-on-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .artist-card:hover .artist-avatar-frame {
    border-color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .artist-card:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .artist-avatar-frame {
    border-radius: var(--radius-sm);
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
  }

  :global([data-style='bw']) .cover-edit-btn {
    border-radius: var(--radius-sm);
    box-shadow: none;
    border: 1px solid var(--border-contrast);
    background-color: var(--surface);
    color: var(--text-primary);
    transition: opacity var(--dur-fast) var(--ease-out);
  }

  :global([data-style='bw']) .cover-edit-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .cover-edit-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .floating-play-btn {
    border-radius: var(--radius-sm);
    box-shadow: none;
    border: 1px solid var(--surface);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    transform: none;
    transition: opacity var(--dur-fast) var(--ease-out);
  }

  :global([data-style='bw']) .artist-card:hover .floating-play-btn,
  :global([data-style='bw']) .artist-card:focus-within .floating-play-btn {
    opacity: 1;
    transform: none;
  }

  :global([data-style='bw']) .floating-play-btn:hover {
    background-color: var(--surface);
    color: var(--text-primary);
    border-color: var(--border-contrast);
    transform: none;
  }

  :global([data-style='bw']) .floating-play-btn:active {
    transform: none;
  }

  :global([data-style='bw']) .floating-play-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .artist-counts-row {
    gap: var(--space-1);
    flex-wrap: wrap;
    justify-content: center;
  }

  :global([data-style='bw']) .count-pill {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 1px 6px;
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  :global([data-style='bw']) .meta-dot {
    display: none;
  }

  :global([data-style='bw']) .artist-duration {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.03em;
  }

  :global([data-style='bw']) .empty-icon-ring {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    background-color: var(--surface-elevated);
    color: var(--text-primary);
  }
</style>
