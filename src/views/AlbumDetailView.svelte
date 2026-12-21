<script lang="ts">
  import type { AlbumSummary, TrackDetail, TrackRow } from '../lib/ipc/types';
  import { coverSrc, trackGet } from '../lib/ipc';
  import { formatDuration } from '../lib/mock/data';
  import { formatFileDate } from '../lib/date-filter';
  import Icon from '../lib/components/Icon.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';
  import StarIndicator from '../lib/components/StarIndicator.svelte';

  interface Props {
    albumName: string;
    summary?: AlbumSummary | null;
    tracks: TrackRow[];
    currentTrackId?: number | null;
    isPlaying?: boolean;
    onBack: () => void;
    onSelectArtist: (artist: string) => void;
    onPlayTracks: (
      trackIds: number[],
      startIndex?: number,
      shuffle?: boolean,
    ) => Promise<void> | void;
    onAddToQueue: (trackIds: number[]) => Promise<void> | void;
    onToggleFavorite: (trackId: number) => Promise<void> | void;
    onEditTrack: (trackId: number) => void;
    onChangeCover?: (album: string) => Promise<void> | void;
  }

  let {
    albumName,
    summary = null,
    tracks = [],
    currentTrackId = null,
    isPlaying = false,
    onBack,
    onSelectArtist,
    onPlayTracks,
    onAddToQueue,
    onToggleFavorite,
    onEditTrack,
    onChangeCover,
  }: Props = $props();

  let sampleDetail = $state<TrackDetail | null>(null);

  const sortedTracks = $derived.by(() => {
    return [...tracks].sort((a, b) => {
      const da = a.discNo ?? 1;
      const db = b.discNo ?? 1;
      if (da !== db) return da - db;
      const ta = a.trackNo ?? Number.MAX_SAFE_INTEGER;
      const tb = b.trackNo ?? Number.MAX_SAFE_INTEGER;
      if (ta !== tb) return ta - tb;
      return (a.title ?? '').localeCompare(b.title ?? '');
    });
  });

  const orderedIds = $derived(sortedTracks.map((t) => t.id));

  const discGroups = $derived.by(() => {
    const map = new Map<number, TrackRow[]>();
    for (const t of sortedTracks) {
      const d = t.discNo ?? 1;
      const arr = map.get(d);
      if (arr) arr.push(t);
      else map.set(d, [t]);
    }
    return Array.from(map.entries()).sort((a, b) => a[0] - b[0]);
  });

  const coverPath = $derived(
    summary?.artworkPath ?? sortedTracks.find((t) => t.artworkPath)?.artworkPath ?? null,
  );
  const artistName = $derived(
    summary?.albumArtist ?? sortedTracks[0]?.albumArtist ?? sortedTracks[0]?.artist ?? null,
  );
  const year = $derived(summary?.year ?? sortedTracks.find((t) => t.year)?.year ?? null);
  const totalDurationMs = $derived(
    summary?.durationMs ?? sortedTracks.reduce((acc, t) => acc + (t.durationMs ?? 0), 0),
  );
  const genreLabel = $derived(sortedTracks.find((t) => t.genre)?.genre ?? '—');
  const totalPlays = $derived(sortedTracks.reduce((acc, t) => acc + t.playCount, 0));
  const likedCount = $derived(sortedTracks.filter((t) => t.favorite).length);
  const latestAddedAt = $derived(
    sortedTracks.reduce((max, t) => (t.addedAt > max ? t.addedAt : max), 0),
  );
  const latestPlayedAt = $derived(
    sortedTracks.reduce((max, t) => ((t.lastPlayedAt ?? 0) > max ? (t.lastPlayedAt ?? 0) : max), 0),
  );

  const formatLabel = $derived.by(() => {
    if (!sampleDetail) return '—';
    const parts: string[] = [];
    if (sampleDetail.codec) parts.push(sampleDetail.codec.toUpperCase());
    if (sampleDetail.sampleRate) parts.push(`${(sampleDetail.sampleRate / 1000).toFixed(1)} kHz`);
    if (sampleDetail.bitrate) parts.push(`${sampleDetail.bitrate} kbps`);
    return parts.length > 0 ? parts.join(' · ') : '—';
  });

  $effect(() => {
    const firstId = sortedTracks[0]?.id ?? null;
    if (firstId === null) {
      sampleDetail = null;
      return;
    }
    let cancelled = false;
    void trackGet(firstId)
      .then((detail) => {
        if (!cancelled) sampleDetail = detail;
      })
      .catch(() => {
        if (!cancelled) sampleDetail = null;
      });
    return () => {
      cancelled = true;
    };
  });
