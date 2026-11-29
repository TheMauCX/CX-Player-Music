<script module lang="ts">
  import type { VisualizerMode } from '../ipc';

  export const VIZ_BAND_COUNT = 64;

  export interface VisualizerThemeColors {
    brandMagenta: string;
    brandMagentaGlow: string;
    surface: string;
    surfaceElevated: string;
    retroAmber: string;
    retroChampagne: string;
    divider: string;
    isRetroJp: boolean;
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
        surface: 'transparent',
        surfaceElevated: 'transparent',
        retroAmber: 'currentColor',
        retroChampagne: 'currentColor',
        divider: 'currentColor',
        isRetroJp: false,
      };
    }
    const root = targetDoc.documentElement;
    const styles = getComputedStyle(root);
    const brandMagenta = styles.getPropertyValue('--brand-magenta').trim() || 'currentColor';
    const brandMagentaGlow = styles.getPropertyValue('--brand-magenta-glow').trim() || brandMagenta;
    const surface = styles.getPropertyValue('--surface').trim() || 'transparent';
    const surfaceElevated = styles.getPropertyValue('--surface-elevated').trim() || surface;
    const retroAmber = styles.getPropertyValue('--retro-amber').trim() || brandMagenta;
    const retroChampagne = styles.getPropertyValue('--retro-champagne').trim() || brandMagentaGlow;
    const divider = styles.getPropertyValue('--divider').trim() || 'transparent';
    const isRetroJp = root.getAttribute('data-style') === 'retro-jp';
    return {
      brandMagenta,
      brandMagentaGlow,
      surface,
      surfaceElevated,
      retroAmber,
      retroChampagne,
      divider,
      isRetroJp,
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
  }

  let { mode = 'bars', isPlaying = false, width = 280, height = 52 }: Props = $props();

  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let bands = $state<number[]>(new Array<number>(VIZ_BAND_COUNT).fill(0));
  let styleRevision = $state(0);
  let isDocumentVisible = $state<boolean>(
    typeof document !== 'undefined' ? document.visibilityState !== 'hidden' : true,
  );

  const vizActive = $derived(
    shouldEnableVisualizer(mode, isDocumentVisible ? 'visible' : 'hidden'),
  );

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

    const colors = readVisualizerThemeColors();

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

      const grad = ctx.createLinearGradient(0, 2, 0, h);
      if (colors.isRetroJp) {
        grad.addColorStop(0, colors.brandMagenta);
        grad.addColorStop(0.7, colors.retroChampagne);
        grad.addColorStop(1, colors.brandMagentaGlow);
      } else {
        grad.addColorStop(0, colors.brandMagenta);
        grad.addColorStop(0.65, colors.brandMagentaGlow);
        grad.addColorStop(1, colors.surface);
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
      const primaryPoints: { x: number; y: number }[] = [];
      const secondaryPoints: { x: number; y: number }[] = [];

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

        primaryPoints.push({
          x,
          y: Math.max(3, Math.min(h - 3, baseY - displacement)),
        });
        secondaryPoints.push({
          x,
          y: Math.max(4, Math.min(h - 2, baseY + displacement * 0.38 + 3 * taper)),
        });
      }

      // Relleno suave con degradado hacia --surface entre las dos curvas
      const fillGrad = ctx.createLinearGradient(0, 0, 0, h);
      fillGrad.addColorStop(0, colors.brandMagentaGlow);
      fillGrad.addColorStop(1, colors.isRetroJp ? colors.surfaceElevated : colors.surface);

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
        bands = normalizeBands64(incoming);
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
      attributeFilter: ['data-style', 'data-theme', 'data-contrast'],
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
  <div class="visualizer-canvas-wrap" aria-hidden="true">
    <canvas bind:this={canvasEl} {width} {height} class="visualizer-canvas" data-mode={mode}
    ></canvas>
  </div>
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
  }

  .visualizer-canvas {
    width: 100%;
    height: 100%;
    display: block;
  }

  /* Retro JP: visor técnico de espectro con marco nítido */
  :global([data-style='retro-jp']) .visualizer-canvas-wrap {
    background-color: var(--surface-elevated);
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 4px var(--space-2);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .visualizer-canvas-wrap {
    border: 2px solid var(--border-contrast);
  }
</style>
