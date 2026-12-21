<script module lang="ts">
  import type { WrappedReport } from '../lib/ipc/types';
  import { formatListenTime } from './StatsView.svelte';

  export const MONTH_NAMES: readonly string[] = [
    'enero',
    'febrero',
    'marzo',
    'abril',
    'mayo',
    'junio',
    'julio',
    'agosto',
    'septiembre',
    'octubre',
    'noviembre',
    'diciembre',
  ];

  /** Máximo de años que ofrece el selector. */
  export const WRAPPED_MAX_YEARS = 12;

  /** Años del selector, del más reciente al más antiguo (siempre incluye `nowYear`). */
  export function wrappedYears(oldestYear: number | null, nowYear: number): number[] {
    const first = oldestYear === null ? nowYear : Math.min(oldestYear, nowYear);
    const years: number[] = [];
    for (let y = nowYear; y >= first && years.length < WRAPPED_MAX_YEARS; y -= 1) years.push(y);
    return years;
  }

  /** Nombre del mes (1..12) o `null` si no es válido. */
  export function monthName(month: number | null): string | null {
    if (month === null || !Number.isInteger(month) || month < 1 || month > 12) return null;
    return MONTH_NAMES[month - 1];
  }

  /** `true` si el informe no tiene ninguna escucha (estado vacío amable). */
  export function isWrappedEmpty(report: WrappedReport | null): boolean {
    return report === null || report.totalPlays === 0;
  }

  export interface WrappedCard {
    id: string;
    label: string;
    value: string;
    detail: string | null;
  }

  function plural(n: number, one: string, many: string): string {
    return `${n.toLocaleString('es-ES')} ${n === 1 ? one : many}`;
  }

  /**
   * Tarjetas del informe. Solo se incluyen las que tienen datos: un informe vacío no genera
   * tarjetas. `titleOf` resuelve el título de una pista (puede devolver `null`).
   */
  export function buildWrappedCards(
    report: WrappedReport,
    titleOf: (trackId: number) => string | null,
  ): WrappedCard[] {
    if (report.totalPlays === 0) return [];
    const cards: WrappedCard[] = [
      {
        id: 'plays',
        label: 'Reproducciones',
        value: report.totalPlays.toLocaleString('es-ES'),
        detail: formatListenTime(report.totalListenedMs),
      },
    ];
    const topTrack = report.topTracks[0];
    if (topTrack) {
      cards.push({
        id: 'top-track',
        label: 'Pista del año',
        value: titleOf(topTrack.trackId) ?? `Pista ${topTrack.trackId}`,
        detail: plural(topTrack.plays, 'reproducción', 'reproducciones'),
      });
    }
    const topArtist = report.topArtists[0];
    if (topArtist) {
      cards.push({
        id: 'top-artist',
        label: 'Artista del año',
        value: topArtist.artist,
        detail: plural(topArtist.plays, 'reproducción', 'reproducciones'),
      });
    }
    const topGenre = report.topGenres[0];
    if (topGenre) {
      cards.push({
        id: 'top-genre',
        label: 'Género del año',
        value: topGenre.genre,
        detail: plural(topGenre.plays, 'reproducción', 'reproducciones'),
      });
    }
    const month = monthName(report.topMonth);
    if (month) {
      cards.push({ id: 'top-month', label: 'Mes más activo', value: month, detail: null });
    }
    if (report.longestStreakDays > 0) {
      cards.push({
        id: 'streak',
        label: 'Racha más larga',
        value: plural(report.longestStreakDays, 'día', 'días'),
        detail: 'escuchando música sin faltar',
      });
    }
    if (report.newDiscoveries > 0) {
      cards.push({
        id: 'discoveries',
        label: 'Descubrimientos',
        value: report.newDiscoveries.toLocaleString('es-ES'),
        detail: report.newDiscoveries === 1 ? 'pista nueva este año' : 'pistas nuevas este año',
      });
    }
    if (report.firstTrackId !== null) {
      cards.push({
        id: 'first-track',
        label: 'Primera pista del año',
        value: titleOf(report.firstTrackId) ?? `Pista ${report.firstTrackId}`,
        detail: null,
      });
    }
    return cards;
  }

  /** Colores y tipografías del tema activo leídos de los tokens CSS (nunca literales). */
  export interface WrappedPalette {
    background: string;
    panel: string;
    textPrimary: string;
    textSecondary: string;
    accent: string;
    divider: string;
    fontSans: string;
    fontMono: string;
  }

  const TOKEN_FALLBACK_COLOR = 'currentColor';

  /** Lee un token CSS del elemento; con el token ausente devuelve `fallback`. */
  export function readToken(
    style: Pick<CSSStyleDeclaration, 'getPropertyValue'>,
    name: string,
    fallback: string,
  ): string {
    const value = style.getPropertyValue(name).trim();
    return value.length > 0 ? value : fallback;
  }

  export function readPalette(
    style: Pick<CSSStyleDeclaration, 'getPropertyValue'>,
  ): WrappedPalette {
    return {
      background: readToken(style, '--surface', TOKEN_FALLBACK_COLOR),
      panel: readToken(style, '--surface-elevated', TOKEN_FALLBACK_COLOR),
      textPrimary: readToken(style, '--text-primary', TOKEN_FALLBACK_COLOR),
      textSecondary: readToken(style, '--text-secondary', TOKEN_FALLBACK_COLOR),
      accent: readToken(style, '--text-accent', TOKEN_FALLBACK_COLOR),
      divider: readToken(style, '--divider', TOKEN_FALLBACK_COLOR),
      fontSans: readToken(style, '--font-sans', 'sans-serif'),
      fontMono: readToken(style, '--font-mono', 'monospace'),
    };
  }

  export const WRAPPED_CANVAS_WIDTH = 1080;
  export const WRAPPED_CANVAS_HEIGHT = 1350;

  /** Recorta `text` con puntos suspensivos para que quepa en `maxWidth` según `measure`. */
  export function fitText(
    text: string,
    maxWidth: number,
    measure: (value: string) => number,
  ): string {
    if (measure(text) <= maxWidth) return text;
    let end = text.length;
    while (end > 1 && measure(`${text.slice(0, end)}…`) > maxWidth) end -= 1;
    return `${text.slice(0, end)}…`;
  }

  /** Dibuja la tarjeta compartible del informe en un contexto 2D de 1080×1350. */
  export function drawWrappedImage(
    ctx: CanvasRenderingContext2D,
    report: WrappedReport,
    cards: readonly WrappedCard[],
    palette: WrappedPalette,
  ): void {
    const width = WRAPPED_CANVAS_WIDTH;
    const height = WRAPPED_CANVAS_HEIGHT;
    const margin = 72;
    const fit = (text: string, maxWidth: number) =>
      fitText(text, maxWidth, (value) => ctx.measureText(value).width);

    ctx.fillStyle = palette.background;
    ctx.fillRect(0, 0, width, height);

    ctx.textBaseline = 'alphabetic';
    ctx.textAlign = 'left';
    ctx.fillStyle = palette.accent;
    ctx.font = `bold 40px ${palette.fontMono}`;
    ctx.fillText('CX WRAPPED', margin, 120);

    ctx.fillStyle = palette.textPrimary;
    ctx.font = `bold 150px ${palette.fontSans}`;
    ctx.fillText(String(report.year), margin, 270);

    ctx.fillStyle = palette.textSecondary;
    ctx.font = `32px ${palette.fontSans}`;
    ctx.fillText('Tu año en música', margin, 326);

    // Cuadrícula de tarjetas (2 columnas, hasta 6)
    const gridTop = 380;
    const gap = 28;
    const cardWidth = (width - margin * 2 - gap) / 2;
    const cardHeight = 190;
    cards.slice(0, 6).forEach((card, index) => {
      const x = margin + (index % 2) * (cardWidth + gap);
      const y = gridTop + Math.floor(index / 2) * (cardHeight + gap);
      ctx.fillStyle = palette.panel;
      ctx.fillRect(x, y, cardWidth, cardHeight);
      ctx.fillStyle = palette.textSecondary;
      ctx.font = `bold 24px ${palette.fontMono}`;
      ctx.fillText(fit(card.label.toUpperCase(), cardWidth - 48), x + 24, y + 48);
      ctx.fillStyle = palette.textPrimary;
      ctx.font = `bold 44px ${palette.fontSans}`;
      ctx.fillText(fit(card.value, cardWidth - 48), x + 24, y + 112);
      if (card.detail) {
        ctx.fillStyle = palette.accent;
        ctx.font = `26px ${palette.fontSans}`;
        ctx.fillText(fit(card.detail, cardWidth - 48), x + 24, y + 156);
      }
    });

    // Pie
    ctx.fillStyle = palette.divider;
    ctx.fillRect(margin, height - 120, width - margin * 2, 2);
    ctx.fillStyle = palette.textSecondary;
    ctx.font = `28px ${palette.fontMono}`;
    ctx.fillText('CX Player', margin, height - 64);
  }
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import { historyQuery, statsSummary, trackGet, wrappedGet } from '../lib/ipc';
  import type { TrackRow } from '../lib/ipc/types';
  import Icon from '../lib/components/Icon.svelte';

  type RecapPeriod = 'week' | 'month' | 'year';

  interface Props {
    onBack?: () => void;
  }

  let { onBack }: Props = $props();

  const nowYear = new Date().getFullYear();

  let period = $state<RecapPeriod>('year');
  let periodDeltaPct = $state<number | null>(null);
  let year = $state(nowYear);
  let years = $state<number[]>([nowYear]);
  let report = $state<WrappedReport | null>(null);
  let isLoading = $state(true);
  let loadError = $state<string | null>(null);
  let trackMap = $state<Record<number, TrackRow>>({});
  let exportMessage = $state<string | null>(null);
  let rootEl = $state<HTMLElement | null>(null);
  let loadSeq = 0;

  const cards = $derived(
    report ? buildWrappedCards(report, (id) => trackMap[id]?.title ?? null) : [],
  );
  const empty = $derived(isWrappedEmpty(report));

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

  /**
   * Acota el selector al historial real y, si el año en curso aún no tiene escuchas pero hay
   * años anteriores, empieza por el último año con historial (así no se abre en vacío).
   */
  async function loadYears() {
    try {
      const first = await historyQuery({ offset: 0, limit: 1 });
      if (first.total > 0) {
        const oldest = await historyQuery({ offset: first.total - 1, limit: 1 });
        const at = oldest.items[0]?.playedAt;
        const newest = first.items[0]?.playedAt;
        if (at !== undefined) {
          years = wrappedYears(new Date(at * 1000).getFullYear(), nowYear);
          if (newest !== undefined) {
            const newestYear = new Date(newest * 1000).getFullYear();
            if (years.includes(newestYear)) year = newestYear;
          }
          return;
        }
      }
    } catch {
      // Sin historial accesible solo se ofrece el año en curso.
    }
    years = wrappedYears(null, nowYear);
  }

  async function load() {
    const seq = ++loadSeq;
    isLoading = true;
    loadError = null;
    exportMessage = null;
    periodDeltaPct = null;
    try {
      if (period === 'year') {
        const result = await wrappedGet(year);
        if (seq !== loadSeq) return;
        await resolveTracks([
          ...result.topTracks.map((t) => t.trackId),
          ...(result.firstTrackId !== null ? [result.firstTrackId] : []),
        ]);
        if (seq !== loadSeq) return;
        report = result;
      } else {
        const spanSecs = period === 'week' ? 7 * 86_400 : 30 * 86_400;
        const nowSecs = Math.floor(Date.now() / 1000);
        const [cur, prev] = await Promise.all([
          statsSummary({ from: nowSecs - spanSecs, to: nowSecs }),
          statsSummary({ from: nowSecs - spanSecs * 2, to: nowSecs - spanSecs }),
        ]);
        if (seq !== loadSeq) return;
        await resolveTracks(cur.topTracks.map((t) => t.trackId));
        if (seq !== loadSeq) return;
        if (prev.totalListenedMs > 0) {
          periodDeltaPct = Math.round(
            ((cur.totalListenedMs - prev.totalListenedMs) / prev.totalListenedMs) * 100,
          );
        }
        report = {
          year: nowYear,
          from: nowSecs - spanSecs,
          to: nowSecs,
          totalPlays: cur.totalPlays,
          totalListenedMs: cur.totalListenedMs,
          uniqueTracks: cur.uniqueTracks,
          uniqueArtists: cur.uniqueArtists,
          topTracks: cur.topTracks,
          topArtists: cur.topArtists,
          topGenres: [],
          topMonth: null,
          longestStreakDays: 0,
          firstTrackId: cur.topTracks[0]?.trackId ?? null,
          newDiscoveries: 0,
          playsByHour: cur.playsByHour,
          playsByWeekday: cur.playsByWeekday,
        };
      }
    } catch (err) {
      if (seq === loadSeq) {
        report = null;
        loadError = (err as Error)?.message || 'No se pudo cargar tu Recap.';
      }
    } finally {
      if (seq === loadSeq) isLoading = false;
    }
  }

  function selectPeriod(next: RecapPeriod) {
    if (next === period) return;
    period = next;
    void load();
  }

  function selectYear(next: number) {
    if (next === year) return;
    year = next;
    void load();
  }

  function handleYearKeydown(e: KeyboardEvent) {
    const idx = years.indexOf(year);
    let nextIdx = idx;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') nextIdx = (idx + 1) % years.length;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      nextIdx = (idx - 1 + years.length) % years.length;
    } else return;
    e.preventDefault();
    e.stopPropagation();
    selectYear(years[nextIdx]);
    const buttons = (e.currentTarget as HTMLElement).querySelectorAll<HTMLButtonElement>(
      'button[role="radio"]',
    );
    buttons[nextIdx]?.focus();
  }

  /** Exporta la tarjeta como PNG dibujada en un canvas con los colores del tema activo. */
  function exportImage() {
    exportMessage = null;
    if (!report || !rootEl) return;
    const canvas = document.createElement('canvas');
    canvas.width = WRAPPED_CANVAS_WIDTH;
    canvas.height = WRAPPED_CANVAS_HEIGHT;
    const ctx = canvas.getContext('2d');
    if (!ctx) {
      exportMessage = 'Este entorno no permite dibujar la imagen.';
      return;
    }
    drawWrappedImage(ctx, report, cards, readPalette(getComputedStyle(rootEl)));
    const filename = `cx-wrapped-${report.year}.png`;
    canvas.toBlob((blob) => {
      if (!blob) {
        exportMessage = 'No se pudo generar la imagen.';
        return;
      }
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = filename;
      document.body.appendChild(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 2_000);
      exportMessage = `Imagen exportada: ${filename}`;
    }, 'image/png');
  }

  onMount(() => {
    void loadYears().then(load);
  });