</script>

<div class="album-detail-view">
  <div class="detail-top-bar">
    <NeuButton variant="default" size="sm" onclick={onBack} ariaLabel="Volver a Álbumes">
      <Icon name="arrow-left" size={14} />
      <span>Volver a Álbumes</span>
    </NeuButton>
  </div>

  <header class="album-hero">
    <div class="album-cover-wrap">
      {#if coverPath}
        <img src={coverSrc(coverPath)} alt={albumName} class="album-cover" decoding="async" />
      {:else}
        <div class="album-cover cover-fallback">
          <Icon name="disc" size={64} />
        </div>
      {/if}
    </div>

    <div class="album-hero-info">
      <span class="eyebrow">Álbum</span>
      <h1 class="album-title">{albumName}</h1>
      <p class="album-meta">
        {#if artistName}
          <button type="button" class="inline-link" onclick={() => onSelectArtist(artistName)}>
            {artistName}
          </button>
          ·
        {/if}
        {#if year}
          {year} ·
        {/if}
        {sortedTracks.length}
        {sortedTracks.length === 1 ? 'canción' : 'canciones'} ·
        {formatDuration(totalDurationMs)}
      </p>

      <div class="hero-actions">
        <NeuButton
          variant="accent"
          size="sm"
          onclick={() => void onPlayTracks(orderedIds, 0, false)}
          ariaLabel="Reproducir álbum"
        >
          <Icon name="play" size={14} />
          <span>Reproducir</span>
        </NeuButton>
        <NeuButton
          variant="default"
          size="sm"
          onclick={() => void onPlayTracks(orderedIds, 0, true)}
          ariaLabel="Reproducir en aleatorio"
        >
          <Icon name="shuffle" size={14} />
          <span>Aleatorio</span>
        </NeuButton>
        <NeuButton
          variant="default"
          size="sm"
          onclick={() => void onAddToQueue(orderedIds)}
          ariaLabel="Añadir álbum a la cola"
        >
          <Icon name="plus" size={14} />
          <span>Añadir a la cola</span>
        </NeuButton>
        {#if onChangeCover}
          <NeuButton
            variant="default"
            size="sm"
            onclick={() => void onChangeCover(albumName)}
            ariaLabel="Cambiar portada del álbum"
          >
            <Icon name="pencil" size={14} />
            <span>Portada</span>
          </NeuButton>
        {/if}
      </div>
    </div>
  </header>

  <section class="meta-strip" aria-label="Información del álbum">
    <div class="meta-cell">
      <span class="meta-label">Género</span>
      <span class="meta-val">{genreLabel}</span>
    </div>
    <div class="meta-cell">
      <span class="meta-label">Formato</span>
      <span class="meta-val mono-tabular">{formatLabel}</span>
    </div>
    <div class="meta-cell">
      <span class="meta-label">Añadido</span>
      <span class="meta-val mono-tabular">
        {latestAddedAt > 0 ? formatFileDate(latestAddedAt) : '—'}
      </span>
    </div>
    <div class="meta-cell">
      <span class="meta-label">Tu escucha</span>
      <span class="meta-val mono-tabular">
        {totalPlays} repr.{latestPlayedAt > 0 ? ` · últ. ${formatFileDate(latestPlayedAt)}` : ''}
      </span>
    </div>
    <div class="meta-cell">
      <span class="meta-label">Favoritas</span>
      <span class="meta-val mono-tabular">
        {likedCount}
        {likedCount === 1 ? 'canción' : 'canciones'}
      </span>
    </div>
  </section>

  <section class="tracks-panel" aria-label="Lista de pistas del álbum">
    {#each discGroups as [disc, items] (disc)}
      {#if discGroups.length > 1}
        <div class="disc-divider">
          <Icon name="disc" size={14} />
          <span>Disco {disc}</span>
        </div>
      {/if}

      {#each items as track (track.id)}
        {@const flatIndex = orderedIds.indexOf(track.id)}
        {@const isActive = track.id === currentTrackId}
        <div
          class="track-row"
          class:is-active={isActive}
          role="button"
          tabindex="0"
          onclick={() => void onPlayTracks(orderedIds, flatIndex >= 0 ? flatIndex : 0, false)}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              void onPlayTracks(orderedIds, flatIndex >= 0 ? flatIndex : 0, false);
            }
          }}
        >
          <span class="track-no mono-tabular">
            {#if isActive}
              <StarIndicator active={isPlaying} size={16} />
            {:else}
              <span class="track-no-num">{track.trackNo ?? flatIndex + 1}</span>
              <span class="track-no-play" aria-hidden="true">
                <Icon name="play" size={14} />
              </span>
            {/if}
          </span>
          <div class="track-main">
            <span class="track-title" class:is-active={isActive}>{track.title || 'Sin título'}</span
            >
            <span class="track-artist">{track.artist || 'Artista desconocido'}</span>
          </div>
          <div class="track-right">
            <span class="track-plays mono-tabular">
              {track.playCount > 0 ? `${track.playCount} repr.` : ''}
            </span>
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
            <button
              type="button"
              class="row-icon-btn"
              onclick={(e) => {
                e.stopPropagation();
                onEditTrack(track.id);
              }}
              aria-label="Editar información de la pista"
              title="Editar pista"
            >
              <Icon name="pencil" size={13} />
            </button>
            <span class="track-dur mono-tabular">{formatDuration(track.durationMs)}</span>
          </div>
        </div>
      {/each}
    {/each}
  </section>
</div>

<style>
  .album-detail-view {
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

  .album-hero {
    display: flex;
    align-items: flex-end;
    gap: var(--space-6);
    flex-wrap: wrap;
  }

  .album-cover-wrap {
    width: 196px;
    height: 196px;
    flex-shrink: 0;
  }

  .album-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    display: block;
  }

  .cover-fallback {
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: var(--surface-row-hover);
    color: var(--text-muted);
  }

  .album-hero-info {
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

  .album-title {
    margin: 0;
    font-size: var(--fs-2xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    line-height: 1.15;
  }

  .album-meta {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .inline-link {
    background: transparent;
    border: none;
    padding: 0;
    color: var(--text-accent);
    font: inherit;
    font-weight: var(--fw-bold);
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .hero-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }

  .meta-strip {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(145px, 1fr));
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border: 1px solid var(--divider);
  }

  .meta-cell {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .meta-label {
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-muted);
  }

  .meta-val {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
  }

  .tracks-panel {
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    border: 1px solid var(--divider);
    padding: var(--space-3);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .disc-divider {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    margin-top: var(--space-2);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-muted);
    border-bottom: 1px solid var(--divider);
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

  .track-row:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .track-no {
    width: 28px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: var(--fs-xs);
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .track-no-play {
    display: none;
    color: var(--brand-magenta-soft);
  }

  .track-row:hover .track-no-num,
  .track-row:focus-visible .track-no-num {
    display: none;
  }

  .track-row:hover .track-no-play,
  .track-row:focus-visible .track-no-play {
    display: inline-flex;
    align-items: center;
    justify-content: center;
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

  .track-artist {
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

  .track-plays {
    font-size: 11px;
    color: var(--text-muted);
    min-width: 56px;
    text-align: right;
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

  .mono-tabular {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }
</style>
