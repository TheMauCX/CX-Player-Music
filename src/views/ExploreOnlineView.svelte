<script lang="ts">
  import type {
    OnlineAlbum,
    OnlineArtist,
    OnlineStreamEngine,
    OnlineTrack,
  } from '../lib/ipc/types';
  import {
    onlineDownloadTrack,
    onlineGetAlbum,
    onlineGetArtist,
    onlinePlayStream,
    onlineSearch,
  } from '../lib/ipc';
  import { exploreStore, libraryStore, playerStore, settingsStore } from '../lib/stores';
  import type { ExploreFilter } from '../lib/stores';
  import { formatDuration } from '../lib/mock/data';
  import Icon from '../lib/components/Icon.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';
  import NeuIconButton from '../lib/components/NeuIconButton.svelte';
  import NeuInput from '../lib/components/NeuInput.svelte';
  import {
    clearSearchHistory,
    loadSearchHistory,
    pushSearchHistory,
    removeSearchHistoryItem,
  } from '../lib/search-history';

  const ONLINE_SEARCH_HISTORY_KEY = 'cx-search-history-online';

  interface Props {
    onGoToSettings?: () => void;
    onGoToDownloads?: () => void;
  }

  let { onGoToSettings, onGoToDownloads }: Props = $props();

  let searchHistory = $state<string[]>(loadSearchHistory(ONLINE_SEARCH_HISTORY_KEY));
  let searchFocused = $state(false);
  let suggestions = $state<string[]>([]);
  let activeSuggestionIdx = $state(-1);
  let suggestTimer: ReturnType<typeof setTimeout> | null = null;
  let suggestSeq = 0;
  let searching = $state(false);
  let streamingVideoId = $state<string | null>(null);
  let downloadingIds = $state<Set<string>>(new Set());

  const onlineEnabled = $derived(settingsStore.onlineEnabled);
  const currentEngine = $derived<OnlineStreamEngine>(settingsStore.onlineStreamEngine);
  const visibleRecentChips = $derived(searchHistory.slice(0, 5));
  const dropdownItems = $derived.by<{ text: string; kind: 'history' | 'suggest' }[]>(() => {
    const q = exploreStore.query.trim().toLowerCase();
    if (!q) {
      return searchHistory.map((text) => ({ text, kind: 'history' as const }));
    }
    const matchingHistory = searchHistory
      .filter((h) => h.toLowerCase().includes(q))
      .slice(0, 3)
      .map((text) => ({ text, kind: 'history' as const }));
    const seen = new Set(matchingHistory.map((m) => m.text.toLowerCase()));
    const merged: { text: string; kind: 'history' | 'suggest' }[] = [...matchingHistory];
    for (const s of suggestions) {
      if (!seen.has(s.toLowerCase())) {
        seen.add(s.toLowerCase());
        merged.push({ text: s, kind: 'suggest' });
      }
      if (merged.length >= 8) break;
    }
    return merged;
  });
  const showSearchDropdown = $derived(searchFocused && dropdownItems.length > 0);

  function scheduleSuggestions(raw: string) {
    if (suggestTimer) clearTimeout(suggestTimer);
    activeSuggestionIdx = -1;
    const trimmed = raw.trim();
    if (!trimmed || !onlineEnabled) {
      suggestions = [];
      return;
    }
    const seq = ++suggestSeq;
    suggestTimer = setTimeout(() => {
      void onlineSearch(trimmed, 'suggest')
        .then((res) => {
          if (seq !== suggestSeq) return;
          suggestions = res.songs.map((s) => s.title).filter((t) => t.trim().length > 0);
        })
        .catch(() => {
          if (seq === suggestSeq) suggestions = [];
        });
    }, 160);
  }

  $effect(() => {
    return () => {
      if (suggestTimer) clearTimeout(suggestTimer);
    };
  });

  async function loadPersonalizedFeed() {
    if (!onlineEnabled || searching) return;
    searching = true;
    exploreStore.errorMsg = null;
    try {
      // 1. Prioriza tu historial reciente de búsquedas online.
      const recentTerm = searchHistory[0]?.trim();
      if (recentTerm) {
        exploreStore.results = await onlineSearch(recentTerm, 'all');
        exploreStore.feedHeading = `Basado en tu búsqueda: «${recentTerm}»`;
        return;
      }

      // 2. Si no hay historial online, inspírate en un artista de tu biblioteca local.
      const topLocalArtist =
        libraryStore.artists
          .filter((a) => a.artist && a.artist !== 'Desconocido' && a.artist !== 'Unknown Artist')
          .sort((a, b) => b.trackCount - a.trackCount)[0]?.artist ??
        (playerStore.currentTrack?.id && playerStore.currentTrack.id > 0
          ? playerStore.currentTrack.artist
          : null);
      if (topLocalArtist && topLocalArtist.trim()) {
        exploreStore.results = await onlineSearch(topLocalArtist.trim(), 'all');
        exploreStore.feedHeading = `Inspirado en tu biblioteca: ${topLocalArtist.trim()}`;
        return;
      }

      // 3. Respaldo si aún no hay historial ni biblioteca local.
      exploreStore.results = await onlineSearch('', 'explore');
      exploreStore.feedHeading = 'Tendencias y recomendaciones';
    } catch (err) {
      exploreStore.errorMsg = extractErrorMessage(err);
    } finally {
      searching = false;
    }
  }

  async function loadTrendingFeed() {
    if (!onlineEnabled || searching) return;
    searching = true;
    exploreStore.errorMsg = null;
    exploreStore.activeAlbum = null;
    exploreStore.activeArtist = null;
    exploreStore.query = '';
    try {
      exploreStore.results = await onlineSearch('', 'explore');
      exploreStore.feedHeading = 'Tendencias globales';
    } catch (err) {
      exploreStore.errorMsg = extractErrorMessage(err);
    } finally {
      searching = false;
    }
  }

  $effect(() => {
    if (
      onlineEnabled &&
      !exploreStore.loadedInitial &&
      !exploreStore.results &&
      !exploreStore.query.trim()
    ) {
      exploreStore.loadedInitial = true;
      void loadPersonalizedFeed();
    }
  });

  /** Extrae el mensaje legible de errores Tauri (`{ code, message }`), `Error` o strings. */
  function extractErrorMessage(err: unknown): string {
    if (typeof err === 'string') return err;
    if (err instanceof Error && err.message) return err.message;
    if (err && typeof err === 'object') {
      const rec = err as Record<string, unknown>;
      if (typeof rec.message === 'string' && rec.message.trim()) {
        return rec.message;
      }
      if (typeof rec.error === 'string' && rec.error.trim()) {
        return rec.error;
      }
    }
    return 'Error desconocido al comunicar con el servicio online.';
  }

  async function handleSearch(overrideQuery?: string) {
    const q = (overrideQuery ?? exploreStore.query).trim();
    if (!q || !onlineEnabled) return;
    exploreStore.query = q;
    searchFocused = false;
    suggestions = [];
    activeSuggestionIdx = -1;
    searchHistory = pushSearchHistory(ONLINE_SEARCH_HISTORY_KEY, q);
    searching = true;
    exploreStore.errorMsg = null;
    exploreStore.activeAlbum = null;
    exploreStore.activeArtist = null;
    exploreStore.feedHeading = null;
    try {
      exploreStore.results = await onlineSearch(q, exploreStore.filter);
    } catch (err) {
      exploreStore.errorMsg = extractErrorMessage(err);
    } finally {
      searching = false;
    }
  }

  function handleSearchKeyDown(e: KeyboardEvent) {
    if (!showSearchDropdown) return;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      activeSuggestionIdx = (activeSuggestionIdx + 1) % dropdownItems.length;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      activeSuggestionIdx =
        activeSuggestionIdx <= 0 ? dropdownItems.length - 1 : activeSuggestionIdx - 1;
    } else if (e.key === 'Escape') {
      searchFocused = false;
      activeSuggestionIdx = -1;
    } else if (e.key === 'Enter' && activeSuggestionIdx >= 0) {
      e.preventDefault();
      const chosen = dropdownItems[activeSuggestionIdx];
      if (chosen) void handleSearch(chosen.text);
    }
  }

  function handleRemoveHistory(term: string) {
    searchHistory = removeSearchHistoryItem(ONLINE_SEARCH_HISTORY_KEY, term);
  }

  function handleClearHistory() {
    searchHistory = clearSearchHistory(ONLINE_SEARCH_HISTORY_KEY);
  }

  async function handleOpenAlbum(album: OnlineAlbum) {
    searching = true;
    exploreStore.errorMsg = null;
    try {
      const tracks = await onlineGetAlbum(album.browseId);
      exploreStore.activeAlbum = { title: album.title, artist: album.artist, tracks };
    } catch (err) {
      exploreStore.errorMsg = extractErrorMessage(err);
    } finally {
      searching = false;
    }
  }

  async function handleOpenArtist(artist: OnlineArtist) {
    searching = true;
    exploreStore.errorMsg = null;
    try {
      const data = await onlineGetArtist(artist.browseId);
      exploreStore.activeArtist = { name: artist.name, data };
    } catch (err) {
      exploreStore.errorMsg = extractErrorMessage(err);
    } finally {
      searching = false;
    }
  }

  async function handlePlayTrack(track: OnlineTrack, queueList?: OnlineTrack[], index?: number) {
    if (streamingVideoId) return;
    streamingVideoId = track.videoId;
    exploreStore.errorMsg = null;
    exploreStore.notice = null;
    if (queueList && index !== undefined) {
      exploreStore.setOnlineQueue(queueList, index);
    }
    try {
      const res = await onlinePlayStream(track, currentEngine);
      playerStore.setVirtualOnlineTrack(res);
    } catch (err) {
      exploreStore.errorMsg = extractErrorMessage(err);
    } finally {
      streamingVideoId = null;
    }
  }

  async function handleDownloadTrack(track: OnlineTrack) {
    const nextSet = new Set(downloadingIds);
    nextSet.add(track.videoId);
    downloadingIds = nextSet;
    exploreStore.errorMsg = null;
    try {
      await onlineDownloadTrack(track, null);
      exploreStore.notice = `Encolada en Descargas: ${track.title}`;
      setTimeout(() => {
        if (exploreStore.notice?.startsWith('Encolada en Descargas:')) {
          exploreStore.notice = null;
        }
      }, 4000);
    } catch (err) {
      exploreStore.errorMsg = extractErrorMessage(err);
    } finally {
      const doneSet = new Set(downloadingIds);
      doneSet.delete(track.videoId);
      downloadingIds = doneSet;
    }
  }

  function setStreamEngine(engine: OnlineStreamEngine) {
    if (engine === currentEngine) return;
    void settingsStore.update({ onlineStreamEngine: engine });
  }