</script>

<div class="wrapped-view-container" bind:this={rootEl}>
  <header class="wrapped-header">
    <div class="title-block">
      {#if onBack}
        <button type="button" class="back-btn" onclick={() => onBack?.()}>
          <Icon name="arrow-left" size={14} />
          <span>Descubrir</span>
        </button>
      {/if}
      <h1 class="view-title">Recap · CX Wrapped</h1>
    </div>

    <div class="header-controls">
      <div class="period-selector" role="group" aria-label="Periodo del Recap">
        <button
          type="button"
          class="year-btn"
          class:is-active={period === 'week'}
          onclick={() => selectPeriod('week')}
        >
          Semana
        </button>
        <button
          type="button"
          class="year-btn"
          class:is-active={period === 'month'}
          onclick={() => selectPeriod('month')}
        >
          Mes
        </button>
        <button
          type="button"
          class="year-btn"
          class:is-active={period === 'year'}
          onclick={() => selectPeriod('year')}
        >
          Año
        </button>
      </div>

      {#if period === 'year'}
        <div
          class="year-selector"
          role="radiogroup"
          aria-label="Año del informe"
          tabindex="-1"
          onkeydown={handleYearKeydown}
        >
          {#each years as y (y)}
            <button
              type="button"
              class="year-btn mono-num"
              class:is-active={year === y}
              role="radio"
              aria-checked={year === y}
              tabindex={year === y ? 0 : -1}
              onclick={() => selectYear(y)}
            >
              {y}
            </button>
          {/each}
        </div>
      {/if}

      <button type="button" class="export-btn" disabled={empty || isLoading} onclick={exportImage}>
        <Icon name="export" size={14} />
        <span>Exportar imagen</span>
      </button>
    </div>
  </header>

  {#if exportMessage}
    <p class="export-note" role="status">{exportMessage}</p>
  {/if}

  {#if loadError}
    <div class="empty-state" role="alert">
      <h2 class="empty-title">No se pudo cargar tu Wrapped</h2>
      <p class="empty-desc">{loadError}</p>
    </div>
  {:else if !report && isLoading}
    <div class="empty-state" role="status">
      <p class="empty-desc">Preparando tu año en música…</p>
    </div>
  {:else if empty}
    <div class="empty-state" data-empty="true">
      <div class="empty-icon-ring"><Icon name="sparkle" size={36} /></div>
      <h2 class="empty-title">Aún no hay Wrapped de {year}</h2>
      <p class="empty-desc">
        Tu resumen se construye con las canciones que escuchas. Reproduce música durante el año
        {years.length > 1 ? 'o prueba con otro año' : ''} y vuelve aquí para verlo.
      </p>
    </div>
  {:else if report}
    <section class="hero" aria-label="Resumen de {report.year}">
      <span class="hero-kicker">
        {period === 'week'
          ? 'Últimos 7 días en música'
          : period === 'month'
            ? 'Últimos 30 días en música'
            : `Tu ${report.year} en música`}
      </span>
      <span class="hero-value mono-num">
        {Math.max(0, Math.round(report.totalListenedMs / 60_000)).toLocaleString('es-ES')}
      </span>
      <span class="hero-label">
        minutos de música · {report.totalPlays.toLocaleString('es-ES')} reproducciones
        {#if periodDeltaPct !== null}
          · {periodDeltaPct >= 0 ? '▲' : '▼'} {Math.abs(periodDeltaPct)}% vs periodo anterior
        {/if}
      </span>
    </section>

    <section class="card-grid" aria-label="Tarjetas del año">
      {#each cards as card (card.id)}
        <article class="wrapped-card" data-card={card.id}>
          <span class="card-label">{card.label}</span>
          <span class="card-value" title={card.value}>{card.value}</span>
          {#if card.detail}<span class="card-detail">{card.detail}</span>{/if}
        </article>
      {/each}
    </section>

    <div class="rankings-grid">
      <section class="ranking-card" aria-labelledby="wrapped-top-tracks">
        <h2 class="ranking-title" id="wrapped-top-tracks">Tus pistas del año</h2>
        <ol class="ranking-list">
          {#each report.topTracks.slice(0, 5) as t, i (t.trackId)}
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

      <section class="ranking-card" aria-labelledby="wrapped-top-artists">
        <h2 class="ranking-title" id="wrapped-top-artists">Tus artistas del año</h2>
        <ol class="ranking-list">
          {#each report.topArtists.slice(0, 5) as a, i (a.artist)}
            <li class="ranking-row">
              <span class="rank-num mono-num">{i + 1}</span>
              <span class="rank-name" title={a.artist}>{a.artist}</span>
              <span class="rank-plays mono-num">{a.plays}</span>
            </li>
          {/each}
        </ol>
      </section>
    </div>
  {/if}
</div>

<style>
  .wrapped-view-container {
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

  .wrapped-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
    margin-bottom: var(--space-5);
  }

  .title-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .back-btn {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    cursor: pointer;
  }

  .back-btn:hover {
    color: var(--text-primary);
  }

  .back-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .view-title {
    margin: 0;
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    letter-spacing: -0.02em;
  }

  .header-controls {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .period-selector,
  .year-selector {
    display: inline-flex;
    gap: var(--space-2);
    flex-wrap: wrap;
    outline: none;
  }

  .year-btn,
  .export-btn {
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

  .export-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }

  .export-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .year-btn.is-active {
    box-shadow: var(--neu-inset);
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .year-btn:focus-visible,
  .export-btn:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .export-note {
    margin: 0 0 var(--space-4);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-6) var(--space-4);
    margin-bottom: var(--space-5);
    border-radius: var(--radius-panel);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    text-align: center;
  }

  .hero-kicker {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-accent);
  }

  .hero-value {
    font-size: var(--fs-2xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    line-height: 1.1;
  }

  .hero-label {
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .card-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }

  .wrapped-card,
  .ranking-card {
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    box-sizing: border-box;
  }

  .wrapped-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-4);
    min-width: 0;
  }

  .card-label {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .card-value {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .card-detail {
    font-size: var(--fs-xs);
    color: var(--text-accent);
  }

  .rankings-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }

  .ranking-card {
    padding: var(--space-4);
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

  :global([data-contrast='high']) .hero,
  :global([data-contrast='high']) .wrapped-card,
  :global([data-contrast='high']) .ranking-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .hero,
  :global([data-style='retro-jp']) .wrapped-card,
  :global([data-style='retro-jp']) .ranking-card {
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .year-btn,
  :global([data-style='retro-jp']) .export-btn {
    box-shadow: none;
    border-color: var(--text-secondary);
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .year-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='retro-jp']) .card-label,
  :global([data-style='retro-jp']) .ranking-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='bw']) .hero,
  :global([data-style='bw']) .wrapped-card,
  :global([data-style='bw']) .ranking-card {
    background-color: var(--surface);
    border-radius: 0;
    border: 1px solid var(--divider);
    box-shadow: none;
  }

  :global([data-style='bw']) .year-btn,
  :global([data-style='bw']) .export-btn {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: 0;
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .year-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .card-label,
  :global([data-style='bw']) .ranking-title,
  :global([data-style='bw']) .view-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
</style>
