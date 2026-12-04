<script module lang="ts">
  import type { YearSummary } from '../lib/ipc/types';

  export interface DecadeGroup {
    /** Década (1990, 2000…) o `null` para las pistas sin año. */
    decade: number | null;
    label: string;
    trackCount: number;
    durationMs: number;
    /** Años de la década, del más reciente al más antiguo. */
    years: YearSummary[];
  }

  /** Rango de años (ambos extremos inclusivos) para filtrar la biblioteca. */
  export interface YearRange {
    from: number;
    to: number;
    label: string;
  }

  /** Agrupa los años por década (más reciente primero); las pistas sin año van al final. */
  export function groupYearsByDecade(years: YearSummary[]): DecadeGroup[] {
    const groups = new Map<number | null, DecadeGroup>();
    for (const y of years) {
      const decade = y.year === null ? null : (y.decade ?? Math.floor(y.year / 10) * 10);
      let group = groups.get(decade);
      if (!group) {
        group = {
          decade,
          label: decade === null ? 'Sin año' : `${decade}s`,
          trackCount: 0,
          durationMs: 0,
          years: [],
        };
        groups.set(decade, group);
      }
      group.trackCount += y.trackCount;
      group.durationMs += y.durationMs;
      group.years.push(y);
    }
    for (const g of groups.values()) {
      g.years.sort((a, b) => (b.year ?? 0) - (a.year ?? 0));
    }
    return Array.from(groups.values()).sort((a, b) => {
      if (a.decade === null) return 1;
      if (b.decade === null) return -1;
      return b.decade - a.decade;
    });
  }

  /** Duración acumulada legible: "3 h 12 min" o "42 min". */
  export function formatTotalDuration(ms: number): string {
    const totalMinutes = Math.max(0, Math.round(ms / 60_000));
    const hours = Math.floor(totalMinutes / 60);
    return hours > 0 ? `${hours} h ${totalMinutes % 60} min` : `${totalMinutes} min`;
  }

  export function decadeRange(decade: number): YearRange {
    return { from: decade, to: decade + 9, label: `${decade}s` };
  }
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import { libraryStore } from '../lib/stores';
  import Icon from '../lib/components/Icon.svelte';

  interface Props {
    onSelectRange: (range: YearRange) => void;
  }

  let { onSelectRange }: Props = $props();

  let isLoading = $state(true);
  let loadError = $state<string | null>(null);
  /** Estado de expansión fijado por el usuario (década -> abierto); por defecto solo la primera. */
  let userExpanded = $state<Record<string, boolean>>({});

  const groups = $derived(groupYearsByDecade(libraryStore.years));

  function keyOf(decade: number | null): string {
    return decade === null ? 'none' : String(decade);
  }

  function isExpanded(group: DecadeGroup, index: number): boolean {
    const key = keyOf(group.decade);
    return key in userExpanded ? userExpanded[key] : index === 0;
  }

  function toggle(group: DecadeGroup, index: number) {
    const key = keyOf(group.decade);
    userExpanded = { ...userExpanded, [key]: !isExpanded(group, index) };
  }

  onMount(() => {
    void libraryStore
      .loadYears()
      .catch((err: unknown) => {
        loadError = (err as Error)?.message || 'No se pudieron cargar los años.';
      })
      .finally(() => {
        isLoading = false;
      });
  });
</script>

