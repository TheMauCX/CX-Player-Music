<script module lang="ts">
  export type HistoryRangePreset = 'all' | 'today' | '7d' | '30d' | 'year' | 'custom';

  export const HISTORY_PAGE_SIZE = 50;

  export const HISTORY_RANGE_OPTIONS: readonly { id: HistoryRangePreset; label: string }[] = [
    { id: 'all', label: 'Todo' },
    { id: 'today', label: 'Hoy' },
    { id: '7d', label: 'Últimos 7 días' },
    { id: '30d', label: 'Últimos 30 días' },
    { id: 'year', label: 'Último año' },
    { id: 'custom', label: 'Personalizado' },
  ];

  const DAY_S = 86_400;

  function localMidnight(seconds: number): number {
    const d = new Date(seconds * 1000);
    d.setHours(0, 0, 0, 0);
    return Math.floor(d.getTime() / 1000);
  }

  /** Convierte `YYYY-MM-DD` (hora local) en segundos Unix de ese día a las 00:00. */
  function parseLocalDate(value: string | undefined): number | null {
    if (!value) return null;
    const [y, m, d] = value.split('-').map(Number);
    if (!y || !m || !d) return null;
    const date = new Date(y, m - 1, d, 0, 0, 0, 0);
    return Number.isNaN(date.getTime()) ? null : Math.floor(date.getTime() / 1000);
  }

  /**
   * Rango `from` (inclusivo) / `to` (exclusivo) en segundos Unix para el historial.
   * `now` en segundos Unix. En `custom`, `customTo` incluye el día completo.
   */
  export function resolveHistoryRange(
    preset: HistoryRangePreset,
    now: number,
    customFrom?: string,
    customTo?: string,
  ): { from?: number; to?: number } {
    switch (preset) {
      case 'today':
        return { from: localMidnight(now) };
      case '7d':
        return { from: now - 7 * DAY_S };
      case '30d':
        return { from: now - 30 * DAY_S };
      case 'year':
        return { from: now - 365 * DAY_S };
      case 'custom': {
        const range: { from?: number; to?: number } = {};
        const from = parseLocalDate(customFrom);
        const to = parseLocalDate(customTo);
        if (from !== null) range.from = from;
        if (to !== null) range.to = to + DAY_S;
        return range;
      }
      default:
        return {};
    }
  }

  export function historyPageCount(total: number, pageSize = HISTORY_PAGE_SIZE): number {
    return Math.max(1, Math.ceil(total / pageSize));
  }
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import type { DailyActivityResult, HistoryEntry, TrackRow } from '../lib/ipc/types';
  import { statsDailyActivity, trackGet } from '../lib/ipc';
  import { formatDuration } from '../lib/mock/data';
  import { libraryStore, playerStore } from '../lib/stores';
  import Icon from '../lib/components/Icon.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';

  let preset = $state<HistoryRangePreset>('all');
  let customFrom = $state('');
  let customTo = $state('');
  let includeSkipped = $state(false);
  let page = $state(0);
  let isLoading = $state(true);
  let loadError = $state<string | null>(null);
  let trackMap = $state<Record<number, TrackRow>>({});
  let selected = $state<Set<number>>(new Set());
  let confirmIds = $state<number[] | null>(null);
  let isDeleting = $state(false);
  let deleteError = $state<string | null>(null);
  let activity = $state<DailyActivityResult | null>(null);
  let selectedDayKey = $state<string | null>(null);
  let loadSeq = 0;

  interface HeatmapCell {
    key: string;
    plays: number;
    level: 0 | 1 | 2 | 3 | 4;
  }

  const heatmapCells = $derived.by<HeatmapCell[]>(() => {
    const totalDays = 364;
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

  function selectHeatmapDay(dayKey: string) {
    if (selectedDayKey === dayKey) {
      selectedDayKey = null;
      preset = 'all';
      customFrom = '';
      customTo = '';
    } else {
      selectedDayKey = dayKey;
      preset = 'custom';
      customFrom = dayKey;
      customTo = dayKey;
    }
    applyFilters();
  }

  const entries = $derived(libraryStore.history);
  const total = $derived(libraryStore.historyTotal);
  const pageCount = $derived(historyPageCount(total));
  const allOnPageSelected = $derived(
    entries.length > 0 && entries.every((e) => selected.has(e.eventId)),
  );

  async function resolveTracks(ids: number[]) {
    const missing = Array.from(new Set(ids)).filter((id) => !(id in trackMap));
    if (missing.length === 0) return;
    const results = await Promise.allSettled(missing.map((id) => trackGet(id)));
    const next = { ...trackMap };
    results.forEach((r, i) => {
      if (r.status === 'fulfilled') next[missing[i]] = r.value;
    });
    trackMap = next;
  }

  async function load() {
    const seq = ++loadSeq;
    isLoading = true;
    loadError = null;
    try {
      const range = resolveHistoryRange(
        preset,
        Math.floor(Date.now() / 1000),
        customFrom,
        customTo,
      );
      const items = await libraryStore.loadHistory({
        offset: page * HISTORY_PAGE_SIZE,
        limit: HISTORY_PAGE_SIZE,
        includeSkipped,
        ...range,
      });
      if (seq !== loadSeq) return;
      await resolveTracks(items.map((e) => e.trackId));
    } catch (err) {
      if (seq === loadSeq) {
        loadError = (err as Error)?.message || 'No se pudo cargar el historial.';
      }
    } finally {
      if (seq === loadSeq) isLoading = false;
    }
  }

  /** Cambia un filtro: vuelve a la primera página y limpia la selección. */
  function applyFilters() {
    page = 0;
    selected = new Set();
    void load();
  }

  function goToPage(next: number) {
    page = Math.min(Math.max(0, next), pageCount - 1);
    selected = new Set();
    void load();
  }

  function toggleSelected(eventId: number) {
    const next = new Set(selected);
    if (next.has(eventId)) next.delete(eventId);
    else next.add(eventId);
    selected = next;
  }

  function toggleAllOnPage() {
    selected = allOnPageSelected ? new Set() : new Set(entries.map((e) => e.eventId));
  }

  function requestDelete(ids: number[]) {
    if (ids.length === 0) return;
    deleteError = null;
    confirmIds = ids;
  }

  async function confirmDelete() {
    if (!confirmIds) return;
    isDeleting = true;
    deleteError = null;
    try {
      await libraryStore.deleteHistory(confirmIds);
      const gone = new Set(confirmIds);
      selected = new Set(Array.from(selected).filter((id) => !gone.has(id)));
      confirmIds = null;
      // Si la página quedó vacía, retrocede; si no, recarga para rellenarla.
      const lastPage = historyPageCount(libraryStore.historyTotal) - 1;
      if (page > lastPage) page = lastPage;
      await load();
    } catch (err) {
      deleteError = (err as Error)?.message || 'No se pudieron borrar las entradas.';
    } finally {
      isDeleting = false;
    }
  }

  function cancelDelete() {
    if (isDeleting) return;
    confirmIds = null;
    deleteError = null;
  }

  function handleDialogKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      cancelDelete();
    }
  }

  function focusNode(node: HTMLElement) {
    node.focus();
  }

  function formatPlayedAt(seconds: number): string {
    return new Date(seconds * 1000).toLocaleString('es-ES', {
      dateStyle: 'medium',
      timeStyle: 'short',
    });
  }

  function trackLabel(entry: HistoryEntry): { title: string; artist: string } {
    const t = trackMap[entry.trackId];
    return {
      title: t?.title ?? `Pista ${entry.trackId}`,
      artist: t?.artist ?? '',
    };
  }

  function playEntry(entry: HistoryEntry) {
    void playerStore.playTracks([entry.trackId], 0);
  }

  onMount(() => {
    void load();
    void statsDailyActivity(365)
      .then((res) => {
        activity = res;
      })
      .catch(() => {});
  });
