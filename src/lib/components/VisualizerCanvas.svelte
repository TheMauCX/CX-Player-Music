<script module lang="ts">
  import type { VisualizerMode } from '../ipc';

  export const VIZ_BAND_COUNT = 64;

  export interface VisualizerThemeColors {
    brandMagenta: string;
    brandMagentaGlow: string;
    brandMagentaSubtle: string;
    surface: string;
    surfaceElevated: string;
    textPrimary: string;
    textSecondary: string;
    textMuted: string;
    retroAmber: string;
    retroChampagne: string;
    divider: string;
    isRetroJp: boolean;
    isBw: boolean;
  }

  /**
   * Lee los colores computados desde las variables CSS del documento (`tokens.css`)
   * sin ningún literal hex o rgb en el código del componente.
   */
  export function readVisualizerThemeColors(doc?: Document): VisualizerThemeColors {
    const targetDoc = doc ?? (typeof document !== 'undefined' ? document : undefined);
    if (!targetDoc || typeof getComputedStyle === 'undefined') {
      return {
        brandMagenta: 'currentColor',
        brandMagentaGlow: 'currentColor',
        brandMagentaSubtle: 'transparent',
        surface: 'transparent',
        surfaceElevated: 'transparent',
        textPrimary: 'currentColor',
        textSecondary: 'currentColor',
        textMuted: 'currentColor',
        retroAmber: 'currentColor',
        retroChampagne: 'currentColor',
        divider: 'currentColor',
        isRetroJp: false,
        isBw: false,
      };
    }
    const root = targetDoc.documentElement;
    const styles = getComputedStyle(root);
    const brandMagenta = styles.getPropertyValue('--brand-magenta').trim() || 'currentColor';
    const brandMagentaGlow = styles.getPropertyValue('--brand-magenta-glow').trim() || brandMagenta;
    const brandMagentaSubtle =
      styles.getPropertyValue('--brand-magenta-subtle').trim() || brandMagentaGlow;
    const surface = styles.getPropertyValue('--surface').trim() || 'transparent';
    const surfaceElevated = styles.getPropertyValue('--surface-elevated').trim() || surface;
    const textPrimary = styles.getPropertyValue('--text-primary').trim() || brandMagenta;
    const textSecondary = styles.getPropertyValue('--text-secondary').trim() || textPrimary;
    const textMuted = styles.getPropertyValue('--text-muted').trim() || textSecondary;
    const retroAmber = styles.getPropertyValue('--retro-amber').trim() || brandMagenta;
    const retroChampagne = styles.getPropertyValue('--retro-champagne').trim() || brandMagentaGlow;
    const divider = styles.getPropertyValue('--divider').trim() || 'transparent';
    const activeStyle = root.dataset?.style ?? root.getAttribute?.('data-style') ?? '';
    const isRetroJp = activeStyle === 'retro-jp';
    const isBw = activeStyle === 'bw';
    return {
      brandMagenta,
      brandMagentaGlow,
      brandMagentaSubtle,
      surface,
      surfaceElevated,
      textPrimary,
      textSecondary,
      textMuted,
      retroAmber,
      retroChampagne,
      divider,
      isRetroJp,
      isBw,
    };
  }

  /**
   * Determina si el analizador FFT debe estar habilitado según el modo y la visibilidad de la ventana.
   */
  export function shouldEnableVisualizer(mode: VisualizerMode, visibilityState: string): boolean {
    return mode !== 'off' && visibilityState !== 'hidden';
  }

  /**
   * Normaliza cualquier arreglo entrante de bandas a longitud exacta 64 en el rango `0..1`.
   */
  export function normalizeBands64(incoming: readonly number[]): number[] {
    const out = new Array<number>(VIZ_BAND_COUNT);
    for (let i = 0; i < VIZ_BAND_COUNT; i++) {
      const raw = incoming[i] ?? 0;
      out[i] = Number.isFinite(raw) ? Math.max(0, Math.min(1, raw)) : 0;
    }
    return out;
  }
</script>

