<script lang="ts">
  import { MOODBAR_SEGMENTS, moodbarSegment } from '../ipc';
  import type { AbLoop } from '../ipc/types';
  import { settingsStore, visualStore } from '../stores';

  interface Props {
    waveform: number[] | null;
    positionMs: number;
    durationMs: number;
    abLoop?: AbLoop;
    ariaLabel?: string;
    onSeek: (targetMs: number) => void;
    onScrub?: (active: boolean, posMs?: number) => void;
  }

  let {
    waveform,
    positionMs,
    durationMs,
    abLoop,
    ariaLabel = 'Posición de reproducción con forma de onda',
    onSeek,
    onScrub,
  }: Props = $props();

  let trackEl = $state<HTMLDivElement | null>(null);
  // Área útil (sin padding) sobre la que se mapean barras, playhead, marcadores y clics
  let areaEl = $state<HTMLDivElement | null>(null);
  let isDragging = $state(false);
  let hoverPct = $state<number | null>(null);

  const hasRealWaveform = $derived(Boolean(waveform && waveform.length > 0));
  const bars = $derived(hasRealWaveform && waveform ? waveform : []);

  // --- Moodbar (design-tokens §6.2) + Waveform en Canvas (0 nodos DOM por barra) ---
  let moodCanvas = $state<HTMLCanvasElement | null>(null);
  let unplayedCanvas = $state<HTMLCanvasElement | null>(null);
  let playedCanvas = $state<HTMLCanvasElement | null>(null);
  let areaWidth = $state(0);
  let areaHeight = $state(0);
  let styleRevision = $state(0);
  const moodbar = $derived(
    settingsStore.settings.showMoodbar === true ? visualStore.moodbar : null,
  );

  // Canvas auxiliares reutilizables para moodbar (evita crear elementos en cada redibujo)
  let moodScratchCanvas: HTMLCanvasElement | null = null;
  let moodStripCanvas: HTMLCanvasElement | null = null;

  // Mide el área útil para dimensionar los canvas con la densidad de píxeles del dispositivo
  $effect(() => {
    const el = areaEl;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect) {
        areaWidth = rect.width;
        areaHeight = rect.height;
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  // Observa cambios de tema, estilo, contraste o acento dinámico (--dyn-accent-source)
  $effect(() => {
    if (typeof document === 'undefined' || typeof MutationObserver === 'undefined') return;
    const observer = new MutationObserver(() => {
      styleRevision += 1;
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-style', 'data-theme', 'data-contrast', 'style'],
    });
    return () => observer.disconnect();
  });

  /** Color de un token (`--mood-*`) como `[r, g, b]`, resuelto por el navegador (sin literales). */
  function readTokenRgb(
    scratch: CanvasRenderingContext2D,
    canvas: HTMLCanvasElement,
    token: string,
  ) {
    const value = getComputedStyle(canvas).getPropertyValue(token).trim();
    scratch.clearRect(0, 0, 1, 1);
    scratch.fillStyle = value;
    scratch.fillRect(0, 0, 1, 1);
    const px = scratch.getImageData(0, 0, 1, 1).data;
    return [px[0], px[1], px[2]] as const;
  }

  /** Dibuja una barra vertical con esquinas redondeadas opcionales en coordenadas lógicas. */
  function fillBarRect(
    ctx: CanvasRenderingContext2D,
    x: number,
    y: number,
    w: number,
    h: number,
    radius: number,
  ) {
    const r = Math.min(radius, w * 0.5, h * 0.5);
    if (r <= 0.1) {
      ctx.fillRect(x, y, w, h);
      return;
    }
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.lineTo(x + w - r, y);
    ctx.quadraticCurveTo(x + w, y, x + w, y + r);
    ctx.lineTo(x + w, y + h - r);
    ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
    ctx.lineTo(x + r, y + h);
    ctx.quadraticCurveTo(x, y + h, x, y + h - r);
    ctx.lineTo(x, y + r);
    ctx.quadraticCurveTo(x, y, x + r, y);
    ctx.closePath();
    ctx.fill();
  }

  /** Dibuja las barras de forma de onda en un canvas (se ejecuta solo al cambiar pista, tamaño o tema). */
  function drawWaveformLayer(
    canvas: HTMLCanvasElement,
    peaks: readonly number[],
    w: number,
    h: number,
    maxBarWidth: number,
    radius: number,
  ) {
    const dpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;
    canvas.width = Math.max(1, Math.round(w * dpr));
    canvas.height = Math.max(1, Math.round(h * dpr));
    const ctx = canvas.getContext('2d');
    if (!ctx || peaks.length === 0) return;

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = getComputedStyle(canvas).color;

    const count = peaks.length;
    const slotW = w / count;
    const barW = Math.max(1, Math.min(maxBarWidth, slotW - 2));
    for (let i = 0; i < count; i++) {
      const peak = peaks[i] ?? 0;
      const heightRatio = Math.max(12, Math.min(100, Math.round(peak * 100))) / 100;
      const barH = Math.max(1, h * heightRatio);
      const x = i * slotW + (slotW - barW) * 0.5;
      const y = (h - barH) * 0.5;
      fillBarRect(ctx, x, y, barW, barH, radius);
    }
  }

  /** Dibuja la moodbar: cada segmento mezcla los tres tokens según su energía [graves, medios, agudos]. */
  function drawMoodbar(canvas: HTMLCanvasElement, data: readonly number[], w: number, h: number) {
    const dpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;
    canvas.width = Math.max(1, Math.round(w * dpr));
    canvas.height = Math.max(1, Math.round(h * dpr));
    const ctx = canvas.getContext('2d');
    if (!moodScratchCanvas) {
      moodScratchCanvas = document.createElement('canvas');
      moodScratchCanvas.width = 1;
      moodScratchCanvas.height = 1;
    }
    if (!moodStripCanvas) {
      moodStripCanvas = document.createElement('canvas');
      moodStripCanvas.width = MOODBAR_SEGMENTS;
      moodStripCanvas.height = 1;
    }
    const scratch = moodScratchCanvas.getContext('2d', { willReadFrequently: true });
    const stripCtx = moodStripCanvas.getContext('2d');
    if (!ctx || !scratch || !stripCtx) return;

    const low = readTokenRgb(scratch, canvas, '--mood-low');
    const mid = readTokenRgb(scratch, canvas, '--mood-mid');
    const high = readTokenRgb(scratch, canvas, '--mood-high');
    const image = stripCtx.createImageData(MOODBAR_SEGMENTS, 1);
    for (let i = 0; i < MOODBAR_SEGMENTS; i++) {
      const [l, m, hi] = moodbarSegment(data, i);
      const sum = l + m + hi;
      const weights = sum > 0.001 ? [l / sum, m / sum, hi / sum] : [0, 1, 0];
      for (let c = 0; c < 3; c++) {
        image.data[i * 4 + c] = Math.round(
          low[c] * weights[0] + mid[c] * weights[1] + high[c] * weights[2],
        );
      }
      // La intensidad total del segmento modula la opacidad (silencio = casi transparente).
      const peak = Math.max(l, m, hi);
      image.data[i * 4 + 3] = Math.round(255 * (0.25 + 0.75 * peak));
    }
    stripCtx.putImageData(image, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.imageSmoothingEnabled = true;
    ctx.drawImage(moodStripCanvas, 0, 0, MOODBAR_SEGMENTS, 1, 0, 0, canvas.width, canvas.height);
  }

  $effect(() => {
    const uCanvas = unplayedCanvas;
    const pCanvas = playedCanvas;
    const data = bars;
    const w = areaWidth;
    const h = areaHeight;
    const style = settingsStore.settings.uiStyle;
    void settingsStore.settings.theme;
    void settingsStore.settings.highContrast;
    void moodbar;
    void styleRevision;
    if (!uCanvas || !pCanvas || w <= 0 || h <= 0) return;
    const isBw = style === 'bw';
    const isRetroJp = style === 'retro-jp';
    const maxBarWidth = isBw ? 2 : 6;
    const radius = isBw || isRetroJp ? 0 : 2;
    drawWaveformLayer(uCanvas, data, w, h, maxBarWidth, radius);
    drawWaveformLayer(pCanvas, data, w, h, maxBarWidth, radius);
  });

  $effect(() => {
    const canvas = moodCanvas;
    const data = moodbar;
    const w = areaWidth;
    const h = areaHeight;
    // Los tokens cambian con el estilo, el tema y el contraste: redibuja al cambiarlos.
    void settingsStore.settings.uiStyle;
    void settingsStore.settings.theme;
    void settingsStore.settings.highContrast;
    void styleRevision;
    if (!canvas || !data || w <= 0 || h <= 0) return;
    drawMoodbar(canvas, data, w, h);
  });

  const progressRatio = $derived(
    durationMs > 0 ? Math.max(0, Math.min(1, positionMs / durationMs)) : 0,
  );

  const loopAProgress = $derived(
    abLoop?.startMs !== null && abLoop?.startMs !== undefined && durationMs > 0
      ? Math.max(0, Math.min(1, abLoop.startMs / durationMs))
      : null,
  );

  const loopBProgress = $derived(
    abLoop?.endMs !== null && abLoop?.endMs !== undefined && durationMs > 0
      ? Math.max(0, Math.min(1, abLoop.endMs / durationMs))
      : null,
  );

  function getTargetMsFromEvent(event: MouseEvent | PointerEvent): number {
    if (!areaEl || durationMs <= 0) return 0;
    const rect = areaEl.getBoundingClientRect();
    if (rect.width <= 0) return 0;
    const clickX = event.clientX - rect.left;
    const ratio = Math.max(0, Math.min(1, clickX / rect.width));
    return ratio * durationMs;
  }

  function handlePointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    isDragging = true;
    trackEl?.setPointerCapture(event.pointerId);
    const targetMs = getTargetMsFromEvent(event);
    onScrub?.(true, targetMs);
  }

  function handlePointerMove(event: PointerEvent) {
    if (!areaEl) return;
    const rect = areaEl.getBoundingClientRect();
    if (rect.width > 0) {
      const ratio = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
      hoverPct = ratio;
    }

    if (isDragging) {
      const targetMs = getTargetMsFromEvent(event);
      onScrub?.(true, targetMs);
    }
  }

  function handlePointerUp(event: PointerEvent) {
    if (!isDragging) return;
    isDragging = false;
    if (trackEl && trackEl.hasPointerCapture(event.pointerId)) {
      trackEl.releasePointerCapture(event.pointerId);
    }
    const targetMs = getTargetMsFromEvent(event);
    onScrub?.(false, targetMs);
    onSeek(targetMs);
  }

  function handlePointerLeave() {
    hoverPct = null;
  }

  function handleKeyDown(event: KeyboardEvent) {
    if (durationMs <= 0) return;
    const step = 5000;
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      const nextPos = Math.max(0, positionMs - step);
      onSeek(nextPos);
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      const nextPos = Math.min(durationMs, positionMs + step);
      onSeek(nextPos);
    } else if (event.key === 'Home') {
      event.preventDefault();
      onSeek(0);
    } else if (event.key === 'End') {
      event.preventDefault();
      onSeek(durationMs);
    }
  }
</script>

<div
  bind:this={trackEl}
  class="waveform-seekbar"
  class:has-moodbar={moodbar !== null}
  role="slider"
  tabindex="0"
  aria-valuemin={0}
  aria-valuemax={durationMs}
  aria-valuenow={Math.round(positionMs)}
  aria-label={ariaLabel}
  onpointerdown={handlePointerDown}
  onpointermove={handlePointerMove}
  onpointerup={handlePointerUp}
  onpointercancel={handlePointerUp}
  onpointerleave={handlePointerLeave}
  onkeydown={handleKeyDown}
>
  <div class="wave-area" bind:this={areaEl}>
    <!-- Zona sombreada del bucle A-B si ambos puntos están definidos -->
    {#if loopAProgress !== null && loopBProgress !== null}
      {@const leftPct = Math.min(loopAProgress, loopBProgress) * 100}
      {@const widthPct = Math.abs(loopBProgress - loopAProgress) * 100}
      <div
        class="ab-loop-range"
        class:is-active={abLoop?.active}
        style="left: {leftPct}%; width: {widthPct}%;"
      ></div>
    {/if}

    <!-- Moodbar (colores de los tokens --mood-*), detrás de las barras -->
    {#if moodbar}
      <canvas bind:this={moodCanvas} class="mood-canvas" aria-hidden="true"></canvas>
      <!-- Atenúa la parte aún no reproducida con scaleX (solo compositor, sin reflow) -->
      <div
        class="mood-unplayed"
        style="transform: scaleX({1 - progressRatio});"
        aria-hidden="true"
      ></div>
    {/if}

    <!-- Barras del waveform en dos capas canvas recortadas, o barra lineal limpia si no hay waveform -->
    {#if hasRealWaveform}
      <div class="bars-container" aria-hidden="true">
        <div class="bars-clip-layer" style="clip-path: inset(0 0 0 {progressRatio * 100}%);">
          <canvas bind:this={unplayedCanvas} class="waveform-canvas waveform-bars-unplayed"
          ></canvas>
        </div>
        <div class="bars-clip-layer" style="clip-path: inset(0 {(1 - progressRatio) * 100}% 0 0);">
          <canvas bind:this={playedCanvas} class="waveform-canvas waveform-bars-played"></canvas>
        </div>
      </div>
    {:else}
      <div class="flat-progress-rail" aria-hidden="true">
        <div class="flat-progress-fill" style="transform: scaleX({progressRatio});"></div>
      </div>
    {/if}

    <!-- Línea de cabeza de reproducción (playhead) movida por transform -->
    <div
      class="playhead-track"
      style="transform: translate3d({progressRatio * 100}%, 0, 0);"
      aria-hidden="true"
    >
      <div class="playhead-line">
        <div class="playhead-handle"></div>
      </div>
    </div>

    <!-- Marcador bucle A -->
    {#if loopAProgress !== null}
      <div class="loop-marker marker-a" style="left: {loopAProgress * 100}%;">
        <span class="marker-tag">A</span>
      </div>
    {/if}

    <!-- Marcador bucle B -->
    {#if loopBProgress !== null}
      <div class="loop-marker marker-b" style="left: {loopBProgress * 100}%;">
        <span class="marker-tag">B</span>
      </div>
    {/if}

    <!-- Línea guía al hacer hover -->
    {#if hoverPct !== null && !isDragging}
      <div
        class="hover-track"
        style="transform: translate3d({hoverPct * 100}%, 0, 0);"
        aria-hidden="true"
      >
        <div class="hover-guide-line"></div>
      </div>
    {/if}
  </div>
</div>

<style>
  .waveform-seekbar {
    position: relative;
    width: 100%;
    height: 48px;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border-radius: var(--radius-control);
    padding: var(--space-2) var(--space-3);
    box-sizing: border-box;
    display: flex;
    align-items: center;
    cursor: pointer;
    touch-action: none;
    user-select: none;
    outline: none;
    contain: layout style;
  }

  .waveform-seekbar:focus-visible {
    box-shadow: var(--glow-active);
  }

  .wave-area {
    position: relative;
    flex: 1;
    min-width: 0;
    height: 100%;
  }

  /* Capas de barras del waveform dibujadas en canvas sin nodos DOM por barra */
  .bars-container {
    position: relative;
    width: 100%;
    height: 100%;
    overflow: hidden;
    z-index: 1;
    pointer-events: none;
  }

  .bars-clip-layer {
    position: absolute;
    inset: 0;
    pointer-events: none;
    contain: layout style paint;
  }

  .waveform-canvas {
    width: 100%;
    height: 100%;
    display: block;
    pointer-events: none;
  }

  .waveform-bars-unplayed {
    color: var(--text-muted);
    opacity: 0.55;
  }

  .waveform-bars-played {
    color: var(--dyn-accent);
    opacity: 1;
  }

  /* Barra lineal limpia cuando una pista aún no tiene waveform precalculada (p. ej. online) */
  .flat-progress-rail {
    position: absolute;
    left: 0;
    right: 0;
    top: 50%;
    height: 6px;
    transform: translateY(-50%);
    border-radius: var(--radius-control);
    background-color: var(--divider);
    overflow: hidden;
    z-index: 1;
    pointer-events: none;
  }

  .flat-progress-fill {
    width: 100%;
    height: 100%;
    background-color: var(--dyn-accent);
    transform-origin: left center;
    will-change: transform;
  }

  /* Moodbar: franja de color de los tokens --mood-* detrás de las barras */
  .mood-canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border-radius: var(--radius-sm);
    opacity: 0.9;
    pointer-events: none;
    z-index: 0;
  }

  .mood-unplayed {
    position: absolute;
    inset: 0;
    background-color: var(--surface);
    opacity: 0.55;
    border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
    transform-origin: right center;
    pointer-events: none;
    z-index: 0;
    will-change: transform;
  }

  /* Con moodbar las barras pasan a siluetas neutras: la parte reproducida destaca más */
  .waveform-seekbar.has-moodbar .waveform-bars-unplayed {
    color: var(--text-primary);
    opacity: 0.28;
  }

  .waveform-seekbar.has-moodbar .waveform-bars-played {
    color: var(--text-primary);
    opacity: 0.8;
  }

  /* Zona sombreada del bucle A-B */
  .ab-loop-range {
    position: absolute;
    top: 4px;
    bottom: 4px;
    background-color: var(--brand-magenta-subtle);
    border-left: 1px dashed var(--brand-magenta-soft);
    border-right: 1px dashed var(--brand-magenta-soft);
    border-radius: var(--radius-sm);
    pointer-events: none;
    z-index: 1;
  }

  .ab-loop-range.is-active {
    background-color: var(--brand-magenta-subtle);
    box-shadow: inset 0 0 8px var(--brand-magenta-glow);
  }

  /* Playhead (pista de ancho completo movida con translate3d) */
  .playhead-track {
    position: absolute;
    inset: 0;
    pointer-events: none;
    z-index: 3;
    will-change: transform;
  }

  .playhead-line {
    position: absolute;
    top: 4px;
    bottom: 4px;
    left: 0;
    width: 2px;
    background-color: var(--dyn-accent);
    transform: translateX(-50%);
    pointer-events: none;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .playhead-handle {
    width: 10px;
    height: 10px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    border: 2px solid var(--dyn-accent);
  }

  /* Marcadores A y B */
  .loop-marker {
    position: absolute;
    top: 2px;
    bottom: 2px;
    width: 2px;
    transform: translateX(-50%);
    pointer-events: none;
    z-index: 4;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-start;
  }

  .marker-a {
    background-color: var(--status-warning);
  }

  .marker-b {
    background-color: var(--brand-magenta-soft);
  }

  .marker-tag {
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: var(--fw-bold);
    padding: 1px 4px;
    border-radius: 4px;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    line-height: 1;
    transform: translateY(-8px);
  }

  .marker-a .marker-tag {
    color: var(--status-warning);
    border: 1px solid var(--status-warning);
  }

  .marker-b .marker-tag {
    color: var(--brand-magenta-soft);
    border: 1px solid var(--brand-magenta-soft);
  }

  /* Hover guide */
  .hover-track {
    position: absolute;
    inset: 0;
    pointer-events: none;
    z-index: 2;
  }

  .hover-guide-line {
    position: absolute;
    top: 6px;
    bottom: 6px;
    left: 0;
    width: 1px;
    background-color: var(--text-secondary);
    opacity: 0.6;
    transform: translateX(-50%);
    pointer-events: none;
  }

  :global([data-contrast='high']) .waveform-seekbar {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: visualizador plano con borde nitido */
  :global([data-style='retro-jp']) .waveform-seekbar {
    box-shadow: none;
    border: 1.5px solid var(--text-secondary);
    background-color: var(--surface-elevated);
    border-radius: var(--radius-panel);
  }
  :global([data-style='retro-jp']) .waveform-seekbar:focus-visible {
    box-shadow: var(--glow-active);
  }
  :global([data-style='retro-jp']) .ab-loop-range.is-active {
    box-shadow: none;
    outline: 1.5px solid var(--retro-amber);
  }
  :global([data-style='retro-jp']) .playhead-handle,
  :global([data-style='retro-jp']) .marker-tag {
    box-shadow: 0 0 0 1.5px var(--brand-magenta);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  /* B&W: ondas monocromas wireframe, playhead de regla editorial */
  :global([data-style='bw']) .waveform-seekbar {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: 0;
  }
  :global([data-style='bw']) .waveform-seekbar:focus-visible {
    box-shadow: var(--glow-active);
  }
  :global([data-style='bw']) .waveform-bars-unplayed {
    color: var(--text-secondary);
    opacity: 1;
  }
  :global([data-style='bw']) .waveform-bars-played {
    color: var(--brand-magenta);
  }
  :global([data-style='bw']) .ab-loop-range {
    border-radius: 0;
    border-left: 1px solid var(--text-primary);
    border-right: 1px solid var(--text-primary);
  }
  :global([data-style='bw']) .ab-loop-range.is-active {
    box-shadow: none;
    outline: 1px solid var(--text-primary);
  }
  :global([data-style='bw']) .playhead-handle {
    border-radius: 0;
    box-shadow: none;
    background-color: var(--surface-contrast);
    border: 1px solid var(--surface);
  }
  :global([data-style='bw']) .marker-a,
  :global([data-style='bw']) .marker-b {
    background-color: var(--text-primary);
  }
  :global([data-style='bw']) .marker-tag {
    border-radius: 0;
    box-shadow: none;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--surface);
  }
</style>
