<script lang="ts">
  import type { AlbumSummary, ArtistSummary, TrackRow } from '../lib/ipc/types';
  import { coverSrc, discoverySimilar, statsTopArtists } from '../lib/ipc';
  import { formatDuration } from '../lib/mock/data';
  import { formatListenTime } from './StatsView.svelte';
  import Icon from '../lib/components/Icon.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';
  import StarIndicator from '../lib/components/StarIndicator.svelte';

  interface Props {
    artistName: string;
    summary?: ArtistSummary | null;
    tracks: TrackRow[];
    albums: AlbumSummary[];
    currentTrackId?: number | null;
    isPlaying?: boolean;
    onBack: () => void;
    onSelectAlbum: (album: string) => void;
    onPlayTracks: (
      trackIds: number[],
      startIndex?: number,
      shuffle?: boolean,
    ) => Promise<void> | void;
    onToggleFavorite: (trackId: number) => Promise<void> | void;
    onChangeCover?: (artist: string) => Promise<void> | void;
  }

  let {
    artistName,
    summary = null,
    tracks = [],
    albums = [],
    currentTrackId = null,
    isPlaying = false,
    onBack,
    onSelectAlbum,
    onPlayTracks,
    onToggleFavorite,
    onChangeCover,
  }: Props = $props();

  const NOTES_STORAGE_KEY = 'cx-artist-local-notes';

  function loadNote(name: string): string {
    try {
      const raw = localStorage.getItem(NOTES_STORAGE_KEY);
      if (!raw) return '';
      const map = JSON.parse(raw) as Record<string, string>;
      return map[name.toLowerCase()] ?? '';
    } catch {
      return '';
    }
  }

  function saveNote(name: string, text: string) {
    try {
      const raw = localStorage.getItem(NOTES_STORAGE_KEY);
      const map = raw ? (JSON.parse(raw) as Record<string, string>) : {};
      if (text.trim().length === 0) delete map[name.toLowerCase()];
      else map[name.toLowerCase()] = text;
      localStorage.setItem(NOTES_STORAGE_KEY, JSON.stringify(map));
    } catch {
      // Ignora si localStorage no está disponible
    }
  }

  let artistRank = $state<number | null>(null);
  let artistListenedMs = $state<number>(0);
  let noteText = $state('');
  let editingNote = $state(false);
  let radioBusy = $state(false);

  $effect(() => {
    noteText = loadNote(artistName);
    editingNote = false;
  });

  $effect(() => {
    const target = artistName.toLowerCase();
    let cancelled = false;
    void statsTopArtists({ limit: 200 })
      .then((list) => {
        if (cancelled) return;
        const idx = list.findIndex((a) => a.artist.toLowerCase() === target);
        if (idx >= 0) {
          artistRank = idx + 1;
          artistListenedMs = list[idx].listenedMs;
        } else {
          artistRank = null;
          artistListenedMs = 0;
        }
      })
      .catch(() => {
        if (!cancelled) {
          artistRank = null;
          artistListenedMs = 0;
        }
      });
    return () => {
      cancelled = true;
    };
  });

  const allTrackIds = $derived(tracks.map((t) => t.id));
  const totalPlays = $derived(tracks.reduce((acc, t) => acc + t.playCount, 0));
  const totalDurationMs = $derived(
    summary?.durationMs ?? tracks.reduce((acc, t) => acc + (t.durationMs ?? 0), 0),
  );
  const totalHoursLabel = $derived.by(() => {
    const h = totalDurationMs / 3_600_000;
    return h >= 10 ? `${h.toFixed(0)} h` : `${h.toFixed(1)} h`;
  });

  const yearsSpan = $derived.by(() => {
    const yrs = tracks.map((t) => t.year).filter((y): y is number => y !== null && y > 0);
    if (yrs.length === 0) return null;
    const min = Math.min(...yrs);
    const max = Math.max(...yrs);
    return min === max ? `${min}` : `${min} – ${max}`;
  });

  const genresLabel = $derived.by(() => {
    const set = new Set<string>();
    for (const t of tracks) {
      if (t.genre) set.add(t.genre);
      if (set.size >= 3) break;
    }
    return Array.from(set).join(' · ');
  });

  const topTracks = $derived.by(() => {
    return [...tracks]
      .sort((a, b) => b.playCount - a.playCount || (a.title ?? '').localeCompare(b.title ?? ''))
      .slice(0, 5);
  });

  const artistAlbums = $derived.by(() => {
    const albumNames = new Set(
      tracks.map((t) => t.album?.trim().toLowerCase()).filter((v): v is string => Boolean(v)),
    );
    const lowerArtist = artistName.toLowerCase();
    return albums
      .filter(
        (a) =>
          (a.albumArtist && a.albumArtist.toLowerCase() === lowerArtist) ||
          albumNames.has(a.album.toLowerCase()),
      )
      .sort((a, b) => (b.year ?? 0) - (a.year ?? 0) || a.album.localeCompare(b.album));
  });

  const coverPath = $derived(
    summary?.artworkPath ??
      artistAlbums.find((a) => a.artworkPath)?.artworkPath ??
      tracks.find((t) => t.artworkPath)?.artworkPath ??
      null,
  );

  async function handleStartRadio() {
    const anchor = topTracks[0] ?? tracks[0];
    if (!anchor || radioBusy) return;
    radioBusy = true;
    try {
      const similarIds = await discoverySimilar(anchor.id, 24);
      const queue = [anchor.id, ...similarIds.filter((id) => id !== anchor.id)];
      await onPlayTracks(queue, 0, false);
    } catch {
      await onPlayTracks(allTrackIds, 0, true);
    } finally {
      radioBusy = false;
    }
  }

  function handleSaveNote() {
    saveNote(artistName, noteText);
    editingNote = false;
  }
