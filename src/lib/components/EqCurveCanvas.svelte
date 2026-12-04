<script module lang="ts">
  export interface EqCanvasColors {
    grid: string;
    gridLabel: string;
    zeroLine: string;
    curve: string;
    curveFill: string;
    curveOff: string;
    fontMono: string;
  }

  /**
   * Lee los colores del ecualizador desde las variables CSS de `tokens.css` mediante
   * `getComputedStyle`, sin ningún literal de color en el componente.
   */
  export function readEqColors(doc?: Document): EqCanvasColors {
    const targetDoc = doc ?? (typeof document !== 'undefined' ? document : undefined);
    if (!targetDoc || typeof getComputedStyle === 'undefined') {
      return {
        grid: 'currentColor',
        gridLabel: 'currentColor',
        zeroLine: 'currentColor',
        curve: 'currentColor',
        curveFill: 'transparent',
        curveOff: 'currentColor',
        fontMono: 'monospace',
      };
    }
    const styles = getComputedStyle(targetDoc.documentElement);
    const read = (name: string, fallback: string) =>
      styles.getPropertyValue(name).trim() || fallback;
    const curve = read('--eq-curve', read('--brand-magenta', 'currentColor'));
    return {
      grid: read('--eq-grid', read('--divider', 'currentColor')),
      gridLabel: read('--eq-grid-label', read('--text-muted', 'currentColor')),
      zeroLine: read('--eq-zero-line', read('--text-secondary', 'currentColor')),
      curve,
      curveFill: read('--eq-curve-fill', 'transparent'),
      curveOff: read('--eq-curve-off', read('--text-muted', curve)),
      fontMono: read('--font-mono', 'monospace'),
    };
  }

  /** Margen interior (px) entre el borde del lienzo y el área de trazado. */
  export const EQ_CANVAS_PAD = 16;
</script>

