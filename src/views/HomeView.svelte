<script lang="ts">
  import { onMount } from 'svelte';
  import type {
    AlbumSummary,
    ArtistSummary,
    DailyActivityResult,
    LibraryStorageSummary,
    OnThisDayGroup,
    TopArtist,
    TrackRow,
  } from '../lib/ipc/types';
  import {
    coverSrc,
    discoveryOnThisDay,
    libraryStorageSummary,
    statsDailyActivity,
    statsTopArtists,
    tracksQuery,
  } from '../lib/ipc';
  import { formatDuration } from '../lib/mock/data';
  import Icon from '../lib/components/Icon.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';

  interface Props {
    albums: AlbumSummary[];
    artists: ArtistSummary[];
    totalTracksCount: number;
    onSelectAlbum: (album: string) => void;
    onPlayAlbum: (album: string) => Promise<void> | void;
    onSelectArtist: (artist: string) => void;
    onPlayTrackIds: (trackIds: number[], startIndex?: number) => Promise<void> | void;
    onGoToHistory?: () => void;
    onGoToDiscover?: () => void;
    onGoToWrapped?: () => void;
  }

  let {
    albums = [],
    artists = [],
    totalTracksCount = 0,
    onSelectAlbum,
    onPlayAlbum,
    onSelectArtist,
    onPlayTrackIds,
    onGoToHistory,
    onGoToDiscover,
    onGoToWrapped,
  }: Props = $props();

  let storage = $state<LibraryStorageSummary | null>(null);
  let activity = $state<DailyActivityResult | null>(null);
  let topMonthArtists = $state<TopArtist[]>([]);
  let recentTracks = $state<TrackRow[]>([]);
  let onThisDay = $state<OnThisDayGroup[]>([]);
  let randomIndex = $state(0);

  const randomAlbum = $derived(albums.length > 0 ? albums[randomIndex % albums.length] : null);

  const recentAlbums = $derived.by(() => {
    const seen = new Set<string>();
    const list: {
      album: string;
      artist: string;
      artworkPath: string | null;
      year: number | null;
    }[] = [];
    for (const t of recentTracks) {
      const name = t.album?.trim();
      if (!name || seen.has(name.toLowerCase())) continue;
      seen.add(name.toLowerCase());
      list.push({
        album: name,
        artist: t.albumArtist || t.artist || 'Artista desconocido',
        artworkPath: t.artworkPath,
        year: t.year,
      });
      if (list.length >= 10) break;
    }
    return list;
  });

  const artistAvatarMap = $derived.by(() => {
    const map = new Map<string, string | null>();
    for (const a of artists) {
      map.set(a.artist.toLowerCase(), a.artworkPath);
    }
    return map;
  });

  interface HeatmapCell {
    key: string;
    plays: number;
    level: 0 | 1 | 2 | 3 | 4;
  }

  const heatmapCells = $derived.by<HeatmapCell[]>(() => {
    const totalDays = 182;
    const byDay = new Map<string, number>();
    let maxPlays = 0;
    for (const pt of activity?.days ?? []) {
      byDay.set(pt.day, pt.plays);
      if (pt.plays > maxPlays) maxPlays = pt.plays;
    }
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    const cells: HeatmapCell[] = [];
    for (let i = totalDays - 1; i >= 0; i -= 1) {
      const d = new Date(today.getTime() - i * 86_400_000);
      const yyyy = d.getFullYear();
      const mm = String(d.getMonth() + 1).padStart(2, '0');
      const dd = String(d.getDate()).padStart(2, '0');
      const key = `${yyyy}-${mm}-${dd}`;
      const plays = byDay.get(key) ?? 0;
      let level: 0 | 1 | 2 | 3 | 4 = 0;
      if (plays > 0 && maxPlays > 0) {
        const ratio = plays / maxPlays;
        level = ratio > 0.75 ? 4 : ratio > 0.45 ? 3 : ratio > 0.2 ? 2 : 1;
      }
      cells.push({ key, plays, level });
    }
    return cells;
  });

  const totalHoursLabel = $derived.by(() => {
    const ms = storage?.totalDurationMs ?? 0;
    const hours = ms / 3_600_000;
    return hours >= 10 ? `${hours.toFixed(0)} horas` : `${hours.toFixed(1)} horas`;
  });

  const totalSizeLabel = $derived.by(() => {
    const bytes = storage?.totalBytes ?? 0;
    if (bytes >= 1_073_741_824) return `${(bytes / 1_073_741_824).toFixed(2)} GB`;
    if (bytes >= 1_048_576) return `${(bytes / 1_048_576).toFixed(1)} MB`;
    return `${Math.round(bytes / 1024)} KB`;
  });

  const topCodecs = $derived.by(() => {
    const list = storage?.codecs ?? [];
    const total = storage?.totalTracks || 1;
    return list.slice(0, 3).map((c) => ({
      codec: c.codec,
      pct: Math.max(1, Math.round((c.count / total) * 100)),
    }));
  });

  function rollRandomAlbum() {
    if (albums.length <= 1) return;
    let next = Math.floor(Math.random() * albums.length);
    if (next === randomIndex % albums.length) {
      next = (next + 1) % albums.length;
    }
    randomIndex = next;
  }

  onMount(() => {
    if (albums.length > 0) {
      randomIndex = Math.floor(Math.random() * albums.length);
    }
    const thirtyDaysAgo = Math.floor(Date.now() / 1000) - 30 * 86_400;
    void Promise.allSettled([
      libraryStorageSummary().then((res) => {
        storage = res;
      }),
      statsDailyActivity(182).then((res) => {
        activity = res;
      }),
      statsTopArtists({ from: thirtyDaysAgo, limit: 4 }).then((res) => {
        topMonthArtists = res;
      }),
      tracksQuery({ sort: 'addedAt', dir: 'desc', offset: 0, limit: 48 }).then((res) => {
        recentTracks = res.items;
      }),
      discoveryOnThisDay().then((res) => {
        onThisDay = res;
      }),
    ]);
  });