<div class="years-view-container">
  <header class="years-header">
    <div class="title-block">
      <h1 class="view-title">Años y décadas</h1>
      <span class="count-badge">{groups.length} {groups.length === 1 ? 'década' : 'décadas'}</span>
    </div>
  </header>

  {#if loadError}
    <div class="empty-state" role="alert">
      <h2 class="empty-title">No se pudieron cargar los años</h2>
      <p class="empty-desc">{loadError}</p>
    </div>
  {:else if isLoading && groups.length === 0}
    <div class="empty-state" role="status">
      <p class="empty-desc">Cargando años…</p>
    </div>
  {:else if groups.length === 0}
    <div class="empty-state">
      <div class="empty-icon-ring"><Icon name="disc" size={36} /></div>
      <h2 class="empty-title">No hay pistas con año</h2>
      <p class="empty-desc">Añade carpetas a la biblioteca para explorar tu música por época.</p>
    </div>
  {:else}
    <div class="decades-list">
      {#each groups as group, gi (group.label)}
        {@const expanded = isExpanded(group, gi)}
        {@const panelId = `decade-panel-${keyOf(group.decade)}`}
        <section class="decade-block" aria-label="Década {group.label}">
          <div class="decade-header-row">
            <button
              type="button"
              class="decade-toggle"
              aria-expanded={expanded}
              aria-controls={panelId}
              onclick={() => toggle(group, gi)}
            >
              <span class="decade-chevron">
                <Icon name={expanded ? 'caret-down' : 'caret-right'} size={14} />
              </span>
              <span class="decade-label">{group.label}</span>
              <span class="decade-meta mono-num">
                {group.trackCount.toLocaleString('es-ES')} pistas · {formatTotalDuration(
                  group.durationMs,
                )}
              </span>
            </button>

            {#if group.decade !== null}
              {@const decade = group.decade}
              <button
                type="button"
                class="decade-open-btn"
                onclick={() => onSelectRange(decadeRange(decade))}
                aria-label="Ver las pistas de la década {group.label}"
              >
                <Icon name="music" size={13} />
                <span>Ver década</span>
              </button>
            {/if}
          </div>

          {#if expanded}
            <div class="years-rows" id={panelId}>
              {#each group.years as y (y.year ?? 'none')}
                {#if y.year !== null}
                  {@const year = y.year}
                  <button
                    type="button"
                    class="year-row"
                    onclick={() => onSelectRange({ from: year, to: year, label: String(year) })}
                    aria-label="Año {year}: {y.trackCount} pistas"
                  >
                    <span class="year-label mono-num">{year}</span>
                    <span class="year-tracks mono-num">
                      {y.trackCount.toLocaleString('es-ES')}
                      {y.trackCount === 1 ? 'pista' : 'pistas'}
                    </span>
                    <span class="year-duration mono-num">{formatTotalDuration(y.durationMs)}</span>
                  </button>
                {:else}
                  <div class="year-row is-static">
                    <span class="year-label">Sin año</span>
                    <span class="year-tracks mono-num">
                      {y.trackCount.toLocaleString('es-ES')}
                      {y.trackCount === 1 ? 'pista' : 'pistas'}
                    </span>
                    <span class="year-duration mono-num">{formatTotalDuration(y.durationMs)}</span>
                  </div>
                {/if}
              {/each}
            </div>
          {/if}
        </section>
      {/each}
    </div>
  {/if}
</div>

<style>
  .years-view-container {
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

  .years-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: var(--space-5);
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
  }

  .decades-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding-bottom: var(--space-6);
  }

  .decade-block {
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    padding: var(--space-2);
  }

  .decade-header-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .decade-toggle {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3);
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-family: inherit;
    text-align: left;
    cursor: pointer;
    border-radius: var(--radius-control);
  }

  .decade-toggle:hover {
    background-color: var(--surface-row-hover);
  }

  .decade-chevron {
    display: inline-flex;
    color: var(--text-secondary);
  }

  .decade-label {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
  }

  .decade-meta {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .decade-open-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    margin-right: var(--space-2);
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
    flex-shrink: 0;
  }

  .decade-open-btn:hover {
    color: var(--text-accent);
  }

  .decade-toggle:focus-visible,
  .decade-open-btn:focus-visible,
  .year-row:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  /* Filas de años planas (--neu-flat) */
  .years-rows {
    display: flex;
    flex-direction: column;
    padding: 0 var(--space-2) var(--space-2);
  }

  .year-row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    height: 40px;
    padding: 0 var(--space-4);
    border: none;
    border-top: 1px solid var(--divider);
    background-color: transparent;
    box-shadow: var(--neu-flat);
    color: var(--text-primary);
    font-family: inherit;
    text-align: left;
    cursor: pointer;
    box-sizing: border-box;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .year-row:hover {
    background-color: var(--surface-row-hover);
  }

  .year-row.is-static {
    cursor: default;
  }

  .year-row.is-static:hover {
    background-color: transparent;
  }

  .year-label {
    width: 72px;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
  }

  .year-tracks {
    flex: 1;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .year-duration {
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

  :global([data-contrast='high']) .decade-block {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .decade-block {
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .decade-label,
  :global([data-style='retro-jp']) .decade-meta,
  :global([data-style='retro-jp']) .decade-open-btn {
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .decade-open-btn {
    box-shadow: none;
    border-color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .decade-open-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .decade-block {
    background-color: var(--surface);
  }

  :global([data-style='bw']) .decade-label,
  :global([data-style='bw']) .decade-meta,
  :global([data-style='bw']) .decade-open-btn,
  :global([data-style='bw']) .view-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .decade-open-btn {
    box-shadow: none;
    border: 1px solid var(--divider);
  }

  :global([data-style='bw']) .decade-open-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .year-row {
    transition: none;
  }
</style>
