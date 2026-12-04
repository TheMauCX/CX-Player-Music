<script module lang="ts">
  import { WRAPPED_MAX_YEARS } from './WrappedView.svelte';

  /** "Hace 1 año" / "Hace N años" a partir de `OnThisDayGroup.yearsAgo`. */
  export function yearsAgoLabel(yearsAgo: number): string {
    return yearsAgo === 1 ? 'Hace 1 año' : `Hace ${yearsAgo} años`;
  }

  /**
   * Año del informe Wrapped que abrirá `WrappedView`: el de la escucha más reciente del historial
   * (`newestPlayedAt`, segundos Unix) o, sin historial, el año en curso.
   */
  export function defaultWrappedYear(nowSeconds: number, newestPlayedAt?: number | null): number {
    const nowYear = new Date(nowSeconds * 1000).getFullYear();
    if (newestPlayedAt === undefined || newestPlayedAt === null) return nowYear;
    const newestYear = new Date(newestPlayedAt * 1000).getFullYear();
    return newestYear <= nowYear && nowYear - newestYear < WRAPPED_MAX_YEARS ? newestYear : nowYear;
  }

  /** Número de pistas similares que se piden al backend. */
  export const SIMILAR_LIMIT = 20;
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import type { OnThisDayGroup, TrackRow } from '../lib/ipc/types';
  import { discoveryOnThisDay, discoverySimilar, historyQuery, trackGet } from '../lib/ipc';
  import { playerStore, queueStore } from '../lib/stores';
  import { formatDuration } from '../lib/mock/data';
  import Icon from '../lib/components/Icon.svelte';

  interface Props {
    onOpenWrapped?: () => void;
  }

  let { onOpenWrapped }: Props = $props();

  let wrappedYear = $state(defaultWrappedYear(Math.floor(Date.now() / 1000)));

  /** Alinea la tarjeta con el año que abrirá `WrappedView` (último año con historial). */
  async function loadWrappedYear() {
    try {
      const newest = await historyQuery({ offset: 0, limit: 1 });
      wrappedYear = defaultWrappedYear(Math.floor(Date.now() / 1000), newest.items[0]?.playedAt);
    } catch {
      // Sin historial accesible se mantiene el año en curso.
    }
  }

  let trackMap = $state<Record<number, TrackRow>>({});
  let groups = $state<OnThisDayGroup[]>([]);
  let groupsLoading = $state(true);
  let groupsError = $state<string | null>(null);

  let similarIds = $state<number[]>([]);
  let similarLoading = $state(false);
  let similarError = $state<string | null>(null);
  let similarSeq = 0;

  const currentId = $derived(playerStore.currentTrackId ?? queueStore.currentTrackId);
  const currentTitle = $derived(
    currentId !== null ? (trackMap[currentId]?.title ?? playerStore.currentTrack?.title) : null,
  );

  /** Resuelve (y cachea) las pistas por id; las que ya no existen se descartan sin error. */
  async function resolveTracks(ids: number[]): Promise<void> {
    const missing = Array.from(new Set(ids)).filter((id) => !(id in trackMap));
    if (missing.length === 0) return;
    const results = await Promise.allSettled(missing.map((id) => trackGet(id)));
    const next = { ...trackMap };
    results.forEach((r, i) => {
      if (r.status === 'fulfilled') next[missing[i]] = r.value;
    });
    trackMap = next;
  }

  function knownTracks(ids: number[]): TrackRow[] {
    return ids.map((id) => trackMap[id]).filter((t): t is TrackRow => t !== undefined);
  }

  async function loadOnThisDay() {
    groupsLoading = true;
    groupsError = null;
    try {
      const result = await discoveryOnThisDay();
      await resolveTracks(result.flatMap((g) => g.trackIds));
      groups = result;
    } catch (err) {
      groups = [];
      groupsError = (err as Error)?.message || 'No se pudo cargar "En este día".';
    } finally {
      groupsLoading = false;
    }
  }

  async function loadSimilar(id: number) {
    const seq = ++similarSeq;
    similarLoading = true;
    similarError = null;
    try {
      const ids = await discoverySimilar(id, SIMILAR_LIMIT);
      await resolveTracks(ids);
      if (seq !== similarSeq) return;
      similarIds = ids;
    } catch (err) {
      if (seq !== similarSeq) return;
      similarIds = [];
      similarError = (err as Error)?.message || 'No se pudieron cargar las pistas similares.';
    } finally {
      if (seq === similarSeq) similarLoading = false;
    }
  }

  // Los similares siguen a la pista que suena.
  $effect(() => {
    const id = currentId;
    if (id === null) {
      similarSeq += 1;
      similarIds = [];
      similarLoading = false;
      similarError = null;
      return;
    }
    void loadSimilar(id);
  });

  function playList(ids: number[], startIndex: number) {
    const playable = knownTracks(ids).map((t) => t.id);
    const startId = ids[startIndex];
    const start = Math.max(0, playable.indexOf(startId));
    if (playable.length > 0) void playerStore.playTracks(playable, start);
  }

  function addToQueue(ids: number[]) {
    const playable = knownTracks(ids).map((t) => t.id);
    if (playable.length > 0) void queueStore.add(playable, 'end').catch(() => {});
  }

  const visibleGroups = $derived(
    groups
      .map((g) => ({ ...g, trackIds: g.trackIds.filter((id) => id in trackMap) }))
      .filter((g) => g.trackIds.length > 0),
  );
  const visibleSimilar = $derived(similarIds.filter((id) => id in trackMap));

  onMount(() => {
    void loadOnThisDay();
    void loadWrappedYear();
  });