</script>

<div class="home-view">
  <header class="home-header">
    <div>
      <h1 class="home-title">Inicio</h1>
      <p class="home-subtitle">
        {albums.length.toLocaleString('es-ES')} álbumes ·
        {totalTracksCount.toLocaleString('es-ES')} canciones ·
        {artists.length.toLocaleString('es-ES')} artistas ·
        {totalHoursLabel} de música
      </p>
    </div>
    {#if onGoToDiscover || onGoToWrapped}
      <div class="home-header-actions">
        {#if onGoToDiscover}
          <NeuButton
            variant="default"
            size="sm"
            onclick={onGoToDiscover}
            ariaLabel="Abrir Descubrir"
          >
            <Icon name="sparkle" size={14} />
            <span>Descubrir</span>
          </NeuButton>
        {/if}
        {#if onGoToWrapped}
          <NeuButton variant="default" size="sm" onclick={onGoToWrapped} ariaLabel="Abrir Recap">
            <Icon name="star" size={14} />
            <span>Recap</span>
          </NeuButton>
        {/if}
      </div>
    {/if}
  </header>

  <section class="home-hero" aria-label="Resumen principal">
    <!-- Álbum aleatorio -->
    <div class="home-card random-album-card">
      {#if randomAlbum}
        <div class="random-cover-wrap">
          {#if randomAlbum.artworkPath}
            <img
              src={coverSrc(randomAlbum.artworkPath)}
              alt={randomAlbum.album}
              class="random-cover"
              decoding="async"
            />
          {:else}
            <div class="random-cover cover-fallback">
              <Icon name="disc" size={40} />
            </div>
          {/if}
        </div>
        <div class="random-info">
          <span class="eyebrow">Álbum aleatorio</span>
          <h2 class="random-title" title={randomAlbum.album}>{randomAlbum.album}</h2>
          <p class="random-meta">
            {#if randomAlbum.albumArtist}
              <button
                type="button"
                class="inline-link"
                onclick={() => onSelectArtist(randomAlbum.albumArtist ?? '')}
              >
                {randomAlbum.albumArtist}
              </button>
              ·
            {/if}
            {#if randomAlbum.year}
              {randomAlbum.year} ·
            {/if}
            {randomAlbum.trackCount} canciones · {formatDuration(randomAlbum.durationMs)}
          </p>
          <div class="random-actions">
            <NeuButton
              variant="accent"
              size="sm"
              onclick={() => void onPlayAlbum(randomAlbum.album)}
              ariaLabel="Reproducir álbum aleatorio"
            >
              <Icon name="play" size={14} />
              <span>Reproducir</span>
            </NeuButton>
            <NeuButton
              variant="default"
              size="sm"
              onclick={rollRandomAlbum}
              ariaLabel="Elegir otro álbum aleatorio"
            >
              <Icon name="refresh" size={14} />
              <span>Otro</span>
            </NeuButton>
            <NeuButton
              variant="default"
              size="sm"
              onclick={() => onSelectAlbum(randomAlbum.album)}
              ariaLabel="Abrir álbum"
            >
              <span>Abrir</span>
            </NeuButton>
          </div>
        </div>
      {:else}
        <div class="empty-card-msg">
          <Icon name="disc" size={32} />
          <p>Añade carpetas con música para descubrir un álbum aleatorio aquí.</p>
        </div>
      {/if}
    </div>

    <!-- Actividad de escucha (Heatmap 26 semanas + Top artistas del mes) -->
    <div class="home-card activity-card">
      <div class="card-header-row">
        <h2 class="card-heading">Actividad de escucha</h2>
        <div class="card-header-right">
          {#if activity && activity.currentStreakDays > 0}
            <span class="streak-badge mono-tabular">
              {activity.currentStreakDays}
              {activity.currentStreakDays === 1 ? 'día seguido' : 'días seguidos'}
            </span>
          {/if}
          {#if onGoToHistory}
            <button type="button" class="inline-link small-link" onclick={onGoToHistory}>
              Ver historial
            </button>
          {/if}
        </div>
      </div>

      <div class="heatmap-grid" role="img" aria-label="Mapa de actividad de las últimas 26 semanas">
        {#each heatmapCells as cell (cell.key)}
          <span
            class="hm-cell level-{cell.level}"
            title="{cell.key}: {cell.plays} {cell.plays === 1 ? 'reproducción' : 'reproducciones'}"
          ></span>
        {/each}
      </div>

      {#if topMonthArtists.length > 0}
        <div class="month-artists-block">
          <span class="sub-label">Top artistas este mes</span>
          <div class="month-artists-row">
            {#each topMonthArtists as item (item.artist)}
              {@const artPath = artistAvatarMap.get(item.artist.toLowerCase()) ?? null}
              <button
                type="button"
                class="artist-chip"
                onclick={() => onSelectArtist(item.artist)}
                title="{item.artist} · {item.plays} reproducciones"
              >
                {#if artPath}
                  <img src={coverSrc(artPath)} alt="" class="artist-chip-avatar" decoding="async" />
                {:else}
                  <span class="artist-chip-avatar avatar-fallback">
                    <Icon name="user" size={12} />
                  </span>
                {/if}
                <span class="artist-chip-name">{item.artist}</span>
              </button>
            {/each}
          </div>
        </div>
      {/if}
    </div>
  </section>

  <!-- 4 Tarjetas de métricas de biblioteca -->
  <section class="metrics-grid" aria-label="Métricas de la biblioteca">
    <div class="home-card metric-card">
      <span class="metric-value mono-tabular">{totalHoursLabel}</span>
      <span class="metric-label">de música</span>
    </div>
    <div class="home-card metric-card">
      <span class="metric-value mono-tabular">{totalSizeLabel}</span>
      <span class="metric-label">en disco</span>
    </div>
    <div class="home-card metric-card">
      <span class="metric-value mono-tabular">{storage ? `${storage.losslessPct}%` : '—'}</span>
      <span class="metric-label">sin pérdida (lossless)</span>
    </div>
    <div class="home-card metric-card codec-card">
      {#if topCodecs.length > 0}
        <div class="codec-bar" aria-hidden="true">
          {#each topCodecs as c, idx (c.codec)}
            <div class="codec-seg seg-{idx}" style="width: {c.pct}%"></div>
          {/each}
        </div>
        <span class="codec-legend mono-tabular">
          {topCodecs.map((c) => `${c.codec} ${c.pct}%`).join(' · ')}
        </span>
      {:else}
        <span class="metric-value">—</span>
        <span class="metric-label">formatos</span>
      {/if}
    </div>
  </section>

  <!-- Añadidos recientemente -->
  {#if recentAlbums.length > 0}
    <section class="shelf-section">
      <div class="shelf-header">
        <h2 class="shelf-title">Añadidos recientemente</h2>
        <span class="shelf-sub">Nuevos en tu biblioteca</span>
      </div>
      <div class="shelf-grid">
        {#each recentAlbums as item (item.album)}
          <button
            type="button"
            class="shelf-card"
            onclick={() => onSelectAlbum(item.album)}
            aria-label="Abrir álbum {item.album}"
          >
            <div class="shelf-cover-wrap">
              {#if item.artworkPath}
                <img
                  src={coverSrc(item.artworkPath)}
                  alt={item.album}
                  class="shelf-cover"
                  loading="lazy"
                  decoding="async"
                />
              {:else}
                <div class="shelf-cover cover-fallback">
                  <Icon name="disc" size={32} />
                </div>
              {/if}
            </div>
            <span class="shelf-card-title" title={item.album}>{item.album}</span>
            <span class="shelf-card-sub" title={item.artist}>
              {item.artist}{item.year ? ` · ${item.year}` : ''}
            </span>
          </button>
        {/each}
      </div>
    </section>
  {/if}

  <!-- En este día -->
  {#if onThisDay.length > 0}
    <section class="shelf-section">
      <div class="shelf-header">
        <h2 class="shelf-title">En este día</h2>
        <span class="shelf-sub">Recuerdos de años anteriores</span>
      </div>
      <div class="otd-row">
        {#each onThisDay as group (group.yearsAgo)}
          <div class="home-card otd-card">
            <span class="eyebrow">
              Hace {group.yearsAgo}
              {group.yearsAgo === 1 ? 'año' : 'años'}
            </span>
            <p class="otd-count">
              {group.trackIds.length}
              {group.trackIds.length === 1 ? 'canción' : 'canciones'}
            </p>
            <NeuButton
              variant="default"
              size="sm"
              onclick={() => void onPlayTrackIds(group.trackIds, 0)}
              ariaLabel="Reproducir recuerdos de hace {group.yearsAgo} años"
            >
              <Icon name="play" size={13} />
              <span>Reproducir</span>
            </NeuButton>
          </div>
        {/each}
      </div>
    </section>
  {/if}
</div>

<style>
  .home-view {
    height: 100%;
    overflow-y: auto;
    padding: var(--space-5) var(--space-6) var(--space-7);
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .home-header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .home-header-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .home-title {
    margin: 0;
    font-size: var(--fs-2xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    letter-spacing: -0.02em;
  }

  .home-subtitle {
    margin: var(--space-1) 0 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .home-card {
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    border: 1px solid var(--divider);
    padding: var(--space-5);
    box-sizing: border-box;
  }

  .home-hero {
    display: grid;
    grid-template-columns: minmax(0, 1.05fr) minmax(0, 1.15fr);
    gap: var(--space-4);
  }

  .random-album-card {
    display: flex;
    align-items: center;
    gap: var(--space-5);
  }

  .random-cover-wrap {
    width: 132px;
    height: 132px;
    flex-shrink: 0;
  }

  .random-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: var(--radius-control);
    box-shadow: var(--neu-raised-sm);
    display: block;
  }

  .cover-fallback {
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: var(--surface-row-hover);
    color: var(--text-muted);
  }

  .random-info {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .eyebrow {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-accent);
  }

  .random-title {
    margin: 0;
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .random-meta {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .random-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }

  .inline-link {
    background: transparent;
    border: none;
    padding: 0;
    color: var(--text-accent);
    font: inherit;
    font-weight: var(--fw-medium);
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .small-link {
    font-size: var(--fs-xs);
  }

  .empty-card-msg {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    width: 100%;
    gap: var(--space-2);
    color: var(--text-muted);
    text-align: center;
  }

  .activity-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .card-header-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .card-header-right {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .card-heading {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .streak-badge {
    font-size: 11px;
    font-weight: var(--fw-bold);
    color: var(--text-accent);
    background-color: var(--brand-magenta-subtle);
    padding: 2px var(--space-2);
    border-radius: var(--radius-control);
  }

  .heatmap-grid {
    display: grid;
    grid-auto-flow: column;
    grid-template-rows: repeat(7, 1fr);
    gap: 3px;
  }

  .hm-cell {
    width: 100%;
    aspect-ratio: 1;
    min-width: 8px;
    border-radius: 2px;
    background-color: var(--surface-row-hover);
  }

  .hm-cell.level-1 {
    background-color: color-mix(in srgb, var(--brand-magenta) 28%, var(--surface-row-hover));
  }

  .hm-cell.level-2 {
    background-color: color-mix(in srgb, var(--brand-magenta) 52%, var(--surface-row-hover));
  }

  .hm-cell.level-3 {
    background-color: color-mix(in srgb, var(--brand-magenta) 76%, var(--surface-row-hover));
  }

  .hm-cell.level-4 {
    background-color: var(--brand-magenta);
  }

  .month-artists-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .sub-label {
    font-size: 11px;
    font-weight: var(--fw-medium);
    color: var(--text-muted);
  }

  .month-artists-row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .artist-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 3px var(--space-3) 3px 3px;
    border-radius: var(--radius-control);
    border: 1px solid var(--divider);
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    max-width: 150px;
  }

  .artist-chip:hover {
    border-color: var(--brand-magenta);
  }

  .artist-chip-avatar {
    width: 22px;
    height: 22px;
    border-radius: var(--radius-round);
    object-fit: cover;
    flex-shrink: 0;
  }

  .avatar-fallback {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background-color: var(--surface);
    color: var(--text-muted);
  }

  .artist-chip-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .metrics-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-4);
  }

  .metric-card {
    padding: var(--space-4);
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: var(--space-1);
  }

  .metric-value {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .metric-label {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .codec-bar {
    height: 8px;
    border-radius: var(--radius-control);
    overflow: hidden;
    display: flex;
    gap: 2px;
    background-color: var(--surface-row-hover);
    margin-bottom: var(--space-1);
  }

  .codec-seg.seg-0 {
    background-color: var(--brand-magenta);
  }

  .codec-seg.seg-1 {
    background-color: var(--brand-magenta-soft);
  }

  .codec-seg.seg-2 {
    background-color: var(--text-muted);
  }

  .codec-legend {
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shelf-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .shelf-header {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
  }

  .shelf-title {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .shelf-sub {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .shelf-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(148px, 1fr));
    gap: var(--space-4);
  }

  .shelf-card {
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

  .shelf-card:hover {
    transform: translateY(-2px);
  }

  .shelf-card:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .shelf-cover-wrap {
    width: 100%;
    aspect-ratio: 1;
    margin-bottom: var(--space-2);
  }

  .shelf-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: var(--radius-control);
    display: block;
  }

  .shelf-card-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shelf-card-sub {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    margin-top: 2px;
  }

  .otd-row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-4);
  }

  .otd-card {
    min-width: 180px;
    padding: var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .otd-count {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .mono-tabular {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  @media (max-width: 960px) {
    .home-hero {
      grid-template-columns: 1fr;
    }

    .metrics-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