</script>

{#snippet onlineSongRow(track: OnlineTrack, idx: number, queueList: OnlineTrack[])}
  {@const isLoadingThis = streamingVideoId === track.videoId}
  <div
    class="online-track-row"
    class:is-loading={isLoadingThis}
    role="button"
    tabindex="0"
    onclick={() => void handlePlayTrack(track, queueList, idx)}
    onkeydown={(e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        void handlePlayTrack(track, queueList, idx);
      }
    }}
  >
    <span class="row-index mono-tabular">
      <span class="row-index-num">{idx + 1}</span>
      <span class="row-index-play" aria-hidden="true">
        <Icon name="play" size={14} />
      </span>
    </span>

    <div class="row-thumb">
      {#if track.thumbnailUrl}
        <img src={track.thumbnailUrl} alt={track.title} loading="lazy" />
      {:else}
        <Icon name="music" size={18} />
      {/if}
    </div>

    <div class="row-meta">
      <span class="row-title">
        {track.title}{#if isLoadingThis}
          <span class="loading-tag"> · Cargando stream…</span>
        {/if}
      </span>
      <span class="row-sub">{track.artist}{track.album ? ` · ${track.album}` : ''}</span>
    </div>

    <span class="row-dur mono-tabular"
      >{track.durationMs ? formatDuration(track.durationMs) : '—'}</span
    >

    <div class="row-actions">
      <button
        type="button"
        class="row-icon-btn"
        disabled={downloadingIds.has(track.videoId)}
        onclick={(e) => {
          e.stopPropagation();
          void handleDownloadTrack(track);
        }}
        aria-label="Descargar a biblioteca local"
        title="Descargar e importar a tu biblioteca local"
      >
        <Icon name="download" size={15} />
      </button>
    </div>
  </div>
{/snippet}

<section class="explore-view">
  <header class="explore-header">
    <div class="header-titles">
      <h1>Explorar Online</h1>
      <p class="header-sub">YouTube Music en directo</p>
    </div>

    <div class="header-actions">
      <div class="engine-segment" role="group" aria-label="Motor de streaming activo">
        <button
          type="button"
          class="engine-seg-btn"
          class:is-active={currentEngine === 'innertube'}
          aria-pressed={currentEngine === 'innertube'}
          title="Streaming rápido con InnerTube"
          onclick={() => setStreamEngine('innertube')}
        >
          InnerTube
        </button>
        <button
          type="button"
          class="engine-seg-btn"
          class:is-active={currentEngine === 'ytdlp'}
          aria-pressed={currentEngine === 'ytdlp'}
          title="Respaldo con yt-dlp"
          onclick={() => setStreamEngine('ytdlp')}
        >
          yt-dlp
        </button>
      </div>
      {#if onGoToDownloads}
        <NeuIconButton size="sm" onclick={onGoToDownloads} ariaLabel="Ir a Descargas">
          <Icon name="download" size={15} />
        </NeuIconButton>
      {/if}
    </div>
  </header>

  {#if !onlineEnabled}
    <div class="offline-card">
      <Icon name="cloud-off" size={32} />
      <h2>Modo solo local activo</h2>
      <p>
        Explorar Online está desactivado en tus ajustes: CX Player no realiza ninguna petición de
        red online.
      </p>
      {#if onGoToSettings}
        <NeuButton variant="accent" size="sm" onclick={onGoToSettings} ariaLabel="Abrir Ajustes">
          <span>Activar en Ajustes</span>
        </NeuButton>
      {/if}
    </div>
  {:else}
    <form
      class="search-bar-row"
      onsubmit={(e) => {
        e.preventDefault();
        void handleSearch();
      }}
    >
      <div
        class="search-input-flex"
        onfocusin={() => {
          searchFocused = true;
          if (exploreStore.query.trim()) scheduleSuggestions(exploreStore.query);
        }}
        onfocusout={(e) => {
          const next = e.relatedTarget as Node | null;
          if (!next || !(e.currentTarget as HTMLElement).contains(next)) {
            searchFocused = false;
            activeSuggestionIdx = -1;
          }
        }}
        onkeydown={handleSearchKeyDown}
        role="combobox"
        tabindex="-1"
        aria-expanded={showSearchDropdown}
        aria-haspopup="listbox"
        aria-controls="online-search-suggestions"
      >
        <NeuInput
          value={exploreStore.query}
          placeholder="Buscar canciones, álbumes o artistas…"
          clearable
          ariaLabel="Buscar música online"
          oninput={(v) => {
            exploreStore.query = v;
            scheduleSuggestions(v);
          }}
        >
          <Icon name="search" size={16} />
        </NeuInput>

        {#if showSearchDropdown}
          <div
            id="online-search-suggestions"
            class="online-suggest-dropdown"
            role="listbox"
            aria-label="Sugerencias y búsquedas recientes"
          >
            <div class="suggest-dd-header">
              <span>{exploreStore.query.trim() ? 'Sugerencias' : 'Recientes'}</span>
              {#if !exploreStore.query.trim() && searchHistory.length > 0}
                <button
                  type="button"
                  class="suggest-clear-btn"
                  onmousedown={(e) => e.preventDefault()}
                  onclick={handleClearHistory}
                >
                  Limpiar
                </button>
              {/if}
            </div>
            {#each dropdownItems as item, idx (item.kind + ':' + item.text)}
              <div class="suggest-dd-row" class:is-highlighted={idx === activeSuggestionIdx}>
                <button
                  type="button"
                  role="option"
                  aria-selected={idx === activeSuggestionIdx}
                  class="suggest-dd-item"
                  onmousedown={(e) => e.preventDefault()}
                  onclick={() => void handleSearch(item.text)}
                >
                  <Icon name={item.kind === 'history' ? 'refresh' : 'search'} size={13} />
                  <span>{item.text}</span>
                </button>
                {#if item.kind === 'history'}
                  <button
                    type="button"
                    class="suggest-dd-remove"
                    aria-label="Quitar {item.text} del historial"
                    onmousedown={(e) => e.preventDefault()}
                    onclick={() => handleRemoveHistory(item.text)}
                  >
                    <Icon name="close" size={11} />
                  </button>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </div>
      <NeuButton variant="accent" size="sm" onclick={() => void handleSearch()} ariaLabel="Buscar">
        <span>{searching ? 'Buscando…' : 'Buscar'}</span>
      </NeuButton>
    </form>

    <div class="filter-toolbar">
      <div class="filter-bar" role="tablist" aria-label="Tipo de resultado online">
        {#each [{ id: 'all', label: 'Todo' }, { id: 'songs', label: 'Canciones' }, { id: 'albums', label: 'Álbumes' }, { id: 'artists', label: 'Artistas' }] as tab (tab.id)}
          <button
            type="button"
            role="tab"
            aria-selected={exploreStore.filter === tab.id}
            class="filter-tab"
            class:is-active={exploreStore.filter === tab.id}
            onclick={() => {
              exploreStore.filter = tab.id as ExploreFilter;
              if (exploreStore.query.trim()) void handleSearch();
            }}
          >
            {tab.label}
          </button>
        {/each}
      </div>
      <button
        type="button"
        class="trending-link-btn"
        onclick={() => void loadTrendingFeed()}
        title="Ver tendencias globales de YouTube Music"
      >
        <Icon name="sparkle" size={13} />
        <span>Tendencias</span>
      </button>
    </div>

    {#if visibleRecentChips.length > 0}
      <div class="recent-searches-row" aria-label="Búsquedas recientes">
        <span class="recent-label">Recientes:</span>
        <div class="recent-chips">
          {#each visibleRecentChips as term (term)}
            <div class="recent-chip">
              <button type="button" class="recent-chip-btn" onclick={() => void handleSearch(term)}>
                <Icon name="refresh" size={12} />
                <span>{term}</span>
              </button>
              <button
                type="button"
                class="recent-chip-x"
                aria-label="Quitar {term} del historial"
                onclick={() => handleRemoveHistory(term)}
              >
                <Icon name="close" size={11} />
              </button>
            </div>
          {/each}
        </div>
      </div>
    {/if}

    {#if exploreStore.errorMsg || (playerStore.currentTrack?.id === -1 && playerStore.lastError)}
      <div class="banner banner-error">
        <Icon name="alert-triangle" size={16} />
        <span>{exploreStore.errorMsg ?? playerStore.lastError?.message}</span>
      </div>
    {/if}

    {#if exploreStore.notice}
      <div class="banner banner-info">
        <Icon name="sparkle" size={15} />
        <span>{exploreStore.notice}</span>
      </div>
    {/if}

    <div class="explore-scroll">
      {#if exploreStore.activeAlbum}
        <div class="drill-header">
          <NeuButton
            variant="default"
            size="sm"
            onclick={() => (exploreStore.activeAlbum = null)}
            ariaLabel="Volver a resultados"
          >
            <Icon name="arrow-left" size={14} />
            <span>Volver</span>
          </NeuButton>
          <div>
            <h2>{exploreStore.activeAlbum.title}</h2>
            <p class="muted-line">
              {exploreStore.activeAlbum.artist} · {exploreStore.activeAlbum.tracks.length} pistas
            </p>
          </div>
        </div>
        <div class="track-list">
          {#each exploreStore.activeAlbum.tracks as track, idx (track.videoId)}
            {@render onlineSongRow(track, idx, exploreStore.activeAlbum.tracks)}
          {/each}
        </div>
      {:else if exploreStore.activeArtist}
        <div class="drill-header">
          <NeuButton
            variant="default"
            size="sm"
            onclick={() => (exploreStore.activeArtist = null)}
            ariaLabel="Volver a resultados"
          >
            <Icon name="arrow-left" size={14} />
            <span>Volver</span>
          </NeuButton>
          <div>
            <h2>{exploreStore.activeArtist.name}</h2>
            <p class="muted-line">
              {exploreStore.activeArtist.data.songs.length} canciones · {exploreStore.activeArtist
                .data.albums.length} álbumes
            </p>
          </div>
        </div>

        {#if exploreStore.activeArtist.data.songs.length > 0}
          <h3 class="section-heading">Canciones populares</h3>
          <div class="track-list">
            {#each exploreStore.activeArtist.data.songs as track, idx (track.videoId)}
              {@render onlineSongRow(track, idx, exploreStore.activeArtist.data.songs)}
            {/each}
          </div>
        {/if}

        {#if exploreStore.activeArtist.data.albums.length > 0}
          <h3 class="section-heading">Álbumes</h3>
          <div class="card-grid">
            {#each exploreStore.activeArtist.data.albums as album (album.browseId)}
              <button type="button" class="media-card" onclick={() => void handleOpenAlbum(album)}>
                <div class="card-art">
                  {#if album.thumbnailUrl}
                    <img src={album.thumbnailUrl} alt={album.title} loading="lazy" />
                  {:else}
                    <Icon name="disc" size={32} />
                  {/if}
                </div>
                <span class="card-title">{album.title}</span>
                <span class="card-sub">{album.year ?? album.artist}</span>
              </button>
            {/each}
          </div>
        {/if}
      {:else if exploreStore.results}
        {#if exploreStore.results.songs.length === 0 && exploreStore.results.albums.length === 0 && exploreStore.results.artists.length === 0}
          <div class="empty-hint">
            <p>
              {exploreStore.results.query
                ? `Sin resultados para «${exploreStore.results.query}».`
                : 'No se pudo cargar el feed inicial. Busca una canción o artista arriba.'}
            </p>
          </div>
        {:else}
          {#if exploreStore.results.songs.length > 0}
            <h3 class="section-heading">
              {exploreStore.feedHeading
                ? exploreStore.feedHeading
                : exploreStore.results.query
                  ? `Canciones (${exploreStore.results.songs.length})`
                  : 'Tendencias y recomendaciones'}
            </h3>
            <div class="track-list">
              {#each exploreStore.results.songs as track, idx (track.videoId)}
                {@render onlineSongRow(track, idx, exploreStore.results.songs)}
              {/each}
            </div>
          {/if}

          {#if exploreStore.results.albums.length > 0}
            <h3 class="section-heading">Álbumes ({exploreStore.results.albums.length})</h3>
            <div class="card-grid">
              {#each exploreStore.results.albums as album (album.browseId)}
                <button
                  type="button"
                  class="media-card"
                  onclick={() => void handleOpenAlbum(album)}
                >
                  <div class="card-art">
                    {#if album.thumbnailUrl}
                      <img src={album.thumbnailUrl} alt={album.title} loading="lazy" />
                    {:else}
                      <Icon name="disc" size={32} />
                    {/if}
                  </div>
                  <span class="card-title">{album.title}</span>
                  <span class="card-sub">{album.artist}{album.year ? ` · ${album.year}` : ''}</span>
                </button>
              {/each}
            </div>
          {/if}

          {#if exploreStore.results.artists.length > 0}
            <h3 class="section-heading">Artistas ({exploreStore.results.artists.length})</h3>
            <div class="card-grid">
              {#each exploreStore.results.artists as artist (artist.browseId)}
                <button
                  type="button"
                  class="media-card"
                  onclick={() => void handleOpenArtist(artist)}
                >
                  <div class="card-art is-round">
                    {#if artist.thumbnailUrl}
                      <img src={artist.thumbnailUrl} alt={artist.name} loading="lazy" />
                    {:else}
                      <Icon name="user" size={32} />
                    {/if}
                  </div>
                  <span class="card-title">{artist.name}</span>
                  <span class="card-sub">{artist.subscribers ?? 'Artista'}</span>
                </button>
              {/each}
            </div>
          {/if}
        {/if}
      {:else}
        <div class="empty-hint">
          <Icon name="search" size={32} />
          <p>
            Escribe un artista, canción o álbum arriba para buscar al instante con InnerTube y
            reproducir en streaming o descargar a tu biblioteca local.
          </p>
        </div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .explore-view {
    height: 100%;
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-5);
    overflow: hidden;
    box-sizing: border-box;
  }

  .explore-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .header-titles h1 {
    margin: 0;
    font-size: var(--fs-2xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .header-sub {
    margin: var(--space-1) 0 0;
    font-size: var(--fs-sm);
    color: var(--text-muted);
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .engine-segment {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 3px;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .engine-seg-btn {
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-sm);
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .engine-seg-btn:hover {
    color: var(--text-primary);
  }

  .engine-seg-btn.is-active {
    background-color: var(--surface);
    color: var(--brand-magenta-soft);
    box-shadow: var(--neu-raised-sm);
  }

  .search-bar-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .search-input-flex {
    position: relative;
    flex: 1;
    min-width: 0;
  }

  .online-suggest-dropdown {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    right: 0;
    z-index: 40;
    background-color: var(--surface-elevated);
    border: var(--control-border);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-control);
    padding: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: 2px;
    animation: ui-pop-in var(--dur-fast) var(--ease-out);
  }

  .suggest-dd-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 2px var(--space-2) var(--space-1);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .suggest-clear-btn {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-family: var(--font-sans);
    font-size: 11px;
    cursor: pointer;
    padding: 0 4px;
  }

  .suggest-clear-btn:hover {
    color: var(--text-primary);
  }

  .suggest-dd-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    border-radius: var(--radius-sm);
  }

  .suggest-dd-row:hover,
  .suggest-dd-row.is-highlighted {
    background-color: var(--surface-row-hover);
  }

  .suggest-dd-item {
    flex: 1;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 7px var(--space-2);
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    text-align: left;
    cursor: pointer;
    overflow: hidden;
  }

  .suggest-dd-item span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .suggest-dd-row:hover .suggest-dd-item,
  .suggest-dd-row.is-highlighted .suggest-dd-item {
    color: var(--text-primary);
  }

  .suggest-dd-remove {
    width: 24px;
    height: 24px;
    flex-shrink: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .suggest-dd-remove:hover {
    color: var(--text-primary);
  }

  .filter-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .trending-link-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-control);
    border: none;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-out);
  }

  .trending-link-btn:hover {
    color: var(--brand-magenta-soft);
  }

  /* Selector segmentado con la estética neumórfica oficial de CX Player */
  .filter-bar {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    gap: var(--space-1);
    padding: 3px;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .filter-tab {
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-sm);
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .filter-tab:hover {
    color: var(--text-primary);
  }

  .filter-tab.is-active {
    background-color: var(--surface);
    color: var(--brand-magenta-soft);
    box-shadow: var(--neu-raised-sm);
  }

  :global([data-style='retro-jp']) .filter-bar,
  :global([data-style='bw']) .filter-bar,
  :global([data-style='retro-jp']) .engine-segment,
  :global([data-style='bw']) .engine-segment {
    box-shadow: none;
    border: 1px solid var(--divider);
  }

  :global([data-style='retro-jp']) .filter-tab.is-active,
  :global([data-style='bw']) .filter-tab.is-active,
  :global([data-style='retro-jp']) .engine-seg-btn.is-active,
  :global([data-style='bw']) .engine-seg-btn.is-active {
    box-shadow: none;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  .recent-searches-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: nowrap;
    overflow: hidden;
    min-height: 28px;
  }

  .recent-label {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .recent-chips {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: nowrap;
    overflow-x: auto;
    scrollbar-width: none;
    min-width: 0;
  }

  .recent-chips::-webkit-scrollbar {
    display: none;
  }

  .recent-chip {
    display: inline-flex;
    align-items: center;
    border-radius: var(--radius-control);
    border: var(--control-border);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    overflow: hidden;
  }

  .recent-chip-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    cursor: pointer;
  }

  .recent-chip-btn:hover {
    color: var(--text-primary);
    background-color: var(--surface-row-hover);
  }

  .recent-chip-x {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .recent-chip-x:hover {
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .recent-chip,
  :global([data-style='bw']) .recent-chip {
    box-shadow: none;
    border: 1px solid var(--divider);
  }

  .banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    font-size: var(--fs-xs);
  }

  .banner-error {
    background-color: color-mix(in srgb, var(--danger) 14%, var(--surface));
    color: var(--danger);
    border: 1px solid color-mix(in srgb, var(--danger) 35%, transparent);
  }

  .banner-info {
    background-color: color-mix(in srgb, var(--brand-magenta) 12%, var(--surface));
    color: var(--text-primary);
    border: 1px solid var(--divider);
  }

  .explore-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding-right: var(--space-1);
  }

  .section-heading {
    margin: var(--space-2) 0 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .drill-header {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .drill-header h2 {
    margin: 0;
    font-size: var(--fs-xl);
    color: var(--text-primary);
  }

  .muted-line {
    margin: 2px 0 0;
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .track-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .online-track-row {
    display: grid;
    grid-template-columns: 28px 44px minmax(0, 1fr) 56px auto;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    box-shadow: var(--neu-flat);
    background-color: transparent;
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .online-track-row:hover {
    background-color: var(--surface-row-hover);
  }

  .online-track-row.is-loading {
    background-color: var(--surface-row-active);
  }

  .row-index {
    width: 28px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .row-index-play {
    display: none;
    color: var(--brand-magenta-soft);
  }

  .online-track-row:hover .row-index-num,
  .online-track-row:focus-visible .row-index-num {
    display: none;
  }

  .online-track-row:hover .row-index-play,
  .online-track-row:focus-visible .row-index-play {
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .row-thumb {
    width: 44px;
    height: 44px;
    border-radius: var(--radius-sm);
    overflow: hidden;
    background-color: var(--surface-elevated);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .row-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .row-meta {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .row-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .loading-tag {
    color: var(--brand-magenta-soft);
    font-size: var(--fs-xs);
    font-weight: var(--fw-normal);
  }

  .row-sub {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-dur {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    text-align: right;
  }

  .row-actions {
    display: flex;
    align-items: center;
  }

  .row-icon-btn {
    width: 30px;
    height: 30px;
    border-radius: var(--radius-control);
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .row-icon-btn:hover:not(:disabled) {
    color: var(--text-primary);
    background-color: var(--surface-elevated);
  }

  .row-icon-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .card-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(156px, 1fr));
    gap: var(--space-3);
  }

  .media-card {
    background-color: var(--surface);
    border: var(--control-border);
    box-shadow: var(--neu-raised-sm);
    border-radius: var(--radius-md);
    padding: var(--space-3);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    text-align: left;
    cursor: pointer;
  }

  .media-card:hover {
    background-color: var(--surface-row-hover);
  }

  .card-art {
    width: 100%;
    aspect-ratio: 1;
    border-radius: var(--radius-sm);
    overflow: hidden;
    background-color: var(--surface-elevated);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .card-art.is-round {
    border-radius: var(--radius-round);
  }

  .card-art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .card-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .card-sub {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .offline-card,
  .empty-hint {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    text-align: center;
    color: var(--text-muted);
    max-width: 440px;
    margin: 0 auto;
  }

  .offline-card h2 {
    margin: 0;
    color: var(--text-primary);
    font-size: var(--fs-lg);
  }

  .offline-card p,
  .empty-hint p {
    margin: 0;
    font-size: var(--fs-sm);
    line-height: 1.5;
  }
</style>