<script lang="ts">
  import type { EqBand } from '../ipc/types';
  import {
    EQ_BAND_KIND_LABELS,
    EQ_MAX_GAIN_DB,
    EQ_MIN_GAIN_DB,
    bandIgnoresGain,
    clampBand,
    clampFreq,
    combinedCurve,
    formatFreq,
    formatGain,
    freqToRatio,
    gainToRatio,
    ratioToFreq,
    ratioToGain,
  } from '../eq-math';

  interface Props {
    bands: EqBand[];
    preampDb?: number;
    enabled?: boolean;
    selectedIndex?: number | null;
    height?: number;
    onchange?: (bands: EqBand[]) => void;
    onselect?: (index: number | null) => void;
    onremove?: (index: number) => void;
  }

  let {
    bands,
    preampDb = 0,
    enabled = true,
    selectedIndex = null,
    height = 240,
    onchange,
    onselect,
    onremove,
  }: Props = $props();

  const GRID_FREQS = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];
  const GRID_DB = [-24, -12, 0, 12, 24];

  let container = $state<HTMLDivElement | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let size = $state({ w: 0, h: 0 });
  let themeTick = $state(0);
  let hoverIndex = $state<number | null>(null);
  let dragIndex = $state<number | null>(null);

  const pad = EQ_CANVAS_PAD;

  function handleStyle(band: EqBand): string {
    const rx = freqToRatio(band.freqHz);
    const ry = bandIgnoresGain(band.kind) ? gainToRatio(0) : gainToRatio(band.gainDb);
    return `left: calc(${pad}px + (100% - ${pad * 2}px) * ${rx}); top: calc(${pad}px + (100% - ${pad * 2}px) * ${ry});`;
  }

  function handleLabel(band: EqBand, index: number): string {
    const gain = bandIgnoresGain(band.kind) ? '' : `, ${formatGain(band.gainDb)}`;
    return `Banda ${index + 1}, ${EQ_BAND_KIND_LABELS[band.kind]}, ${formatFreq(band.freqHz)}${gain}, Q ${band.q.toFixed(2)}`;
  }

  function replaceBand(index: number, patch: Partial<EqBand>) {
    const next = bands.map((b, i) => (i === index ? clampBand({ ...b, ...patch }) : { ...b }));
    onchange?.(next);
  }

  function select(index: number | null) {
    onselect?.(index);
  }

  // --- Arrastre con puntero ---
  function onHandlePointerDown(event: PointerEvent, index: number) {
    if (event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    dragIndex = index;
    select(index);
  }

  function onHandlePointerMove(event: PointerEvent, index: number) {
    if (dragIndex !== index || !container) return;
    const rect = container.getBoundingClientRect();
    const innerW = rect.width - pad * 2;
    const innerH = rect.height - pad * 2;
    if (innerW <= 0 || innerH <= 0) return;
    const rx = (event.clientX - rect.left - pad) / innerW;
    const ry = (event.clientY - rect.top - pad) / innerH;
    const band = bands[index];
    if (!band) return;
    const patch: Partial<EqBand> = { freqHz: clampFreq(ratioToFreq(rx)) };
    if (!bandIgnoresGain(band.kind)) patch.gainDb = ratioToGain(ry);
    replaceBand(index, patch);
  }

  function onHandlePointerUp(event: PointerEvent, index: number) {
    if (dragIndex !== index) return;
    dragIndex = null;
    try {
      (event.currentTarget as HTMLElement).releasePointerCapture(event.pointerId);
    } catch {
      // El puntero ya no estaba capturado.
    }
  }

  // --- Teclado: Tab entre bandas; flechas ajustan frecuencia y ganancia; Re Pág / Av Pág ajustan Q ---
  function onHandleKeyDown(event: KeyboardEvent, index: number) {
    const band = bands[index];
    if (!band) return;
    const octaveStep = event.shiftKey ? 1 / 3 : 1 / 12;
    const gainStep = event.shiftKey ? 2 : event.altKey ? 0.1 : 0.5;
    switch (event.key) {
      case 'ArrowLeft':
        replaceBand(index, { freqHz: band.freqHz * Math.pow(2, -octaveStep) });
        break;
      case 'ArrowRight':
        replaceBand(index, { freqHz: band.freqHz * Math.pow(2, octaveStep) });
        break;
      case 'ArrowUp':
        if (bandIgnoresGain(band.kind)) return;
        replaceBand(index, { gainDb: band.gainDb + gainStep });
        break;
      case 'ArrowDown':
        if (bandIgnoresGain(band.kind)) return;
        replaceBand(index, { gainDb: band.gainDb - gainStep });
        break;
      case 'PageUp':
        replaceBand(index, { q: band.q * 1.1 });
        break;
      case 'PageDown':
        replaceBand(index, { q: band.q / 1.1 });
        break;
      case 'Delete':
      case 'Backspace':
        onremove?.(index);
        break;
      default:
        return;
    }
    event.preventDefault();
  }

  // --- Rueda: ajusta Q de la banda bajo el puntero (o de la seleccionada) ---
  function handleWheel(event: WheelEvent) {
    const index = hoverIndex ?? selectedIndex;
    if (index === null || index === undefined) return;
    const band = bands[index];
    if (!band || event.deltaY === 0) return;
    event.preventDefault();
    const factor = event.shiftKey ? 1.02 : 1.1;
    replaceBand(index, { q: event.deltaY < 0 ? band.q * factor : band.q / factor });
  }

  $effect(() => {
    const el = container;
    if (!el) return;
    el.addEventListener('wheel', handleWheel, { passive: false });
    return () => el.removeEventListener('wheel', handleWheel);
  });

  // --- Tamaño y cambios de tema ---
  $effect(() => {
    const el = container;
    if (!el) return;
    size = { w: el.clientWidth, h: el.clientHeight };
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      size = { w: el.clientWidth, h: el.clientHeight };
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  $effect(() => {
    if (typeof MutationObserver === 'undefined' || typeof document === 'undefined') return;
    const observer = new MutationObserver(() => {
      themeTick += 1;
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-style', 'data-theme', 'data-contrast'],
    });
    return () => observer.disconnect();
  });

  // --- Dibujo ---
  $effect(() => {
    // Dependencias reactivas del dibujo.
    void themeTick;
    const { w, h } = size;
    const currentBands = bands.map((b) => ({ ...b }));
    const currentPreamp = preampDb;
    const isOn = enabled;
    const cv = canvas;
    if (!cv || w <= 0 || h <= 0) return;
    const ctx = cv.getContext('2d');
    if (!ctx) return;

    const dpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;
    cv.width = Math.round(w * dpr);
    cv.height = Math.round(h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    const colors = readEqColors();
    const innerW = w - pad * 2;
    const innerH = h - pad * 2;
    const xOf = (freq: number) => pad + freqToRatio(freq) * innerW;
    const yOf = (db: number) => pad + gainToRatio(db) * innerH;

    ctx.font = `10px ${colors.fontMono}`;
    ctx.lineWidth = 1;

    // Rejilla de frecuencias
    ctx.strokeStyle = colors.grid;
    ctx.fillStyle = colors.gridLabel;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'bottom';
    for (const f of GRID_FREQS) {
      const x = Math.round(xOf(f)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(x, pad);
      ctx.lineTo(x, pad + innerH);
      ctx.stroke();
      if (f === 20 || f === 100 || f === 1000 || f === 10000) {
        ctx.fillText(f >= 1000 ? `${f / 1000}k` : String(f), x, h - 2);
      }
    }

    // Rejilla de ganancia
    ctx.textAlign = 'left';
    ctx.textBaseline = 'middle';
    for (const db of GRID_DB) {
      const y = Math.round(yOf(db)) + 0.5;
      ctx.strokeStyle = db === 0 ? colors.zeroLine : colors.grid;
      ctx.beginPath();
      ctx.moveTo(pad, y);
      ctx.lineTo(pad + innerW, y);
      ctx.stroke();
      if (db !== EQ_MIN_GAIN_DB && db !== EQ_MAX_GAIN_DB) {
        ctx.fillStyle = colors.gridLabel;
        ctx.fillText(`${db > 0 ? '+' : ''}${db}`, 2, y - 7);
      }
    }

    // Curva combinada
    const count = Math.min(400, Math.max(64, Math.floor(innerW / 3)));
    const { freqs, db } = combinedCurve(currentBands, currentPreamp, count);
    const zeroY = yOf(0);
    const clampY = (y: number) => Math.min(pad + innerH, Math.max(pad, y));

    ctx.save();
    ctx.globalAlpha = isOn ? 1 : 0.55;
    ctx.beginPath();
    freqs.forEach((f, i) => {
      const x = xOf(f);
      const y = clampY(yOf(db[i]));
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.lineTo(xOf(freqs[freqs.length - 1]), zeroY);
    ctx.lineTo(xOf(freqs[0]), zeroY);
    ctx.closePath();
    ctx.fillStyle = isOn ? colors.curveFill : 'transparent';
    ctx.fill();

    ctx.beginPath();
    freqs.forEach((f, i) => {
      const x = xOf(f);
      const y = clampY(yOf(db[i]));
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.strokeStyle = isOn ? colors.curve : colors.curveOff;
    ctx.lineWidth = 2;
    if (!isOn) ctx.setLineDash([6, 4]);
    ctx.stroke();
    ctx.restore();
  });
</script>

<div
  class="eq-curve"
  class:is-off={!enabled}
  bind:this={container}
  style="height: {height}px;"
  role="group"
  aria-label="Curva del ecualizador: {bands.length} bandas. Tab para cambiar de banda; flechas para frecuencia y ganancia; Re Pág y Av Pág para Q"
>
  <canvas class="eq-canvas" bind:this={canvas} aria-hidden="true"></canvas>

  {#each bands as band, i (i)}
    <div
      class="eq-handle"
      class:is-selected={selectedIndex === i}
      class:is-dragging={dragIndex === i}
      style={handleStyle(band)}
      role="slider"
      tabindex="0"
      aria-orientation="vertical"
      aria-label={handleLabel(band, i)}
      aria-valuemin={EQ_MIN_GAIN_DB}
      aria-valuemax={EQ_MAX_GAIN_DB}
      aria-valuenow={bandIgnoresGain(band.kind) ? 0 : band.gainDb}
      aria-valuetext={handleLabel(band, i)}
      title={handleLabel(band, i)}
      onpointerdown={(e) => onHandlePointerDown(e, i)}
      onpointermove={(e) => onHandlePointerMove(e, i)}
      onpointerup={(e) => onHandlePointerUp(e, i)}
      onpointercancel={(e) => onHandlePointerUp(e, i)}
      onpointerenter={() => (hoverIndex = i)}
      onpointerleave={() => (hoverIndex = hoverIndex === i ? null : hoverIndex)}
      onfocus={() => select(i)}
      onkeydown={(e) => onHandleKeyDown(e, i)}
    >
      <span class="eq-handle-num">{i + 1}</span>
    </div>
  {/each}
</div>

<style>
  .eq-curve {
    position: relative;
    width: 100%;
    box-sizing: border-box;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    overflow: hidden;
    touch-action: none;
    user-select: none;
  }

  .eq-canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
    pointer-events: none;
  }

  .eq-handle {
    position: absolute;
    width: 22px;
    height: 22px;
    margin: -11px 0 0 -11px;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-round);
    border: 2px solid var(--eq-handle-ring);
    background-color: var(--eq-handle-fill);
    color: var(--eq-handle-ink);
    cursor: grab;
    outline: none;
    touch-action: none;
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .eq-curve.is-off .eq-handle {
    border-color: var(--eq-curve-off);
    opacity: 0.75;
  }

  .eq-handle-num {
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: var(--fw-bold);
    font-variant-numeric: tabular-nums;
    line-height: 1;
    pointer-events: none;
  }

  /* Doble codificación de la selección: tamaño + contorno, no solo color. */
  .eq-handle.is-selected {
    transform: scale(1.18);
    border-color: var(--eq-handle-ring-active);
    outline: 2px solid var(--eq-handle-ring-active);
    outline-offset: 2px;
  }

  .eq-handle.is-dragging {
    cursor: grabbing;
  }

  .eq-handle:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-contrast='high']) .eq-curve {
    border: 1px solid var(--border-contrast);
  }

  /* retro-jp: marco plano de instrumento, sin relieve blando */
  :global([data-style='retro-jp']) .eq-curve {
    box-shadow: none;
    border: 1.5px solid var(--text-secondary);
    border-radius: var(--radius-sm);
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .eq-handle {
    border-radius: 6px;
  }

  /* bw: marco de regla editorial, asas cuadradas */
  :global([data-style='bw']) .eq-curve {
    box-shadow: none;
    border: var(--control-border);
    border-radius: 0;
  }

  :global([data-style='bw']) .eq-handle {
    border-radius: 0;
    transition: none;
  }
</style>
