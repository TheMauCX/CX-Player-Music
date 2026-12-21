<script module lang="ts">
  import type { StatsRangeParams } from '../lib/ipc/types';

  export type StatsPeriod = 'week' | 'month' | 'year' | 'all';

  export const STATS_PERIODS: readonly { id: StatsPeriod; label: string }[] = [
    { id: 'week', label: 'Semana' },
    { id: 'month', label: 'Mes' },
    { id: 'year', label: 'Año' },
    { id: 'all', label: 'Siempre' },
  ];

  export const WEEKDAY_LABELS: readonly string[] = [
    'Lunes',
    'Martes',
    'Miércoles',
    'Jueves',
    'Viernes',
    'Sábado',
    'Domingo',
  ];

  const DAY_S = 86_400;

  /** Rango de estadísticas (`from` inclusivo en segundos Unix; vacío = desde siempre). */
  export function statsRangeFor(period: StatsPeriod, now: number): StatsRangeParams {
    switch (period) {
      case 'week':
        return { from: now - 7 * DAY_S };
      case 'month':
        return { from: now - 30 * DAY_S };
      case 'year':
        return { from: now - 365 * DAY_S };
      default:
        return {};
    }
  }

  /** "3 h 12 min", "42 min" o "0 min" a partir de milisegundos escuchados. */
  export function formatListenTime(ms: number): string {
    const totalMinutes = Math.max(0, Math.round(ms / 60_000));
    const hours = Math.floor(totalMinutes / 60);
    const minutes = totalMinutes % 60;
    return hours > 0 ? `${hours} h ${minutes} min` : `${minutes} min`;
  }

  /** Altura relativa (0..100) de una barra respecto al máximo; las no nulas tienen al menos 3 %. */
  export function barPercent(value: number, max: number): number {
    if (max <= 0 || value <= 0) return 0;
    return Math.max(3, Math.round((value / max) * 100));
  }
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import type { StatsSummary, TrackRow } from '../lib/ipc/types';
  import { trackGet } from '../lib/ipc';
  import { libraryStore } from '../lib/stores';
  import Icon from '../lib/components/Icon.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';

  interface Props {
    onOpenWrapped?: () => void;
    onOpenDiscover?: () => void;
  }

  let { onOpenWrapped, onOpenDiscover }: Props = $props();

  let period = $state<StatsPeriod>('all');
  let summary = $state<StatsSummary | null>(null);
  let isLoading = $state(true);
  let loadError = $state<string | null>(null);
  let trackMap = $state<Record<number, TrackRow>>({});
  let loadSeq = 0;

  const maxHour = $derived(Math.max(0, ...(summary?.playsByHour ?? [])));
  const maxWeekday = $derived(Math.max(0, ...(summary?.playsByWeekday ?? [])));
  const peakHour = $derived(summary && maxHour > 0 ? summary.playsByHour.indexOf(maxHour) : null);
  const peakWeekday = $derived(
    summary && maxWeekday > 0 ? summary.playsByWeekday.indexOf(maxWeekday) : null,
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
      const result = await libraryStore.loadStats(
        statsRangeFor(period, Math.floor(Date.now() / 1000)),
      );
      if (seq !== loadSeq) return;
      summary = result;
      await resolveTracks(result.topTracks.map((t) => t.trackId));
    } catch (err) {
      if (seq === loadSeq) {
        loadError = (err as Error)?.message || 'No se pudieron cargar las estadísticas.';
      }
    } finally {
      if (seq === loadSeq) isLoading = false;
    }
  }

  function selectPeriod(next: StatsPeriod) {
    if (next === period) return;
    period = next;
    void load();
  }

  function handlePeriodKeydown(e: KeyboardEvent) {
    const idx = STATS_PERIODS.findIndex((p) => p.id === period);
    let nextIdx = idx;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') nextIdx = (idx + 1) % STATS_PERIODS.length;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      nextIdx = (idx - 1 + STATS_PERIODS.length) % STATS_PERIODS.length;
    } else return;
    e.preventDefault();
    e.stopPropagation();
    selectPeriod(STATS_PERIODS[nextIdx].id);
    const buttons = (e.currentTarget as HTMLElement).querySelectorAll<HTMLButtonElement>(
      'button[role="radio"]',
    );
    buttons[nextIdx]?.focus();
  }

  function hourLabel(h: number): string {
    return `${String(h).padStart(2, '0')}:00`;
  }

  onMount(() => {
    void load();
  });
</script>