</script>

<div class="history-view-container">
  <header class="history-header">
    <div class="title-block">
      <h1 class="view-title">Historial</h1>
      <span class="count-badge mono-num">{total.toLocaleString('es-ES')} escuchas</span>
    </div>
  </header>

  <!-- Mapa de actividad de los últimos 12 meses (clic en un día filtra esa fecha) -->
  <section class="heatmap-panel" aria-label="Actividad de los últimos 12 meses">
    <div class="heatmap-header">
      <h2 class="heatmap-title">Últimos 12 meses</h2>
      <div class="heatmap-meta mono-num">
        {#if activity && activity.currentStreakDays > 0}
          <span class="streak-pill">
            {activity.currentStreakDays}
            {activity.currentStreakDays === 1 ? 'día seguido' : 'días seguidos'}
          </span>
        {/if}
        {#if activity}
          <span>{activity.activeDays} días activos</span>
        {/if}
      </div>
    </div>
    <div class="heatmap-grid" role="group" aria-label="Calendario de escuchas por día">
      {#each heatmapCells as cell (cell.key)}
        <button
          type="button"
          class="hm-cell level-{cell.level}"
          class:is-selected={selectedDayKey === cell.key}
          onclick={() => selectHeatmapDay(cell.key)}
          title="{cell.key}: {cell.plays} {cell.plays === 1 ? 'reproducción' : 'reproducciones'}"
          aria-label="Filtrar día {cell.key}, {cell.plays} reproducciones"
        ></button>
      {/each}
    </div>
    <div class="heatmap-footer">
      <span class="heatmap-hint">
        {selectedDayKey
          ? `Mostrando escuchas del ${selectedDayKey}`
          : 'Haz clic en cualquier día para ver qué escuchaste.'}
      </span>
      {#if selectedDayKey}
        <button
          type="button"
          class="clear-day-btn"
          onclick={() => selectHeatmapDay(selectedDayKey ?? '')}
        >
          Quitar filtro de día
        </button>
      {/if}
    </div>
  </section>

  <!-- Filtros por rango -->
  <div class="history-filters" role="group" aria-label="Filtros del historial">
    <label class="filter-field">
      <span class="filter-label">Rango</span>
      <select
        class="neu-select"
        value={preset}
        onchange={(e) => {
          preset = e.currentTarget.value as HistoryRangePreset;
          if (preset !== 'custom') selectedDayKey = null;
          applyFilters();
        }}
      >
        {#each HISTORY_RANGE_OPTIONS as opt (opt.id)}
          <option value={opt.id}>{opt.label}</option>
        {/each}
      </select>
    </label>

    {#if preset === 'custom'}
      <label class="filter-field">
        <span class="filter-label">Desde</span>
        <input
          type="date"
          class="neu-input"
          bind:value={customFrom}
          onchange={applyFilters}
          aria-label="Fecha de inicio"
        />
      </label>
      <label class="filter-field">
        <span class="filter-label">Hasta</span>
        <input
          type="date"
          class="neu-input"
          bind:value={customTo}
          onchange={applyFilters}
          aria-label="Fecha de fin"
        />
      </label>
    {/if}

    <label class="check-field">
      <input
        type="checkbox"
        class="neu-checkbox"
        bind:checked={includeSkipped}
        onchange={applyFilters}
      />
      <span class="filter-label">Incluir saltadas</span>
    </label>

    <div class="filter-spacer"></div>

    <NeuButton
      variant="default"
      size="sm"
      disabled={selected.size === 0}
      onclick={() => requestDelete(Array.from(selected))}
      ariaLabel="Borrar las entradas seleccionadas"
    >
      <Icon name="trash" size={14} />
      <span>Borrar selección ({selected.size})</span>
    </NeuButton>
  </div>

  {#if loadError}
    <div class="empty-state" role="alert">
      <h2 class="empty-title">No se pudo cargar el historial</h2>
      <p class="empty-desc">{loadError}</p>
    </div>
  {:else if isLoading && entries.length === 0}
    <div class="empty-state" role="status">
      <p class="empty-desc">Cargando historial…</p>
    </div>
  {:else if entries.length === 0}
    <div class="empty-state">
      <div class="empty-icon-ring"><Icon name="refresh" size={36} /></div>
      <h2 class="empty-title">Sin escuchas en este rango</h2>
      <p class="empty-desc">
        Las canciones que reproduzcas hasta el umbral de escucha aparecerán aquí.
      </p>
    </div>
  {:else}
    <div class="history-table" role="table" aria-label="Historial de reproducción">
      <div class="history-row is-head" role="row">
        <div class="cell-check" role="columnheader">
          <input
            type="checkbox"
            class="neu-checkbox"
            checked={allOnPageSelected}
            onchange={toggleAllOnPage}
            aria-label="Seleccionar todas las entradas de la página"
          />
        </div>
        <div class="cell-date" role="columnheader">Fecha</div>
        <div class="cell-track" role="columnheader">Pista</div>
        <div class="cell-listened" role="columnheader">Escuchado</div>
        <div class="cell-actions" role="columnheader"><span class="sr-only">Acciones</span></div>
      </div>

      {#each entries as entry (entry.eventId)}
        {@const info = trackLabel(entry)}
        <div class="history-row" class:is-skipped={entry.skipped} role="row">
          <div class="cell-check" role="cell">
            <input
              type="checkbox"
              class="neu-checkbox"
              checked={selected.has(entry.eventId)}
              onchange={() => toggleSelected(entry.eventId)}
              aria-label="Seleccionar la escucha de {info.title}"
            />
          </div>
          <div class="cell-date mono-num" role="cell">{formatPlayedAt(entry.playedAt)}</div>
          <div class="cell-track" role="cell">
            <span class="track-title" title={info.title}>{info.title}</span>
            {#if info.artist}
              <span class="track-artist">{info.artist}</span>
            {/if}
            {#if entry.skipped}
              <span class="skipped-badge">Saltada</span>
            {/if}
          </div>
          <div class="cell-listened mono-num" role="cell">{formatDuration(entry.listenedMs)}</div>
          <div class="cell-actions" role="cell">
            <button
              type="button"
              class="row-icon-btn"
              onclick={() => playEntry(entry)}
              aria-label="Reproducir {info.title}"
              title="Reproducir"
            >
              <Icon name="play" size={13} />
            </button>
            <button
              type="button"
              class="row-icon-btn danger"
              onclick={() => requestDelete([entry.eventId])}
              aria-label="Borrar la escucha de {info.title}"
              title="Borrar entrada"
            >
              <Icon name="trash" size={13} />
            </button>
          </div>
        </div>
      {/each}
    </div>

    <nav class="pagination" aria-label="Paginación del historial">
      <NeuButton
        variant="default"
        size="sm"
        disabled={page <= 0 || isLoading}
        onclick={() => goToPage(page - 1)}
        ariaLabel="Página anterior"
      >
        <Icon name="arrow-left" size={13} />
        <span>Anterior</span>
      </NeuButton>
      <span class="page-info mono-num" aria-live="polite">Página {page + 1} de {pageCount}</span>
      <NeuButton
        variant="default"
        size="sm"
        disabled={page >= pageCount - 1 || isLoading}
        onclick={() => goToPage(page + 1)}
        ariaLabel="Página siguiente"
      >
        <span>Siguiente</span>
        <Icon name="caret-right" size={13} />
      </NeuButton>
    </nav>
  {/if}
</div>

{#if confirmIds}
  <div
    class="confirm-backdrop"
    role="presentation"
    onclick={cancelDelete}
    onkeydown={handleDialogKeydown}
  >
    <div
      class="confirm-dialog"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="history-confirm-title"
      aria-describedby="history-confirm-desc"
      tabindex="-1"
      use:focusNode
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleDialogKeydown}
    >
      <h2 class="confirm-title" id="history-confirm-title">
        ¿Borrar {confirmIds.length === 1 ? 'esta entrada' : `${confirmIds.length} entradas`} del historial?
      </h2>
      <p class="confirm-desc" id="history-confirm-desc">
        Se recalcularán el número de escuchas y la última reproducción de las pistas afectadas. Esta
        acción no se puede deshacer y no borra ningún archivo de música.
      </p>
      {#if deleteError}
        <p class="confirm-error" role="alert">{deleteError}</p>
      {/if}
      <div class="confirm-actions">
        <NeuButton variant="default" size="sm" onclick={cancelDelete} disabled={isDeleting}>
          Cancelar
        </NeuButton>
        <NeuButton variant="accent" size="sm" onclick={confirmDelete} disabled={isDeleting}>
          <Icon name="trash" size={14} />
          <span>{isDeleting ? 'Borrando…' : 'Borrar'}</span>
        </NeuButton>
      </div>
    </div>
  </div>
{/if}

<style>
  .history-view-container {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    padding: var(--space-5) var(--space-6);
    box-sizing: border-box;
    overflow-y: auto;
    user-select: none;
    background-color: var(--surface);
  }

  .heatmap-panel {
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    border: 1px solid var(--divider);
    padding: var(--space-4) var(--space-5);
    margin-bottom: var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .heatmap-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .heatmap-title {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .heatmap-meta {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .streak-pill {
    padding: 2px var(--space-2);
    border-radius: var(--radius-control);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .heatmap-grid {
    display: grid;
    grid-auto-flow: column;
    grid-template-rows: repeat(7, 1fr);
    gap: 3px;
    overflow-x: auto;
    padding-bottom: 2px;
  }

  .hm-cell {
    width: 11px;
    height: 11px;
    border-radius: 2px;
    border: none;
    padding: 0;
    background-color: var(--surface-row-hover);
    cursor: pointer;
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .hm-cell:hover {
    transform: scale(1.25);
    outline: 1px solid var(--text-primary);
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

  .hm-cell.is-selected {
    outline: 2px solid var(--text-primary);
    outline-offset: 1px;
  }

  .heatmap-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .heatmap-hint {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .clear-day-btn {
    border: 1px solid var(--divider);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-accent);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-control);
    cursor: pointer;
  }

  .history-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: var(--space-4);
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
    color: var(--text-secondary);
  }

  .history-filters {
    display: flex;
    align-items: flex-end;
    flex-wrap: wrap;
    gap: var(--space-4);
    margin-bottom: var(--space-4);
  }

  .filter-field {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .check-field {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding-bottom: var(--space-2);
    cursor: pointer;
  }

  .filter-spacer {
    flex: 1;
  }

  .filter-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
  }

  .neu-select,
  .neu-input {
    height: 36px;
    padding: 0 var(--space-3);
    background-color: var(--surface);
    color: var(--text-primary);
    border: none;
    outline: none;
    border-radius: var(--radius-control);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    box-sizing: border-box;
  }

  .neu-select {
    box-shadow: var(--neu-raised-sm);
    cursor: pointer;
  }

  .neu-input {
    box-shadow: var(--neu-inset);
  }

  .neu-select:focus-visible,
  .neu-input:focus-visible,
  .row-icon-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .neu-checkbox {
    width: 16px;
    height: 16px;
    accent-color: var(--brand-magenta);
    cursor: pointer;
  }

  /* Tabla plana: filas sin sombra (--neu-flat) */
  .history-table {
    display: flex;
    flex-direction: column;
  }

  .history-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 48px;
    padding: 0 var(--space-3);
    border-bottom: 1px solid var(--divider);
    background-color: transparent;
    box-shadow: var(--neu-flat);
    box-sizing: border-box;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .history-row:not(.is-head):hover {
    background-color: var(--surface-row-hover);
  }

  .history-row.is-head {
    min-height: 36px;
    color: var(--text-secondary);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .history-row.is-skipped .track-title {
    color: var(--text-secondary);
  }

  .cell-check {
    width: 28px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
  }

  .cell-date {
    width: 170px;
    flex-shrink: 0;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .cell-track {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
    overflow: hidden;
  }

  .track-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track-artist {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .skipped-badge {
    flex-shrink: 0;
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    background-color: var(--divider);
    color: var(--text-secondary);
    font-size: 10px;
    font-weight: var(--fw-bold);
    text-transform: uppercase;
  }

  .cell-listened {
    width: 84px;
    flex-shrink: 0;
    text-align: right;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .cell-actions {
    width: 68px;
    flex-shrink: 0;
    display: flex;
    justify-content: flex-end;
    gap: var(--space-1);
  }

  .row-icon-btn {
    width: 28px;
    height: 28px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: var(--radius-round);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .row-icon-btn:hover {
    color: var(--text-primary);
    background-color: var(--surface-row-active);
  }

  .row-icon-btn.danger:hover {
    color: var(--status-danger);
  }

  .pagination {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-4);
    padding: var(--space-4) 0 var(--space-5);
  }

  .page-info {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .mono-num {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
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

  /* Diálogo de confirmación */
  .confirm-backdrop {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-4);
    background-color: var(--surface-overlay);
  }

  .confirm-dialog {
    width: 100%;
    max-width: 440px;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-5);
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    box-sizing: border-box;
  }

  .confirm-title {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .confirm-desc {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .confirm-error {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--status-danger);
  }

  .confirm-actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-top: var(--space-2);
  }

  :global([data-contrast='high']) .confirm-dialog {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .confirm-dialog {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
  }

  :global([data-style='retro-jp']) .neu-select,
  :global([data-style='retro-jp']) .neu-input {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .history-row.is-head,
  :global([data-style='retro-jp']) .filter-label,
  :global([data-style='retro-jp']) .confirm-title {
    font-family: var(--font-mono);
    letter-spacing: 0.04em;
  }

  :global([data-style='bw']) .confirm-dialog {
    background-color: var(--surface-elevated);
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='bw']) .neu-select,
  :global([data-style='bw']) .neu-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .history-row {
    transition: none;
  }

  :global([data-style='bw']) .history-row.is-head,
  :global([data-style='bw']) .filter-label,
  :global([data-style='bw']) .view-title,
  :global([data-style='bw']) .confirm-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .skipped-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }
</style>
