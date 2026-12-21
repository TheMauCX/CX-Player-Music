<script module lang="ts">
  import type { GenreSummary } from '../lib/ipc/types';

  export type GenreSort = 'name' | 'tracks';

  /** Duración acumulada legible: "3 h 12 min" o "42 min". */
  export function formatTotalDuration(ms: number): string {
    const totalMinutes = Math.max(0, Math.round(ms / 60_000));
    const hours = Math.floor(totalMinutes / 60);
    return hours > 0 ? `${hours} h ${totalMinutes % 60} min` : `${totalMinutes} min`;
  }

  /** Filtra por texto (sin acentos ni mayúsculas) y ordena por nombre o por número de pistas. */
  export function filterAndSortGenres(
    genres: GenreSummary[],
    query: string,
    sort: GenreSort,
  ): GenreSummary[] {
    const norm = (s: string) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();
    const q = norm(query.trim());
    const list = q ? genres.filter((g) => norm(g.genre).includes(q)) : [...genres];
    return list.sort((a, b) =>
      sort === 'tracks'
        ? b.trackCount - a.trackCount || a.genre.localeCompare(b.genre)
        : a.genre.localeCompare(b.genre),
    );
  }
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import { coverSrc } from '../lib/ipc';
  import { libraryStore } from '../lib/stores';
  import Icon from '../lib/components/Icon.svelte';
  import VirtualGrid from '../lib/components/VirtualGrid.svelte';

  interface Props {
    onSelectGenre: (genre: string) => void;
    onPlayGenre?: (genre: string) => void;
  }

  let { onSelectGenre, onPlayGenre }: Props = $props();

  let searchQuery = $state('');
  let sort = $state<GenreSort>('name');
  let isLoading = $state(true);
  let loadError = $state<string | null>(null);

  const visibleGenres = $derived(filterAndSortGenres(libraryStore.genres, searchQuery, sort));

  onMount(() => {
    void libraryStore
      .loadGenres()
      .catch((err: unknown) => {
        loadError = (err as Error)?.message || 'No se pudieron cargar los géneros.';
      })
      .finally(() => {
        isLoading = false;
      });
  });
</script>