<div class="stats-view-container">
  <header class="stats-header">
    <div class="title-block">
      <h1 class="view-title">Estadísticas</h1>
      {#if onOpenWrapped || onOpenDiscover}
        <div class="stats-quick-links">
          {#if onOpenWrapped}
            <NeuButton variant="default" size="sm" onclick={onOpenWrapped} ariaLabel="Ver Recap">
              <Icon name="star" size={14} />
              <span>Recap</span>
            </NeuButton>
          {/if}
          {#if onOpenDiscover}
            <NeuButton
              variant="default"
              size="sm"
              onclick={onOpenDiscover}
              ariaLabel="Abrir Descubrir"
            >
              <Icon name="sparkle" size={14} />
              <span>Descubrir</span>
            </NeuButton>
          {/if}
        </div>
      {/if}
    </div>

    <div
      class="period-selector"
      role="radiogroup"
      aria-label="Periodo de las estadísticas"
      tabindex="-1"
      onkeydown={handlePeriodKeydown}
    >
      {#each STATS_PERIODS as p (p.id)}
        <button
          type="button"
          class="period-btn"
          class:is-active={period === p.id}
          role="radio"
          aria-checked={period === p.id}
          tabindex={period === p.id ? 0 : -1}
          onclick={() => selectPeriod(p.id)}
        >
          {p.label}
        </button>
      {/each}
    </div>
  </header>

  {#if loadError}
    <div class="empty-state" role="alert">
      <h2 class="empty-title">No se pudieron cargar las estadísticas</h2>
      <p class="empty-desc">{loadError}</p>
    </div>
  {:else if !summary && isLoading}
    <div class="empty-state" role="status">
      <p class="empty-desc">Calculando estadísticas…</p>
    </div>
  {:else if summary}
    {#if summary.totalPlays === 0}
      <div class="empty-state" data-empty="true">
        <div class="empty-icon-ring"><Icon name="sliders" size={36} /></div>
        <h2 class="empty-title">Sin escuchas en este periodo</h2>
        <p class="empty-desc">
          Prueba con otro periodo o reproduce música: las escuchas se cuentan al alcanzar el umbral
          configurado en Ajustes.
        </p>
      </div>
    {:else}
      <section class="kpi-grid" aria-label="Resumen del periodo">
        <div class="kpi-card">
          <span class="kpi-value mono-num">{summary.totalPlays.toLocaleString('es-ES')}</span>
          <span class="kpi-label">Reproducciones</span>
        </div>
        <div class="kpi-card">
          <span class="kpi-value mono-num">{formatListenTime(summary.totalListenedMs)}</span>
          <span class="kpi-label">Tiempo escuchado</span>
        </div>
        <div class="kpi-card">
          <span class="kpi-value mono-num">{summary.uniqueTracks.toLocaleString('es-ES')}</span>
          <span class="kpi-label">Pistas distintas</span>
        </div>
        <div class="kpi-card">
          <span class="kpi-value mono-num">{summary.uniqueArtists.toLocaleString('es-ES')}</span>
          <span class="kpi-label">Artistas distintos</span>
        </div>
      </section>

      <div class="rankings-grid">
        <section class="ranking-card" aria-labelledby="top-tracks-title">
          <h2 class="ranking-title" id="top-tracks-title">Más escuchadas</h2>
          <ol class="ranking-list">
            {#each summary.topTracks as t, i (t.trackId)}
              {@const track = trackMap[t.trackId]}
              <li class="ranking-row">
                <span class="rank-num mono-num">{i + 1}</span>
                <span class="rank-name" title={track?.title ?? ''}>
                  {track?.title ?? `Pista ${t.trackId}`}
                  {#if track?.artist}<span class="rank-sub">{track.artist}</span>{/if}
                </span>
                <span class="rank-plays mono-num">{t.plays}</span>
              </li>
            {/each}
          </ol>
        </section>

        <section class="ranking-card" aria-labelledby="top-artists-title">
          <h2 class="ranking-title" id="top-artists-title">Artistas principales</h2>
          <ol class="ranking-list">
            {#each summary.topArtists as a, i (a.artist)}
              <li class="ranking-row">
                <span class="rank-num mono-num">{i + 1}</span>
                <span class="rank-name" title={a.artist}>{a.artist}</span>
                <span class="rank-plays mono-num">{a.plays}</span>
              </li>
            {/each}
          </ol>
        </section>

        <section class="ranking-card" aria-labelledby="top-genres-title">
          <h2 class="ranking-title" id="top-genres-title">Géneros principales</h2>
          {#if summary.topGenres.length === 0}
            <p class="empty-desc">Sin géneros en las pistas escuchadas.</p>
          {:else}
            <ol class="ranking-list">
              {#each summary.topGenres as g, i (g.genre)}
                <li class="ranking-row">
                  <span class="rank-num mono-num">{i + 1}</span>
                  <span class="rank-name" title={g.genre}>{g.genre}</span>
                  <span class="rank-plays mono-num">{g.plays}</span>
                </li>
              {/each}
            </ol>
          {/if}
        </section>
      </div>

      <div class="charts-grid">
        <!-- Escuchas por hora del día (dibujado con tokens) -->
        <figure
          class="chart-card"
          role="img"
          aria-label={peakHour !== null
            ? `Escuchas por hora del día. Hora más activa: ${hourLabel(peakHour)} con ${maxHour} escuchas.`
            : 'Escuchas por hora del día'}
        >
          <figcaption class="ranking-title">Escuchas por hora</figcaption>
          <div class="bar-chart hours">
            {#each summary.playsByHour as value, h (h)}
              <div class="bar-col" title="{hourLabel(h)}: {value} escuchas">
                <div class="bar-track">
                  <div
                    class="bar-fill"
                    class:is-peak={h === peakHour}
                    style="height: {barPercent(value, maxHour)}%"
                  ></div>
                </div>
                <span class="bar-label mono-num">{h % 3 === 0 ? h : ''}</span>
              </div>
            {/each}
          </div>
        </figure>

        <!-- Escuchas por día de la semana -->
        <figure
          class="chart-card"
          role="img"
          aria-label={peakWeekday !== null
            ? `Escuchas por día de la semana. Día más activo: ${WEEKDAY_LABELS[peakWeekday]} con ${maxWeekday} escuchas.`
            : 'Escuchas por día de la semana'}
        >
          <figcaption class="ranking-title">Escuchas por día</figcaption>
          <div class="bar-chart weekdays">
            {#each summary.playsByWeekday as value, d (d)}
              <div class="bar-col" title="{WEEKDAY_LABELS[d]}: {value} escuchas">
                <div class="bar-track">
                  <div
                    class="bar-fill"
                    class:is-peak={d === peakWeekday}
                    style="height: {barPercent(value, maxWeekday)}%"
                  ></div>
                </div>
                <span class="bar-label">{WEEKDAY_LABELS[d].charAt(0)}</span>
              </div>
            {/each}
          </div>
        </figure>
      </div>
    {/if}
  {/if}
</div>

<style>
  .stats-view-container {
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

  .stats-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
    margin-bottom: var(--space-5);
  }

  .title-block {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .stats-quick-links {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }

  .view-title {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
    letter-spacing: -0.02em;
  }

  .period-selector {
    display: inline-flex;
    gap: var(--space-2);
    outline: none;
  }

  .period-btn {
    padding: var(--space-2) var(--space-4);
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

  .period-btn.is-active {
    box-shadow: var(--neu-inset);
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .period-btn:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .kpi-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }

  .kpi-card,
  .ranking-card,
  .chart-card {
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    box-sizing: border-box;
  }

  .kpi-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-4);
  }

  .kpi-value {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .kpi-label {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .rankings-grid,
  .charts-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }

  .ranking-card,
  .chart-card {
    padding: var(--space-4);
    margin: 0;
  }

  .ranking-title {
    margin: 0 0 var(--space-3);
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .ranking-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }

  /* Filas planas (--neu-flat) */
  .ranking-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 36px;
    border-bottom: 1px solid var(--divider);
    box-shadow: var(--neu-flat);
  }

  .ranking-row:last-child {
    border-bottom: none;
  }

  .rank-num {
    width: 22px;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    text-align: right;
  }

  .rank-name {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    font-size: var(--fs-sm);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .rank-sub {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .rank-plays {
    font-size: var(--fs-xs);
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  /* Gráficos de barras con tokens */
  .bar-chart {
    display: flex;
    align-items: stretch;
    gap: 3px;
    height: 160px;
  }

  .bar-chart.weekdays {
    gap: var(--space-3);
  }

  .bar-col {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
  }

  .bar-track {
    flex: 1;
    width: 100%;
    display: flex;
    align-items: flex-end;
    background-color: var(--surface-row-hover);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }

  .bar-fill {
    width: 100%;
    background-color: var(--brand-magenta);
    border-radius: var(--radius-sm);
  }

  .bar-fill.is-peak {
    background-color: var(--text-accent);
  }

  .bar-label {
    height: 14px;
    font-size: 10px;
    line-height: 14px;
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
    max-width: 420px;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  :global([data-contrast='high']) .kpi-card,
  :global([data-contrast='high']) .ranking-card,
  :global([data-contrast='high']) .chart-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .kpi-card,
  :global([data-style='retro-jp']) .ranking-card,
  :global([data-style='retro-jp']) .chart-card {
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .period-btn {
    box-shadow: none;
    border-color: var(--text-secondary);
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .period-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='retro-jp']) .ranking-title,
  :global([data-style='retro-jp']) .kpi-label {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='bw']) .kpi-card,
  :global([data-style='bw']) .ranking-card,
  :global([data-style='bw']) .chart-card {
    background-color: var(--surface);
  }

  :global([data-style='bw']) .period-btn {
    box-shadow: none;
    border: 1px solid var(--divider);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .period-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .ranking-title,
  :global([data-style='bw']) .kpi-label,
  :global([data-style='bw']) .view-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .bar-track {
    background-color: var(--surface-elevated);
    border: 1px solid var(--divider);
  }

  :global([data-style='bw']) .bar-fill {
    border-radius: 0;
  }
</style>