</script>

<div class="artist-detail-view">
  <div class="detail-top-bar">
    <NeuButton variant="default" size="sm" onclick={onBack} ariaLabel="Volver a Artistas">
      <Icon name="arrow-left" size={14} />
      <span>Volver a Artistas</span>
    </NeuButton>
  </div>

  <header class="artist-hero">
    <div class="portrait-wrap">
      {#if coverPath}
        <img src={coverSrc(coverPath)} alt={artistName} class="artist-portrait" decoding="async" />
      {:else}
        <div class="artist-portrait portrait-fallback">
          <Icon name="user" size={64} />
        </div>
      {/if}
    </div>

    <div class="artist-hero-info">
      <span class="eyebrow">Artista</span>
      <h1 class="artist-title">{artistName}</h1>
      <p class="artist-meta">
        {artistAlbums.length}
        {artistAlbums.length === 1 ? 'álbum' : 'álbumes'} ·
        {tracks.length}
        {tracks.length === 1 ? 'canción' : 'canciones'} ·
        {totalHoursLabel}{yearsSpan ? ` · ${yearsSpan}` : ''}
      </p>
      {#if genresLabel}
        <p class="artist-genres">{genresLabel}</p>
      {/if}

      <div class="hero-actions">
        <NeuButton
          variant="accent"
          size="sm"
          onclick={() => void onPlayTracks(allTrackIds, 0, false)}
          ariaLabel="Reproducir todas las pistas del artista"
        >
          <Icon name="play" size={14} />
          <span>Reproducir todo</span>
        </NeuButton>
        <NeuButton
          variant="default"
          size="sm"
          onclick={() => void onPlayTracks(allTrackIds, 0, true)}
          ariaLabel="Reproducir en aleatorio"
        >
          <Icon name="shuffle" size={14} />
          <span>Aleatorio</span>
        </NeuButton>
        <NeuButton
          variant="default"
          size="sm"
          disabled={radioBusy || tracks.length === 0}
          onclick={() => void handleStartRadio()}
          ariaLabel="Iniciar radio similar"
        >
          <Icon name="sparkle" size={14} />
          <span>Radio similar</span>
        </NeuButton>
        {#if onChangeCover}
          <NeuButton
            variant="default"
            size="sm"
            onclick={() => void onChangeCover(artistName)}
            ariaLabel="Cambiar foto del artista"
          >
            <Icon name="pencil" size={14} />
            <span>Imagen</span>
          </NeuButton>
        {/if}
      </div>
    </div>
  </header>

  <!-- Nota local / Acerca de -->
  <section class="panel-card about-card">
    <div class="about-header">
      <h2 class="section-heading">Acerca de</h2>
      <button type="button" class="inline-action" onclick={() => (editingNote = !editingNote)}>
        {editingNote ? 'Cancelar' : 'Editar nota'}
      </button>
    </div>
    {#if editingNote}
      <textarea
        class="note-textarea"
        rows="3"
        placeholder="Escribe una nota local sobre este artista (se guarda solo en tu equipo)…"
        bind:value={noteText}
      ></textarea>
      <div class="note-actions">
        <NeuButton variant="accent" size="sm" onclick={handleSaveNote}>Guardar nota</NeuButton>
      </div>
    {:else}
      <p class="about-text">
        {noteText.trim().length > 0
          ? noteText
          : 'Sin nota todavía. Todo funciona sin conexión: puedes añadir una nota personal cuando quieras.'}
      </p>
    {/if}
  </section>

  <!-- Estadísticas del artista -->
  <section class="panel-card stats-strip" aria-label="Estadísticas de escucha del artista">
    <div class="kpi-item">
      <span class="kpi-val mono-tabular">{totalPlays.toLocaleString('es-ES')}</span>
      <span class="kpi-lbl">reproducciones</span>
    </div>
    <div class="kpi-item">
      <span class="kpi-val mono-tabular">{formatListenTime(artistListenedMs)}</span>
      <span class="kpi-lbl">tiempo escuchado</span>
    </div>
    <div class="kpi-item">
      <span class="kpi-val mono-tabular accent-val">{artistRank ? `#${artistRank}` : '—'}</span>
      <span class="kpi-lbl">entre tus artistas</span>
    </div>
    <div class="kpi-item">
      <span class="kpi-val mono-tabular">{tracks.filter((t) => t.favorite).length}</span>
      <span class="kpi-lbl">favoritas</span>
    </div>
  </section>

  <!-- Más reproducidas -->
  {#if topTracks.length > 0}
    <section class="section-block">
      <h2 class="section-title">Más reproducidas</h2>
      <div class="panel-card tracks-panel">
        {#each topTracks as track, idx (track.id)}
          {@const isActive = track.id === currentTrackId}
          <div
            class="track-row"
            class:is-active={isActive}
            role="button"
            tabindex="0"
            onclick={() =>
              void onPlayTracks(
                topTracks.map((t) => t.id),
                idx,
                false,
              )}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                void onPlayTracks(
                  topTracks.map((t) => t.id),
                  idx,
                  false,
                );
              }
            }}
          >
            <span class="track-rank mono-tabular">
              {#if isActive}
                <StarIndicator active={isPlaying} size={16} />
              {:else}
                <span class="track-rank-num">{idx + 1}</span>
                <span class="track-rank-play" aria-hidden="true">
                  <Icon name="play" size={14} />
                </span>
              {/if}
            </span>
            <div class="track-thumb-wrap">
              {#if track.artworkPath}
                <img
                  src={coverSrc(track.artworkPath)}
                  alt=""
                  class="track-thumb"
                  decoding="async"
                />
              {:else}
                <div class="track-thumb thumb-fallback">
                  <Icon name="music" size={14} />
                </div>
              {/if}
            </div>
            <div class="track-main">
              <span class="track-title" class:is-active={isActive}>
                {track.title || 'Sin título'}
              </span>
              <span class="track-sub">
                {track.playCount}
                {track.playCount === 1 ? 'reproducción' : 'reproducciones'}
                {track.album ? ` · ${track.album}` : ''}
              </span>
            </div>
            <div class="track-right">
              <button
                type="button"
                class="row-icon-btn"
                class:is-fav={track.favorite}
                onclick={(e) => {
                  e.stopPropagation();
                  void onToggleFavorite(track.id);
                }}
                aria-label={track.favorite ? 'Quitar de favoritos' : 'Añadir a favoritos'}
              >
                <Icon name={track.favorite ? 'heart-fill' : 'heart'} size={14} />
              </button>
              <span class="track-dur mono-tabular">{formatDuration(track.durationMs)}</span>
            </div>
          </div>
        {/each}
      </div>
    </section>
  {/if}

  <!-- Discografía -->
  {#if artistAlbums.length > 0}
    <section class="section-block">
      <h2 class="section-title">Discografía</h2>
      <div class="discography-grid">
        {#each artistAlbums as al (al.album)}
          <button
            type="button"
            class="album-card"
            onclick={() => onSelectAlbum(al.album)}
            aria-label="Abrir álbum {al.album}"
          >
            <div class="album-card-cover-wrap">
              {#if al.artworkPath}
                <img
                  src={coverSrc(al.artworkPath)}
                  alt={al.album}
                  class="album-card-cover"
                  loading="lazy"
                  decoding="async"
                />
              {:else}
                <div class="album-card-cover thumb-fallback">
                  <Icon name="disc" size={32} />
                </div>
              {/if}
            </div>
            <span class="album-card-title" title={al.album}>{al.album}</span>
            <span class="album-card-sub">
              {al.year ?? '—'} · {al.trackCount}
              {al.trackCount === 1 ? 'pista' : 'pistas'}
            </span>
          </button>
        {/each}
      </div>
    </section>
  {/if}
</div>

<style>
  .artist-detail-view {
    height: 100%;
    overflow-y: auto;
    padding: var(--space-4) var(--space-6) var(--space-7);
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .detail-top-bar {
    display: flex;
    align-items: center;
  }

  .artist-hero {
    display: flex;
    align-items: flex-end;
    gap: var(--space-6);
    flex-wrap: wrap;
  }

  .portrait-wrap {
    width: 176px;
    height: 176px;
    flex-shrink: 0;
  }

  .artist-portrait {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: var(--radius-round);
    box-shadow: var(--neu-raised);
    display: block;
  }

  .portrait-fallback,
  .thumb-fallback {
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: var(--surface-row-hover);
    color: var(--text-muted);
  }

  .artist-hero-info {
    flex: 1;
    min-width: 240px;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .eyebrow {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--text-accent);
  }

  .artist-title {
    margin: 0;
    font-size: var(--fs-2xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    line-height: 1.15;
  }

  .artist-meta,
  .artist-genres {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .artist-genres {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .hero-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }

  .panel-card {
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    border: 1px solid var(--divider);
    padding: var(--space-4) var(--space-5);
    box-sizing: border-box;
  }

  .about-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .about-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .section-heading {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .inline-action {
    border: none;
    background: transparent;
    color: var(--text-accent);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
  }

  .about-text {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .note-textarea {
    width: 100%;
    padding: var(--space-3);
    border-radius: var(--radius-control);
    border: 1px solid var(--divider);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    resize: vertical;
    box-sizing: border-box;
  }

  .note-actions {
    display: flex;
    justify-content: flex-end;
  }

  .stats-strip {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
    gap: var(--space-4);
  }

  .kpi-item {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .kpi-val {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .accent-val {
    color: var(--text-accent);
  }

  .kpi-lbl {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .section-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .section-title {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .tracks-panel {
    padding: var(--space-3);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .track-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    box-shadow: var(--neu-flat);
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .track-row:hover {
    background-color: var(--surface-row-hover);
  }

  .track-row.is-active {
    background-color: var(--surface-row-active);
  }

  .track-rank {
    width: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: var(--fs-xs);
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .track-rank-play {
    display: none;
    color: var(--brand-magenta-soft);
  }

  .track-row:hover .track-rank-num,
  .track-row:focus-visible .track-rank-num {
    display: none;
  }

  .track-row:hover .track-rank-play,
  .track-row:focus-visible .track-rank-play {
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .track-thumb-wrap {
    width: 36px;
    height: 36px;
    flex-shrink: 0;
  }

  .track-thumb {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: var(--radius-sm);
    display: block;
  }

  .track-main {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .track-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track-title.is-active {
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .track-sub {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track-right {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-shrink: 0;
  }

  .track-dur {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    min-width: 44px;
    text-align: right;
  }

  .row-icon-btn {
    border: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: var(--space-1);
    border-radius: var(--radius-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .row-icon-btn:hover,
  .row-icon-btn.is-fav {
    color: var(--brand-magenta);
  }

  .discography-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(154px, 1fr));
    gap: var(--space-4);
  }

  .album-card {
    display: flex;
    flex-direction: column;
    text-align: left;
    padding: var(--space-3);
    border-radius: var(--radius-panel);
    border: 1px solid var(--divider);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    cursor: pointer;
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .album-card:hover {
    transform: translateY(-2px);
  }

  .album-card-cover-wrap {
    width: 100%;
    aspect-ratio: 1;
    margin-bottom: var(--space-2);
  }

  .album-card-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: var(--radius-control);
    display: block;
  }

  .album-card-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .album-card-sub {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .mono-tabular {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }
</style>