<div class="genres-view-container">
  <header class="genres-header">
    <div class="title-block">
      <h1 class="view-title">Géneros</h1>
      <span class="count-badge">{visibleGenres.length} géneros</span>
    </div>

    <div class="header-tools">
      <div class="sort-toggle" role="group" aria-label="Ordenar géneros">
        <button
          type="button"
          class="sort-btn"
          class:is-active={sort === 'name'}
          aria-pressed={sort === 'name'}
          onclick={() => (sort = 'name')}
        >
          A-Z
        </button>
        <button
          type="button"
          class="sort-btn"
          class:is-active={sort === 'tracks'}
          aria-pressed={sort === 'tracks'}
          onclick={() => (sort = 'tracks')}
        >
          Más pistas
        </button>
      </div>

      <div class="search-box">
        <Icon name="search" size={15} class="search-icon" />
        <input
          type="search"
          class="neu-search-input"
          placeholder="Buscar género…"
          bind:value={searchQuery}
          aria-label="Buscar géneros"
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
    </div>
  </header>

  {#if loadError}
    <div class="empty-state" role="alert">
      <div class="empty-icon-ring"><Icon name="alert-triangle" size={36} /></div>
      <h2 class="empty-title">No se pudieron cargar los géneros</h2>
      <p class="empty-desc">{loadError}</p>
    </div>
  {:else if isLoading && libraryStore.genres.length === 0}
    <div class="empty-state" role="status">
      <p class="empty-desc">Cargando géneros…</p>
    </div>
  {:else if visibleGenres.length === 0}
    <div class="empty-state">
      <div class="empty-icon-ring"><Icon name="tag" size={36} /></div>
      <h2 class="empty-title">
        {searchQuery ? 'No se encontraron géneros' : 'No hay géneros en la biblioteca'}
      </h2>
      <p class="empty-desc">
        {searchQuery
          ? 'Prueba con otro término de búsqueda.'
          : 'Los géneros aparecen cuando las pistas tienen esa etiqueta.'}
      </p>
    </div>
  {:else}
    <VirtualGrid
      items={visibleGenres}
      minColWidth={180}
      gap={24}
      rowHeight={254}
      ariaLabel="Lista de géneros"
    >
      {#snippet children({ item: genre })}
        {@const artworkSrc = coverSrc(genre.artworkPath)}
        <div
          class="genre-card"
          role="button"
          tabindex="0"
          onclick={() => onSelectGenre(genre.genre)}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              onSelectGenre(genre.genre);
            }
          }}
          aria-label="{genre.genre}: {genre.trackCount} canciones"
        >
          <div class="genre-cover-frame">
            {#if artworkSrc}
              <img
                src={artworkSrc}
                alt=""
                class="genre-cover-img"
                loading="lazy"
                decoding="async"
              />
            {:else}
              <div class="genre-cover-placeholder"><Icon name="tag" size={36} /></div>
            {/if}

            {#if onPlayGenre}
              <button
                type="button"
                class="floating-play-btn"
                onclick={(e) => {
                  e.stopPropagation();
                  onPlayGenre?.(genre.genre);
                }}
                aria-label="Reproducir el género {genre.genre}"
                title="Reproducir el género {genre.genre}"
              >
                <Icon name="play" size={16} />
              </button>
            {/if}
          </div>

          <div class="genre-info">
            <span class="genre-name" title={genre.genre}>{genre.genre}</span>
            <span class="genre-meta mono-num">
              {genre.trackCount.toLocaleString('es-ES')}
              {genre.trackCount === 1 ? 'canción' : 'canciones'}
            </span>
            {#if genre.durationMs > 0}
              <span class="genre-meta mono-num">{formatTotalDuration(genre.durationMs)} total</span>
            {/if}
          </div>
        </div>
      {/snippet}
    </VirtualGrid>
  {/if}
</div>

<style>
  .genres-view-container {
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

  .genres-header {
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
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .header-tools {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .sort-toggle {
    display: inline-flex;
    gap: var(--space-1);
  }

  .sort-btn {
    padding: var(--space-1) var(--space-3);
    border: var(--control-border);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
  }

  .sort-btn.is-active {
    box-shadow: var(--neu-inset);
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .sort-btn:focus-visible,
  .genre-card:focus-visible,
  .floating-play-btn:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .search-box {
    display: flex;
    align-items: center;
    position: relative;
    width: 240px;
  }

  :global(.genres-view-container .search-box .search-icon) {
    position: absolute;
    left: var(--space-3);
    color: var(--text-secondary);
    pointer-events: none;
  }

  .neu-search-input {
    width: 100%;
    height: 36px;
    padding: 0 var(--space-6);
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
    color: var(--text-secondary);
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

  .genre-card {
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
    position: relative;
    contain: layout style;
  }

  .genre-cover-frame {
    width: 110px;
    height: 110px;
    border-radius: var(--radius-control);
    overflow: hidden;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: var(--space-3);
  }

  .genre-cover-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .genre-cover-placeholder {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    background-color: var(--surface-row-hover);
  }

  .floating-play-btn {
    position: absolute;
    right: 4px;
    bottom: 4px;
    width: 34px;
    height: 34px;
    border-radius: var(--radius-round);
    border: none;
    background-color: var(--brand-magenta);
    color: var(--surface);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    opacity: 0;
    transition: opacity var(--dur-normal) var(--ease-out);
  }

  .genre-card:hover .floating-play-btn,
  .genre-card:focus-within .floating-play-btn {
    opacity: 1;
  }

  .genre-info {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    width: 100%;
    min-width: 0;
  }

  .genre-name {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    width: 100%;
  }

  .genre-meta {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .mono-num {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .empty-state {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    text-align: center;
    padding: var(--space-7) var(--space-5);
  }

  .empty-icon-ring {
    width: 84px;
    height: 84px;
    border-radius: var(--radius-round);
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    color: var(--text-secondary);
  }

  .empty-title {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .empty-desc {
    margin: 0;
    max-width: 380px;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  :global([data-contrast='high']) .genre-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .sort-btn {
    box-shadow: none;
    border-color: var(--text-secondary);
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .sort-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='retro-jp']) .genre-card {
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .genre-name,
  :global([data-style='retro-jp']) .count-badge {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  :global([data-style='bw']) .sort-btn {
    box-shadow: none;
    border: 1px solid var(--divider);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .sort-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .genre-card {
    background-color: var(--surface);
  }

  :global([data-style='bw']) .genre-name,
  :global([data-style='bw']) .count-badge {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .view-title {
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
</style>