<script lang="ts">
  import { listenVizBands, vizAcquire } from '../ipc';

  interface Props {
    mode?: VisualizerMode;
    isPlaying?: boolean;
    width?: number;
    height?: number;
    ontoggle?: () => void;
  }

  let { mode = 'bars', isPlaying = false, width = 280, height = 52, ontoggle }: Props = $props();

  const BW_RIDGE_LAYERS = 4;

  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let bands = $state<number[]>(new Array<number>(VIZ_BAND_COUNT).fill(0));
  let ridgeHistory: number[][] = Array.from({ length: BW_RIDGE_LAYERS }, () =>
    new Array<number>(VIZ_BAND_COUNT).fill(0),
  );
  let styleRevision = $state(0);
  let isDocumentVisible = $state<boolean>(
    typeof document !== 'undefined' ? document.visibilityState !== 'hidden' : true,
  );

  // Caché no reactiva para evitar getComputedStyle(), createLinearGradient() y GC en cada frame (35 Hz)
  let cachedColors: VisualizerThemeColors | null = null;
  let cachedColorsRevision = -1;
  let barsGradCache: { ctx: CanvasRenderingContext2D; key: string; grad: CanvasGradient } | null =
    null;
  let smileGradCache: { ctx: CanvasRenderingContext2D; key: string; grad: CanvasGradient } | null =
    null;
  const ridgePoints: { x: number; y: number }[] = Array.from({ length: VIZ_BAND_COUNT }, () => ({
    x: 0,
    y: 0,
  }));
  const primaryPoints: { x: number; y: number }[] = Array.from({ length: VIZ_BAND_COUNT }, () => ({
    x: 0,
    y: 0,
  }));
  const secondaryPoints: { x: number; y: number }[] = Array.from(
    { length: VIZ_BAND_COUNT },
    () => ({ x: 0, y: 0 }),
  );

  function getCachedThemeColors(): VisualizerThemeColors {
    if (cachedColors !== null && cachedColorsRevision === styleRevision) {
      return cachedColors;
    }
    cachedColors = readVisualizerThemeColors();
    cachedColorsRevision = styleRevision;
    return cachedColors;
  }

  const vizActive = $derived(
    shouldEnableVisualizer(mode, isDocumentVisible ? 'visible' : 'hidden'),
  );

  function traceSmoothCurve(
    ctx: CanvasRenderingContext2D,
    points: readonly { x: number; y: number }[],
  ): void {
    if (points.length === 0) return;
    ctx.moveTo(points[0].x, points[0].y);
    for (let i = 0; i < points.length - 1; i++) {
      const curr = points[i];
      const next = points[i + 1];
      const midX = (curr.x + next.x) * 0.5;
      const midY = (curr.y + next.y) * 0.5;
      ctx.quadraticCurveTo(curr.x, curr.y, midX, midY);
    }
    const last = points[points.length - 1];
    ctx.lineTo(last.x, last.y);
  }

  function renderBwBars(
    ctx: CanvasRenderingContext2D,
    w: number,
    h: number,
    colors: VisualizerThemeColors,
  ): void {
    const baselineY = h - 0.5;
    const slotW = w / VIZ_BAND_COUNT;
    const barW = Math.max(1, Math.min(2.5, slotW * 0.55));
    const xPad = (slotW - barW) * 0.5;
    const minBarHeight = 2;
    const maxBarHeight = Math.max(minBarHeight, h - 4);

    // Línea base 1px de alto contraste
    ctx.save();
    ctx.strokeStyle = colors.textPrimary;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(0, baselineY);
    ctx.lineTo(w, baselineY);
    ctx.stroke();

    // Barras finas afiladas con radio 0px
    ctx.fillStyle = colors.textPrimary;
    for (let i = 0; i < VIZ_BAND_COUNT; i++) {
      const level = isPlaying ? (bands[i] ?? 0) : 0;
      const barH = Math.max(minBarHeight, minBarHeight + level * (maxBarHeight - minBarHeight));
      const x = Math.round(i * slotW + xPad);
      const y = h - 1 - barH;
      ctx.fillRect(x, y, barW, barH);
    }
    ctx.restore();
  }

  function renderBwRidgeline(
    ctx: CanvasRenderingContext2D,
    w: number,
    h: number,
    colors: VisualizerThemeColors,
  ): void {
    const shiftRange = Math.min(22, w * 0.085);
    const haloDepth = Math.max(8, h * 0.22);

    for (let layer = 0; layer < BW_RIDGE_LAYERS; layer++) {
      const depth = layer / (BW_RIDGE_LAYERS - 1);
      const startX = 6 + (1 - depth) * shiftRange;
      const endX = w - 6 - depth * shiftRange;
      const usableW = Math.max(1, endX - startX);

      const baseYLeft = h * (0.35 + depth * 0.43);
      const baseYRight = baseYLeft + h * 0.1;
      const maxAmp = h * (0.32 + depth * 0.16);

      const histSlot = BW_RIDGE_LAYERS - 1 - layer;
      const slotBands = ridgeHistory[histSlot] ?? bands;
      const slotHasEnergy = slotBands.some((v) => v > 0.001);
      const srcBands = slotHasEnergy ? slotBands : bands;
      const ampScale = slotHasEnergy ? 0.72 + depth * 0.28 : 0.52 + depth * 0.48;

      let minY = h;
      let maxY = 0;

      for (let i = 0; i < VIZ_BAND_COUNT; i++) {
        const u = i / (VIZ_BAND_COUNT - 1);
        const x = startX + u * usableW;
        const bPrev = srcBands[Math.max(0, i - 1)] ?? 0;
        const bCurr = srcBands[i] ?? 0;
        const bNext = srcBands[Math.min(VIZ_BAND_COUNT - 1, i + 1)] ?? 0;
        const smoothLevel = isPlaying ? (bPrev * 0.2 + bCurr * 0.6 + bNext * 0.2) * ampScale : 0;
        const taper = Math.pow(Math.sin(Math.PI * u), 0.5);
        const baseY = baseYLeft + (baseYRight - baseYLeft) * u;
        const y = Math.max(2, Math.min(h - 2, baseY - smoothLevel * maxAmp * taper));
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
        const pt = ridgePoints[i];
        pt.x = x;
        pt.y = y;
      }

      const first = ridgePoints[0];
      const last = ridgePoints[VIZ_BAND_COUNT - 1];

      // 1. Oclusión limpia de las crestas traseras usando --surface
      ctx.save();
      ctx.beginPath();
      traceSmoothCurve(ctx, ridgePoints);
      ctx.lineTo(last.x, h);
      ctx.lineTo(first.x, h);
      ctx.closePath();
      ctx.fillStyle = colors.surface;
      ctx.fill();

      // 2. Halo / sombra vertical monocroma bajo cada cresta
      const haloGrad = ctx.createLinearGradient(
        0,
        Math.max(0, minY),
        0,
        Math.min(h, maxY + haloDepth),
      );
      haloGrad.addColorStop(
        0,
        layer === BW_RIDGE_LAYERS - 1 ? colors.brandMagentaGlow : colors.brandMagentaSubtle,
      );
      haloGrad.addColorStop(0.55, colors.brandMagentaSubtle);
      haloGrad.addColorStop(1, colors.surface);

      ctx.beginPath();
      traceSmoothCurve(ctx, ridgePoints);
      for (let i = ridgePoints.length - 1; i >= 0; i--) {
        ctx.lineTo(ridgePoints[i].x, Math.min(h, ridgePoints[i].y + haloDepth));
      }
      ctx.closePath();
      ctx.fillStyle = haloGrad;
      ctx.fill();

      // 3. Polilínea fina nítida en perspectiva
      ctx.beginPath();
      traceSmoothCurve(ctx, ridgePoints);
      ctx.strokeStyle =
        layer === 3
          ? colors.textPrimary
          : layer === 2
            ? colors.textSecondary
            : layer === 1
              ? colors.textSecondary
              : colors.textMuted;
      ctx.lineWidth = layer === 3 ? 1.45 : layer === 2 ? 1.2 : layer === 1 ? 1.0 : 0.85;
      ctx.lineJoin = 'round';
      ctx.lineCap = 'butt';
      if (layer >= 2) {
        ctx.shadowColor = colors.brandMagentaGlow;
        ctx.shadowBlur = layer === 3 ? 4 : 2;
      }
      ctx.stroke();
      ctx.restore();
    }
  }

  function drawRoundedBar(
    ctx: CanvasRenderingContext2D,
    x: number,
    y: number,
    w: number,
    h: number,
    radius: number,
  ): void {
    const r = Math.min(radius, w * 0.5, h * 0.5);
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

  function renderFrame(): void {
    if (!canvasEl || mode === 'off') {
      return;
    }
    const ctx = canvasEl.getContext('2d');
    if (!ctx) {
      return;
    }

    const w = canvasEl.width;
    const h = canvasEl.height;
    ctx.clearRect(0, 0, w, h);

    const colors = getCachedThemeColors();

    if (colors.isBw) {
      if (mode === 'bars') {
        renderBwBars(ctx, w, h, colors);
      } else if (mode === 'smile_curve') {
        renderBwRidgeline(ctx, w, h, colors);
      }
      return;
    }

    if (colors.isRetroJp) {
      ctx.save();
      ctx.strokeStyle = colors.divider;
      ctx.lineWidth = 1;
      for (const ratio of [0.25, 0.5, 0.75]) {
        const gy = Math.round(h * ratio) + 0.5;
        ctx.beginPath();
        ctx.moveTo(0, gy);
        ctx.lineTo(w, gy);
        ctx.stroke();
      }
      ctx.restore();
    }

    if (mode === 'bars') {
      const gap = 1.5;
      const totalGap = gap * (VIZ_BAND_COUNT - 1);
      const barWidth = Math.max(1.5, (w - totalGap) / VIZ_BAND_COUNT);
      const minBarHeight = 3;
      const maxBarHeight = h - 4;

      const barsKey = `${w}:${h}:${styleRevision}:${colors.isRetroJp}`;
      let grad: CanvasGradient;
      if (barsGradCache && barsGradCache.ctx === ctx && barsGradCache.key === barsKey) {
        grad = barsGradCache.grad;
      } else {
        grad = ctx.createLinearGradient(0, 2, 0, h);
        if (colors.isRetroJp) {
          grad.addColorStop(0, colors.brandMagenta);
          grad.addColorStop(0.7, colors.retroChampagne);
          grad.addColorStop(1, colors.brandMagentaGlow);
        } else {
          grad.addColorStop(0, colors.brandMagenta);
          grad.addColorStop(0.65, colors.brandMagentaGlow);
          grad.addColorStop(1, colors.surface);
        }
        barsGradCache = { ctx, key: barsKey, grad };
      }
      ctx.fillStyle = grad;

      for (let i = 0; i < VIZ_BAND_COUNT; i++) {
        const level = isPlaying ? (bands[i] ?? 0) : 0;
        const barH = Math.max(minBarHeight, minBarHeight + level * (maxBarHeight - minBarHeight));
        const x = i * (barWidth + gap);
        const y = h - barH;
        if (colors.isRetroJp) {
          ctx.fillStyle = grad;
          ctx.fillRect(x, y, barWidth, barH);
          if (level > 0.08) {
            ctx.fillStyle = colors.retroAmber;
            ctx.fillRect(x, Math.max(1, y - 2), barWidth, 1.5);
          }
        } else {
          drawRoundedBar(ctx, x, y, barWidth, barH, barWidth * 0.5);
        }
      }
    } else if (mode === 'smile_curve') {
      const padX = 8;
      const usableW = Math.max(1, w - padX * 2);

      for (let i = 0; i < VIZ_BAND_COUNT; i++) {
        const u = i / (VIZ_BAND_COUNT - 1);
        const x = padX + u * usableW;
        // Arco base inspirado en la sonrisa del logo CX (más bajo en el centro, puntas elevadas)
        const smileArc = 4 * (u - 0.5) * (u - 0.5);
        const baseY = h * 0.68 - smileArc * (h * 0.24);
        const level = isPlaying ? (bands[i] ?? 0) : 0;
        // Envolvente: 0 en los extremos y 1 en el centro, para que graves y agudos
        // se cierren en punta (como las comisuras de la sonrisa) en vez de cortarse en vertical.
        const taper = Math.pow(Math.sin(Math.PI * u), 0.75);
        const displacement = level * (h * 0.42) * taper;

        primaryPoints[i].x = x;
        primaryPoints[i].y = Math.max(3, Math.min(h - 3, baseY - displacement));
        secondaryPoints[i].x = x;
        secondaryPoints[i].y = Math.max(
          4,
          Math.min(h - 2, baseY + displacement * 0.38 + 3 * taper),
        );
      }

      // Relleno suave con degradado hacia --surface entre las dos curvas
      const smileKey = `${w}:${h}:${styleRevision}:${colors.isRetroJp}`;
      let fillGrad: CanvasGradient;
      if (smileGradCache && smileGradCache.ctx === ctx && smileGradCache.key === smileKey) {
        fillGrad = smileGradCache.grad;
      } else {
        fillGrad = ctx.createLinearGradient(0, 0, 0, h);
        fillGrad.addColorStop(0, colors.brandMagentaGlow);
        fillGrad.addColorStop(1, colors.isRetroJp ? colors.surfaceElevated : colors.surface);
        smileGradCache = { ctx, key: smileKey, grad: fillGrad };
      }

      ctx.beginPath();
      ctx.moveTo(primaryPoints[0].x, primaryPoints[0].y);
      for (let i = 0; i < primaryPoints.length - 1; i++) {
        const curr = primaryPoints[i];
        const next = primaryPoints[i + 1];
        const midX = (curr.x + next.x) * 0.5;
        const midY = (curr.y + next.y) * 0.5;
        ctx.quadraticCurveTo(curr.x, curr.y, midX, midY);
      }
      const lastPrimary = primaryPoints[primaryPoints.length - 1];
      ctx.lineTo(lastPrimary.x, lastPrimary.y);

      for (let i = secondaryPoints.length - 1; i > 0; i--) {
        const curr = secondaryPoints[i];
        const prev = secondaryPoints[i - 1];
        const midX = (curr.x + prev.x) * 0.5;
        const midY = (curr.y + prev.y) * 0.5;
        ctx.quadraticCurveTo(curr.x, curr.y, midX, midY);
      }
      ctx.lineTo(secondaryPoints[0].x, secondaryPoints[0].y);
      ctx.closePath();
      ctx.fillStyle = fillGrad;
      ctx.fill();

      // Trazo secundario suave (--brand-magenta-glow o --retro-amber en retro-jp)
      ctx.beginPath();
      ctx.moveTo(secondaryPoints[0].x, secondaryPoints[0].y);
      for (let i = 0; i < secondaryPoints.length - 1; i++) {
        const curr = secondaryPoints[i];
        const next = secondaryPoints[i + 1];
        const midX = (curr.x + next.x) * 0.5;
        const midY = (curr.y + next.y) * 0.5;
        ctx.quadraticCurveTo(curr.x, curr.y, midX, midY);
      }
      const lastSecondary = secondaryPoints[secondaryPoints.length - 1];
      ctx.lineTo(lastSecondary.x, lastSecondary.y);
      ctx.strokeStyle = colors.isRetroJp ? colors.retroAmber : colors.brandMagentaGlow;
      ctx.lineWidth = colors.isRetroJp ? 1.5 : 1.75;
      ctx.lineCap = colors.isRetroJp ? 'butt' : 'round';
      ctx.stroke();

      // Trazo principal de la sonrisa (--brand-magenta)
      ctx.beginPath();
      ctx.moveTo(primaryPoints[0].x, primaryPoints[0].y);
      for (let i = 0; i < primaryPoints.length - 1; i++) {
        const curr = primaryPoints[i];
        const next = primaryPoints[i + 1];
        const midX = (curr.x + next.x) * 0.5;
        const midY = (curr.y + next.y) * 0.5;
        ctx.quadraticCurveTo(curr.x, curr.y, midX, midY);
      }
      ctx.lineTo(lastPrimary.x, lastPrimary.y);
      ctx.strokeStyle = colors.brandMagenta;
      ctx.lineWidth = 2.5;
      ctx.lineCap = colors.isRetroJp ? 'butt' : 'round';
      ctx.stroke();
    }
  }

  // Escuchar cambios de visibilidad del documento para pausar el consumo FFT al minimizar/ocultar
  $effect(() => {
    if (typeof document === 'undefined') {
      return;
    }
    const handleVisibilityChange = () => {
      const visible = document.visibilityState !== 'hidden';
      isDocumentVisible = visible;
    };
    document.addEventListener('visibilitychange', handleVisibilityChange);
    return () => {
      document.removeEventListener('visibilitychange', handleVisibilityChange);
    };
  });

  // Sincronizar el analizador FFT con el backend mediante conteo de consumidores
  $effect(() => {
    if (!vizActive) {
      return;
    }
    let release: (() => void) | null = null;
    let cancelled = false;

    void vizAcquire('visualizer-canvas').then((fn) => {
      if (cancelled) {
        fn();
      } else {
        release = fn;
      }
    });

    return () => {
      cancelled = true;
      if (release) {
        release();
      }
    };
  });

  // Suscripción a viz://bands únicamente mientras el visualizador está activo
  $effect(() => {
    if (!vizActive) {
      return;
    }
    let unlisten: (() => void) | null = null;
    let cancelled = false;

    void listenVizBands((incoming) => {
      if (!cancelled) {
        const normalized = normalizeBands64(incoming);
        ridgeHistory.pop();
        ridgeHistory.unshift(normalized);
        bands = normalized;
      }
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      cancelled = true;
      if (unlisten) {
        unlisten();
      }
    };
  });

  // Observar cambios de estilo/tema en <html> para repintar inmediatamente los tokens CSS
  $effect(() => {
    if (typeof document === 'undefined' || typeof MutationObserver === 'undefined') {
      return;
    }
    const observer = new MutationObserver(() => {
      styleRevision += 1;
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-style', 'data-theme', 'data-contrast', 'style'],
    });
    return () => {
      observer.disconnect();
    };
  });

  // Redibujar en Canvas 2D cuando cambian las bandas, el modo, el tema/estilo o el estado de reproducción
  $effect(() => {
    void bands;
    void mode;
    void isPlaying;
    void styleRevision;
    renderFrame();
  });
</script>

{#if mode !== 'off'}
  {#if ontoggle}
    <button
      type="button"
      class="visualizer-canvas-wrap is-interactive"
      onclick={ontoggle}
      aria-label="Alternar tipo de visualizador espectral"
      title="Clic para cambiar tipo de visualizador"
    >
      <canvas bind:this={canvasEl} {width} {height} class="visualizer-canvas" data-mode={mode}
      ></canvas>
    </button>
  {:else}
    <div class="visualizer-canvas-wrap" aria-hidden="true">
      <canvas bind:this={canvasEl} {width} {height} class="visualizer-canvas" data-mode={mode}
      ></canvas>
    </div>
  {/if}
{/if}

<style>
  .visualizer-canvas-wrap {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 280px;
    height: 52px;
    padding: 0 var(--space-2);
    box-sizing: border-box;
    border: none;
    background: transparent;
    outline: none;
  }

  .visualizer-canvas-wrap.is-interactive {
    cursor: pointer;
    border-radius: var(--radius-sm);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  .visualizer-canvas-wrap.is-interactive:hover {
    background-color: var(--surface-row-hover);
  }

  .visualizer-canvas-wrap.is-interactive:focus-visible {
    box-shadow: var(--glow-active);
  }

  .visualizer-canvas {
    width: 100%;
    height: 100%;
    display: block;
    pointer-events: none;
  }

  :global([data-contrast='high']) .visualizer-canvas-wrap.is-interactive {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: visor técnico de espectro con marco nítido */
  :global([data-style='retro-jp']) .visualizer-canvas-wrap {
    background-color: var(--surface-elevated);
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 4px var(--space-2);
  }

  :global([data-style='retro-jp']) .visualizer-canvas-wrap.is-interactive:hover {
    background-color: var(--surface-row-hover);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .visualizer-canvas-wrap {
    border: 2px solid var(--border-contrast);
  }

  /* B&W: visor espectral monocromo wireframe sin esquinas redondeadas */
  :global([data-style='bw']) .visualizer-canvas-wrap {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 4px var(--space-2);
  }

  :global([data-style='bw']) .visualizer-canvas-wrap.is-interactive:hover {
    background-color: var(--surface-row-hover);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw'][data-contrast='high']) .visualizer-canvas-wrap {
    border: 2px solid var(--border-contrast);
  }
</style>