</script>

{#snippet trackRow(trackId: number, list: number[], index: number)}
  {@const track = trackMap[trackId]}
  <li class="discover-row">
    <button
      type="button"
      class="row-main"
      onclick={() => playList(list, index)}
      aria-label="Reproducir {track?.title ?? 'pista'}"
    >
      <span class="row-play" aria-hidden="true"><Icon name="play" size={12} /></span>
      <span class="row-meta">
        <span class="row-title" title={track?.title ?? ''}>{track?.title ?? ''}</span>
        <span class="row-artist" title={track?.artist ?? ''}>
          {track?.artist ?? 'Artista desconocido'}
        </span>
      </span>
      <span class="row-duration mono-num">{formatDuration(track?.durationMs ?? 0)}</span>
    </button>
    <button
      type="button"
      class="row-action"
      title="Añadir al final de la cola"
      aria-label="Añadir {track?.title ?? 'la pista'} a la cola"
      onclick={() => addToQueue([trackId])}
    >
      <Icon name="queue" size={14} />
    </button>
  </li>
{/snippet}

<div class="discover-view-container">
  <header class="discover-header">
    <div class="title-block">
      <h1 class="view-title">Descubrir</h1>
      <p class="view-subtitle">Redescubre tu música a partir de lo que ya has escuchado.</p>
    </div>
  </header>

  <button type="button" class="wrapped-card" onclick={() => onOpenWrapped?.()}>
    <span class="wrapped-icon" aria-hidden="true"><Icon name="sparkle" size={24} /></span>
    <span class="wrapped-text">
      <span class="wrapped-title">CX Wrapped {wrappedYear}</span>
      <span class="wrapped-desc"
        >Tu año en música: lo más escuchado, tus rachas y descubrimientos.</span
      >
    </span>
    <span class="wrapped-go" aria-hidden="true"><Icon name="caret-right" size={16} /></span>
  </button>

  <section class="discover-section" aria-labelledby="on-this-day-title">
    <h2 class="section-title" id="on-this-day-title">En este día</h2>
    {#if groupsLoading}
      <p class="section-note" role="status">Buscando lo que escuchabas en este día…</p>
    {:else if groupsError}
      <p class="section-note" role="alert">{groupsError}</p>
    {:else if visibleGroups.length === 0}
      <div class="empty-block" data-empty="true">
        <div class="empty-icon-ring"><Icon name="music" size={24} /></div>
        <p class="empty-title">Aún no hay recuerdos para hoy</p>
        <p class="empty-desc">
          Cuando acumules escuchas de años anteriores, aquí verás qué sonaba en este mismo día.
        </p>
      </div>
    {:else}
      {#each visibleGroups as group (group.yearsAgo)}
        <div class="group-block">
          <div class="group-head">
            <h3 class="group-title">{yearsAgoLabel(group.yearsAgo)}</h3>
            <div class="group-actions">
              <button type="button" class="text-btn" onclick={() => playList(group.trackIds, 0)}>
                Reproducir
              </button>
              <button type="button" class="text-btn" onclick={() => addToQueue(group.trackIds)}>
                Añadir a la cola
              </button>
            </div>
          </div>
          <ol class="discover-list">
            {#each group.trackIds as trackId, index (trackId)}
              {@render trackRow(trackId, group.trackIds, index)}
            {/each}
          </ol>
        </div>
      {/each}
    {/if}
  </section>

  <section class="discover-section" aria-labelledby="similar-title">
    <div class="group-head">
      <h2 class="section-title" id="similar-title">Similares a lo que suena</h2>
      {#if visibleSimilar.length > 0}
        <div class="group-actions">
          <button type="button" class="text-btn" onclick={() => playList(visibleSimilar, 0)}>
            Reproducir
          </button>
          <button type="button" class="text-btn" onclick={() => addToQueue(visibleSimilar)}>
            Añadir a la cola
          </button>
        </div>
      {/if}
    </div>

    {#if currentId === null}
      <div class="empty-block" data-empty="true">
        <div class="empty-icon-ring"><Icon name="play" size={22} /></div>
        <p class="empty-title">Reproduce una pista</p>
        <p class="empty-desc">
          Aquí aparecerán otras canciones que sueles escuchar junto a la que esté sonando.
        </p>
      </div>
    {:else if similarError}
      <p class="section-note" role="alert">{similarError}</p>
    {:else if similarLoading && visibleSimilar.length === 0}
      <p class="section-note" role="status">Buscando pistas similares…</p>
    {:else if visibleSimilar.length === 0}
      <div class="empty-block" data-empty="true">
        <div class="empty-icon-ring"><Icon name="disc" size={24} /></div>
        <p class="empty-title">Todavía no hay suficiente historial</p>
        <p class="empty-desc">
          {currentTitle ? `"${currentTitle}" aún` : 'Esta pista aún'} no coincide con otras en tus sesiones
          de escucha. Seguirá mejorando a medida que escuches más.
        </p>
      </div>
    {:else}
      {#if currentTitle}
        <p class="section-note">Porque suena «{currentTitle}»</p>
      {/if}
      <ol class="discover-list">
        {#each visibleSimilar as trackId, index (trackId)}
          {@render trackRow(trackId, visibleSimilar, index)}
        {/each}
      </ol>
    {/if}
  </section>
</div>

<style>
  .discover-view-container {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    height: 100%;
    width: 100%;
    padding: var(--space-5) var(--space-6);
    box-sizing: border-box;
    overflow-y: auto;
    user-select: none;
    background-color: var(--surface);
  }

  .discover-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }

  .view-title {
    margin: 0;
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    letter-spacing: -0.02em;
  }

  .view-subtitle {
    margin: var(--space-1) 0 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .wrapped-card {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    width: 100%;
    box-sizing: border-box;
    padding: var(--space-4);
    border: var(--control-border);
    border-radius: var(--radius-panel);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    color: var(--text-primary);
    font-family: var(--font-sans);
    text-align: left;
    cursor: pointer;
  }

  .wrapped-card:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .wrapped-icon {
    width: 48px;
    height: 48px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    color: var(--text-accent);
  }

  .wrapped-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .wrapped-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
  }

  .wrapped-desc {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .wrapped-go {
    color: var(--text-muted);
  }

  .discover-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .section-title {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .section-note {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .group-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .group-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .group-title {
    margin: 0;
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-accent);
  }

  .group-actions {
    display: flex;
    gap: var(--space-2);
  }

  .text-btn {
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

  .text-btn:hover {
    color: var(--text-primary);
  }

  .text-btn:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  /* Filas planas (--neu-flat) */
  .discover-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }

  .discover-row {
    display: flex;
    align-items: center;
    min-height: 44px;
    border-bottom: 1px solid var(--divider);
    box-shadow: var(--neu-flat);
  }

  .discover-row:hover {
    background-color: var(--surface-row-hover);
  }

  .row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-sans);
    text-align: left;
    cursor: pointer;
  }

  .row-main:focus-visible {
    box-shadow: var(--glow-active);
  }

  .row-play {
    width: 20px;
    display: inline-flex;
    justify-content: center;
    color: var(--text-muted);
  }

  .row-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .row-title,
  .row-artist {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row-title {
    font-size: var(--fs-sm);
    color: var(--text-primary);
  }

  .row-artist {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .row-duration {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .row-action {
    width: 36px;
    height: 36px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .row-action:hover {
    color: var(--text-primary);
  }

  .row-action:focus-visible {
    box-shadow: var(--glow-active);
  }

  .mono-num {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .empty-block {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-5);
    text-align: center;
  }

  .empty-icon-ring {
    width: 56px;
    height: 56px;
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
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .empty-desc {
    margin: 0;
    max-width: 420px;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  :global([data-contrast='high']) .wrapped-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .wrapped-card {
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .text-btn {
    box-shadow: none;
    border-color: var(--text-secondary);
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .wrapped-card {
    border-radius: 0;
    border: var(--control-border);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .text-btn {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: 0;
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .view-title,
  :global([data-style='bw']) .section-title,
  :global([data-style='bw']) .group-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .discover-row:hover {
    background-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .discover-row:hover .row-title,
  :global([data-style='bw']) .discover-row:hover .row-artist,
  :global([data-style='bw']) .discover-row:hover .row-duration,
  :global([data-style='bw']) .discover-row:hover .row-play,
  :global([data-style='bw']) .discover-row:hover .row-action {
    color: var(--text-on-contrast);
  }
</style>
