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

  // Fallback a 64 barras sintéticas uniformes si waveform no está disponible o está vacío
  const bars = $derived.by(() => {
    if (waveform && waveform.length > 0) {
      return waveform;
    }
    return Array.from({ length: 64 }, (_, i) => {
      const angle = (i / 64) * Math.PI * 4;
      return 0.25 + 0.5 * Math.abs(Math.sin(angle));
    });
  });

  // --- Moodbar (design-tokens §6.2): solo con `showMoodbar` y datos válidos ---
  let moodCanvas = $state<HTMLCanvasElement | null>(null);
  let areaWidth = $state(0);
  let areaHeight = $state(0);
  const moodbar = $derived(
    settingsStore.settings.showMoodbar === true ? visualStore.moodbar : null,
  );

  // Mide el área útil para dimensionar el canvas con la densidad de píxeles del dispositivo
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

  /** Dibuja la moodbar: cada segmento mezcla los tres tokens según su energía [graves, medios, agudos]. */
  function drawMoodbar(canvas: HTMLCanvasElement, data: readonly number[], w: number, h: number) {
    const dpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;
    canvas.width = Math.max(1, Math.round(w * dpr));
    canvas.height = Math.max(1, Math.round(h * dpr));
    const ctx = canvas.getContext('2d');
    const scratchCanvas = document.createElement('canvas');
    scratchCanvas.width = 1;
    scratchCanvas.height = 1;
    const scratch = scratchCanvas.getContext('2d', { willReadFrequently: true });
    const strip = document.createElement('canvas');
    strip.width = MOODBAR_SEGMENTS;
    strip.height = 1;
    const stripCtx = strip.getContext('2d');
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
    ctx.drawImage(strip, 0, 0, MOODBAR_SEGMENTS, 1, 0, 0, canvas.width, canvas.height);
  }

  $effect(() => {
    const canvas = moodCanvas;
    const data = moodbar;
    const w = areaWidth;
    const h = areaHeight;
    // Los tokens cambian con el estilo, el tema y el contraste: redibuja al cambiarlos.
    void settingsStore.settings.uiStyle;
    void settingsStore.settings.theme;
    void settingsStore.settings.highContrast;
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
      <!-- Atenúa la parte aún no reproducida para que el progreso se lea sobre la moodbar -->
      <div class="mood-unplayed" style="left: {progressRatio * 100}%;" aria-hidden="true"></div>
    {/if}

    <!-- Barras del waveform -->
    <div class="bars-container" style="--bar-count: {bars.length};">
      {#each bars as peak, idx (idx)}
        {@const barRatio = (idx + 0.5) / bars.length}
        {@const isPlayed = barRatio <= progressRatio}
        {@const heightPct = Math.max(12, Math.min(100, Math.round(peak * 100)))}
        <div
          class="waveform-bar"
          class:is-played={isPlayed}
          style="height: {heightPct}%;"
          data-index={idx}
        ></div>
      {/each}
    </div>

    <!-- Línea de cabeza de reproducción (playhead) -->
    <div class="playhead-line" style="left: {progressRatio * 100}%;">
      <div class="playhead-handle"></div>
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
      <div class="hover-guide-line" style="left: {hoverPct * 100}%;"></div>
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

  /* Cada barra ocupa exactamente 1/N del ancho: así coincide con el playhead y los clics */
  .bars-container {
    width: 100%;
    height: 100%;
    display: grid;
    grid-template-columns: repeat(var(--bar-count), minmax(0, 1fr));
    align-items: center;
    overflow: hidden;
  }

  .waveform-bar {
    justify-self: center;
    width: calc(100% - 2px);
    max-width: 6px;
    min-width: 1px;
    border-radius: 2px;
    background-color: var(--text-muted);
    opacity: 0.55;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      opacity var(--dur-fast) var(--ease-out);
  }

  .waveform-bar.is-played {
    background-color: var(--dyn-accent);
    opacity: 1;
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
    top: 0;
    bottom: 0;
    right: 0;
    background-color: var(--surface);
    opacity: 0.55;
    border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
    pointer-events: none;
    z-index: 0;
  }

  .bars-container {
    position: relative;
    z-index: 1;
  }

  /* Con moodbar las barras pasan a siluetas neutras: la parte reproducida destaca más */
  .waveform-seekbar.has-moodbar .waveform-bar {
    background-color: var(--text-primary);
    opacity: 0.28;
  }

  .waveform-seekbar.has-moodbar .waveform-bar.is-played {
    background-color: var(--text-primary);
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

  /* Playhead */
  .playhead-line {
    position: absolute;
    top: 4px;
    bottom: 4px;
    width: 2px;
    background-color: var(--dyn-accent);
    transform: translateX(-50%);
    pointer-events: none;
    z-index: 3;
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
  .hover-guide-line {
    position: absolute;
    top: 6px;
    bottom: 6px;
    width: 1px;
    background-color: var(--text-secondary);
    opacity: 0.6;
    transform: translateX(-50%);
    pointer-events: none;
    z-index: 2;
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
  :global([data-style='retro-jp']) .waveform-bar {
    border-radius: 0;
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
  :global([data-style='bw']) .waveform-bar {
    border-radius: 0;
    max-width: 2px;
    background-color: var(--text-secondary);
    opacity: 1;
    transition: none;
  }
  :global([data-style='bw']) .waveform-bar.is-played {
    background-color: var(--brand-magenta);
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
