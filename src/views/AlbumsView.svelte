<script lang="ts">
  import type { AlbumSummary } from '../lib/ipc/types';
  import { formatDuration } from '../lib/mock/data';
  import { coverSrc } from '../lib/ipc';
  import Icon from '../lib/components/Icon.svelte';
  import VirtualGrid from '../lib/components/VirtualGrid.svelte';

  interface Props {
    albums: AlbumSummary[];
    onSelectAlbum: (album: string) => void;
    onPlayAlbum?: (album: string) => void;
    onChangeCover?: (album: string) => void;
  }

  let { albums = [], onSelectAlbum, onPlayAlbum, onChangeCover }: Props = $props();

  let searchQuery = $state('');

  const filteredAlbums = $derived(
    searchQuery.trim().length === 0
      ? albums
      : albums.filter((a) => {
          const q = searchQuery.toLowerCase();
          return (
            a.album.toLowerCase().includes(q) ||
            (a.albumArtist && a.albumArtist.toLowerCase().includes(q))
          );
        }),
  );

  const resolveArtworkSrc = coverSrc;
</script>

<div class="albums-view-container">
  <!-- Cabecera de la vista -->
  <header class="albums-header">
    <div class="title-block">
      <h1 class="view-title">Álbumes</h1>
      <span class="count-badge">{filteredAlbums.length} álbumes</span>
    </div>

    <!-- Barra de filtro rápido -->
    <div class="search-box">
      <Icon name="search" size={15} class="search-icon" />
      <input
        type="search"
        class="neu-search-input"
        placeholder="Buscar álbum o artista…"
        bind:value={searchQuery}
        aria-label="Buscar álbumes"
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

  {#if filteredAlbums.length === 0}
    <div class="empty-state">
      <div class="empty-icon-ring">
        <Icon name="disc" size={40} />
      </div>
      <h2 class="empty-title">
        {searchQuery ? 'No se encontraron álbumes' : 'No hay álbumes en la biblioteca'}
      </h2>
      <p class="empty-desc">
        {searchQuery
          ? 'Prueba con otro término de búsqueda.'
          : 'Añade carpetas a la biblioteca para indexar tus álbumes de música.'}
      </p>
    </div>
  {:else}
    <!-- Cuadrícula neumórfica virtualizada de álbumes -->
    <VirtualGrid
      items={filteredAlbums}
      minColWidth={176}
      gap={24}
      squareExtraHeight={122}
      ariaLabel="Lista de álbumes"
    >
      {#snippet children({ item: album })}
        {@const artworkSrc = resolveArtworkSrc(album.artworkPath)}
        <div
          class="album-card"
          role="button"
          tabindex="0"
          onclick={() => onSelectAlbum(album.album)}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              onSelectAlbum(album.album);
            }
          }}
          aria-label="{album.album} por {album.albumArtist || 'Varios Artistas'}"
          style:--album-accent={album.dominantColor || 'var(--brand-magenta)'}
        >
          <!-- Portada del Álbum con botón flotante de Play -->
          <div class="album-cover-frame">
            {#if artworkSrc}
              <img
                src={artworkSrc}
                alt={album.album}
                class="album-cover-img"
                loading="lazy"
                decoding="async"
              />
            {:else}
              <div class="album-cover-placeholder">
                <Icon name="disc" size={52} />
              </div>
            {/if}

            {#if onChangeCover}
              <button
                type="button"
                class="cover-edit-btn"
                onclick={(e) => {
                  e.stopPropagation();
                  onChangeCover?.(album.album);
                }}
                aria-label="Cambiar portada de {album.album}"
                title="Cambiar portada"
              >
                <Icon name="pencil" size={14} />
              </button>
            {/if}

            {#if onPlayAlbum}
              <button
                type="button"
                class="floating-play-btn"
                onclick={(e) => {
                  e.stopPropagation();
                  onPlayAlbum?.(album.album);
                }}
                aria-label="Reproducir álbum {album.album}"
                title="Reproducir álbum"
              >
                <Icon name="play" size={16} />
              </button>
            {/if}
          </div>

          <!-- Metadatos del Álbum -->
          <div class="album-info">
            <span class="album-name" title={album.album}>{album.album}</span>
            <span class="album-artist" title={album.albumArtist || 'Artista desconocido'}>
              {album.albumArtist || 'Artista desconocido'}
            </span>
            <div class="album-meta-row">
              {#if album.year}
                <span class="album-year mono-num">{album.year}</span>
                <span class="meta-dot">·</span>
              {/if}
              <span class="album-tracks-count mono-num">
                {album.trackCount}
                {album.trackCount === 1 ? 'pista' : 'pistas'}
              </span>
              {#if album.durationMs > 0}
                <span class="meta-dot">·</span>
                <span class="album-duration mono-num">{formatDuration(album.durationMs)}</span>
              {/if}
            </div>
          </div>
        </div>
      {/snippet}
    </VirtualGrid>
  {/if}
</div>

<style>
  .albums-view-container {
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

  .albums-header {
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

  .album-card {
    display: flex;
    flex-direction: column;
    padding: var(--space-3);
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    cursor: pointer;
    box-sizing: border-box;
    transition: transform var(--dur-fast) var(--ease-out);
    position: relative;
    contain: layout style;
  }

  .album-card:hover {
    transform: translateY(-2px);
  }

  .album-card:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .album-cover-frame {
    width: 100%;
    aspect-ratio: 1 / 1;
    border-radius: var(--radius-control);
    overflow: hidden;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .album-cover-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .album-cover-placeholder {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    background-color: var(--surface-row-hover);
  }

  /* Botón flotante para cambiar la portada */
  .cover-edit-btn {
    position: absolute;
    top: var(--space-2);
    right: var(--space-2);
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

  .album-card:hover .cover-edit-btn,
  .album-card:focus-within .cover-edit-btn {
    opacity: 1;
  }

  .cover-edit-btn:hover {
    color: var(--brand-magenta);
  }

  .cover-edit-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Botón flotante de play sobre la portada */
  .floating-play-btn {
    position: absolute;
    right: var(--space-2);
    bottom: var(--space-2);
    width: 38px;
    height: 38px;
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

  .album-card:hover .floating-play-btn,
  .album-card:focus-within .floating-play-btn {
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

  .album-info {
    display: flex;
    flex-direction: column;
    margin-top: var(--space-3);
    gap: var(--space-1);
    min-width: 0;
  }

  .album-name {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .album-artist {
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .album-meta-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    font-size: var(--fs-xs);
    color: var(--text-muted);
    margin-top: var(--space-1);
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

  /* Retro JP: tarjetas modulares con borde arquitectónico y desplazamiento sólido */
  :global([data-style='retro-jp']) .albums-header {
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

  :global([data-style='retro-jp']) .album-card {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    border-radius: var(--radius-panel);
    box-shadow: none;
    transition:
      transform var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .album-card:hover {
    transform: translate(-2px, -2px);
    border-color: var(--brand-magenta);
    box-shadow: var(--neu-raised-sm);
  }

  :global([data-style='retro-jp']) .album-card:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .album-cover-frame {
    border-radius: var(--radius-sm);
    box-shadow: none;
    border: 1.5px solid var(--divider);
    background-color: var(--surface);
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

  :global([data-style='retro-jp']) .album-info {
    padding-top: var(--space-2);
    border-top: 1px solid var(--divider);
  }

  :global([data-style='retro-jp']) .album-meta-row {
    font-family: var(--font-mono);
    letter-spacing: 0.02em;
  }

  :global([data-style='retro-jp']) .album-year {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: 999px;
    padding: 0 6px;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .empty-icon-ring {
    box-shadow: none;
    border: var(--border-retro);
    background-color: var(--surface-elevated);
  }

  /* B&W: tarjetas wireframe 0px con borde 1px e inversión binaria en hover */
  :global([data-style='bw']) .albums-header {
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

  :global([data-style='bw']) .album-card {
    background-color: var(--surface-elevated);
    border: 1px solid var(--divider);
    border-radius: var(--radius-panel);
    box-shadow: none;
    transition: none;
  }

  :global([data-style='bw']) .album-card:hover {
    transform: none;
    background-color: var(--surface-contrast);
    border-color: var(--surface-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .album-card:hover .album-name {
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .album-card:hover .album-artist {
    color: var(--text-on-contrast);
    opacity: 0.85;
  }

  :global([data-style='bw']) .album-card:hover .album-meta-row {
    color: var(--text-on-contrast);
    opacity: 0.78;
  }

  :global([data-style='bw']) .album-card:hover .album-info {
    border-top-color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .album-card:hover .album-year {
    background-color: transparent;
    border-color: var(--text-on-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .album-card:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .album-cover-frame {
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

  :global([data-style='bw']) .album-card:hover .floating-play-btn,
  :global([data-style='bw']) .album-card:focus-within .floating-play-btn {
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

  :global([data-style='bw']) .album-info {
    padding-top: var(--space-2);
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .album-meta-row {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
  }

  :global([data-style='bw']) .album-year {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 0 5px;
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .empty-icon-ring {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    background-color: var(--surface-elevated);
    color: var(--text-primary);
  }
</style>
