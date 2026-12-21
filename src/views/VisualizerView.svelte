<script lang="ts">
  import type { TrackDetail, TrackRow } from '../lib/ipc/types';
  import { coverSrc, listenVizBands, vizAcquire } from '../lib/ipc';
  import {
    readVisualizerThemeColors,
    VIZ_BAND_COUNT,
    type VisualizerThemeColors,
  } from '../lib/components/VisualizerCanvas.svelte';
  import {
    createStageVizState,
    readStagePalette,
    renderStageMode,
    STAGE_MODES,
    updateKickPhysics,
    type StagePalette,
    type StageVizMode,
  } from '../lib/visualizer/stage-renderers';
  import { visualizerPrefs } from '../lib/visualizer/prefs.svelte';
  import Icon from '../lib/components/Icon.svelte';

  const MODE_STORAGE_KEY = 'cx-visualizer-stage-mode';

  function loadSavedMode(): StageVizMode {
    try {
      const raw = localStorage.getItem(MODE_STORAGE_KEY);
      if (STAGE_MODES.some((m) => m.id === raw)) return raw as StageVizMode;
    } catch {
      // Sin localStorage
    }
    return 'wired';
  }

  interface Props {
    track?: TrackDetail | TrackRow | null;
    isPlaying?: boolean;
    onTogglePlay?: () => void;
    onOpenNowPlaying?: () => void;
  }

  let { track = null, isPlaying = false, onTogglePlay, onOpenNowPlaying }: Props = $props();

  let mode = $state<StageVizMode>(loadSavedMode());
  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let hidden = $state(typeof document !== 'undefined' ? document.hidden : false);
  let reducedMotion = $state(
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia('(prefers-reduced-motion: reduce)').matches
      : false,
  );

  // Estado persistente fuera del $effect para que pausar/reanudar jamás reinicie ni dé saltos.
  const targetBands = new Float32Array(VIZ_BAND_COUNT);
  const smoothBands = new Float32Array(VIZ_BAND_COUNT);
  const vizState = createStageVizState();

  function selectMode(next: StageVizMode) {
    mode = next;
    try {
      localStorage.setItem(MODE_STORAGE_KEY, next);
    } catch {
      // Ignora si localStorage no está disponible
    }
  }

  // Escucha visibilidad y prefers-reduced-motion
  $effect(() => {
    if (typeof document === 'undefined') return;
    const onVisibility = () => {
      hidden = document.hidden;
    };
    document.addEventListener('visibilitychange', onVisibility);

    let mq: MediaQueryList | null = null;
    const onMotion = () => {
      reducedMotion = Boolean(mq?.matches);
    };
    if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
      mq = window.matchMedia('(prefers-reduced-motion: reduce)');
      mq.addEventListener('change', onMotion);
    }
    return () => {
      document.removeEventListener('visibilitychange', onVisibility);
      mq?.removeEventListener('change', onMotion);
    };
  });

  // Suscripción FFT separada del bucle de dibujo: al pausar solo suelta el FFT y deja desacelerar.
  $effect(() => {
    const shouldListen = visualizerPrefs.reactToMusic && isPlaying && !hidden && !reducedMotion;
    if (!shouldListen) {
      targetBands.fill(0);
      return;
    }

    let cancelled = false;
    let releaseViz: (() => void) | null = null;
    let unlisten: (() => void) | null = null;

    void vizAcquire('visualizer-stage').then((fn) => {
      if (cancelled) fn();
      else releaseViz = fn;
    });

    void listenVizBands((bands) => {
      if (cancelled) return;
      const len = Math.min(VIZ_BAND_COUNT, bands.length);
      for (let i = 0; i < len; i += 1) {
        targetBands[i] = Math.max(0, Math.min(1, bands[i]));
      }
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });

    return () => {
      cancelled = true;
      unlisten?.();
      releaseViz?.();
      targetBands.fill(0);
    };
  });

  // Bucle RAF persistente: nunca se destruye al pausar ni al cambiar de modo, permitiendo frenado suave.
  $effect(() => {
    const canvas = canvasEl;
    if (!canvas || typeof window === 'undefined') return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let colors: VisualizerThemeColors = readVisualizerThemeColors();
    let palette: StagePalette = readStagePalette();
    const observer =
      typeof MutationObserver !== 'undefined'
        ? new MutationObserver(() => {
            colors = readVisualizerThemeColors();
            palette = readStagePalette();
          })
        : null;
    observer?.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-style', 'data-theme', 'data-contrast', 'style'],
    });

    let rafId: number | null = null;
    let stopped = false;

    function drawFrame() {
      if (stopped || !canvas || !ctx) return;
      if (hidden) {
        rafId = requestAnimationFrame(drawFrame);
        return;
      }

      const rect = canvas.getBoundingClientRect();
      const dpr = Math.min(1.5, window.devicePixelRatio || 1);
      const w = Math.max(1, Math.floor(rect.width * dpr));
      const h = Math.max(1, Math.floor(rect.height * dpr));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }

      const active = visualizerPrefs.reactToMusic && isPlaying;
      let bassSum = 0;
      let midSum = 0;
      let highSum = 0;
      for (let i = 0; i < VIZ_BAND_COUNT; i += 1) {
        const target = active ? targetBands[i] : 0;
        // Ataque rápido para rebote vivo, caída suave al pausar para frenado fluido
        const rate = target > smoothBands[i] ? 0.36 : active ? 0.16 : 0.09;
        smoothBands[i] += (target - smoothBands[i]) * rate;
        if (i < 10) bassSum += smoothBands[i];
        else if (i < 32) midSum += smoothBands[i];
        else highSum += smoothBands[i];
      }
      const bass = bassSum / 10;
      const mid = midSum / 22;
      const high = highSum / (VIZ_BAND_COUNT - 32);

      updateKickPhysics(vizState, smoothBands, active && !reducedMotion);

      const energy =
        Math.min(1.65, vizState.rmsEnergy * 1.45 + vizState.tempoActivity * 1.05) *
        vizState.activityFade;

      if (!reducedMotion) {
        vizState.idlePhase += 0.002 * vizState.activityFade;
        const dt =
          (0.0018 + vizState.rmsEnergy * 0.015 + vizState.tempoActivity * 0.02) *
          vizState.activityFade;
        vizState.phase += dt;
      }

      ctx.clearRect(0, 0, w, h);

      renderStageMode(mode, {
        ctx,
        w,
        h,
        dpr,
        bands: smoothBands,
        bass,
        mid,
        high,
        energy,
        active,
        reducedMotion,
        colors,
        palette,
        state: vizState,
      });

      if (!reducedMotion) {
        rafId = requestAnimationFrame(drawFrame);
      }
    }

    drawFrame();

    return () => {
      stopped = true;
      observer?.disconnect();
      if (rafId !== null) cancelAnimationFrame(rafId);
    };
  });
</script>

<div class="visualizer-view">
  <div class="viz-stage">
    <canvas class="viz-canvas" bind:this={canvasEl}></canvas>

    <div class="viz-toolbar" role="group" aria-label="Modos del visualizador">
      {#each STAGE_MODES as m (m.id)}
        <button
          type="button"
          class="mode-pill"
          class:is-active={mode === m.id}
          onclick={() => selectMode(m.id)}
        >
          {m.label}
        </button>
      {/each}
    </div>

    <div class="viz-track-card">
      <div class="track-cover-wrap">
        {#if track?.artworkPath}
          <img src={coverSrc(track.artworkPath)} alt="" class="track-cover" decoding="async" />
        {:else}
          <div class="track-cover cover-fallback">
            <Icon name="music" size={18} />
          </div>
        {/if}
      </div>
      <div class="track-meta">
        <span class="track-title">{track?.title || 'Sin pista activa'}</span>
        <span class="track-artist"
          >{track?.artist || 'Reproduce música para animar el espectro'}</span
        >
      </div>
      {#if onTogglePlay}
        <button
          type="button"
          class="viz-action-btn"
          onclick={onTogglePlay}
          aria-label={isPlaying ? 'Pausar' : 'Reproducir'}
        >
          <Icon name={isPlaying ? 'pause' : 'play'} size={15} />
        </button>
      {/if}
      {#if onOpenNowPlaying}
        <button
          type="button"
          class="viz-action-btn"
          onclick={onOpenNowPlaying}
          aria-label="Abrir Ahora suena"
          title="Abrir Ahora suena"
        >
          <Icon name="expand" size={14} />
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .visualizer-view {
    height: 100%;
    width: 100%;
    padding: var(--space-4);
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
  }

  .viz-stage {
    position: relative;
    flex: 1;
    min-height: 0;
    border-radius: var(--radius-panel);
    background-color: var(--surface-elevated);
    box-shadow: var(--neu-raised);
    border: 1px solid var(--divider);
    overflow: hidden;
  }

  .viz-canvas {
    width: 100%;
    height: 100%;
    display: block;
  }

  .viz-toolbar {
    position: absolute;
    top: var(--space-4);
    left: var(--space-4);
    right: var(--space-4);
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    z-index: 2;
  }

  .mode-pill {
    border: var(--control-border);
    background-color: var(--surface-overlay);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-control);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .mode-pill:hover {
    color: var(--text-primary);
  }

  .mode-pill.is-active {
    background-color: var(--brand-magenta);
    color: var(--text-primary);
    border-color: var(--brand-magenta);
  }

  :global([data-style='bw']) .mode-pill.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  .viz-track-card {
    position: absolute;
    left: var(--space-4);
    bottom: var(--space-4);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface-overlay);
    border: 1px solid var(--divider);
    max-width: calc(100% - var(--space-6));
    z-index: 2;
  }

  .track-cover-wrap {
    width: 42px;
    height: 42px;
    flex-shrink: 0;
  }

  .track-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: var(--radius-sm);
    display: block;
  }

  .cover-fallback {
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: var(--surface);
    color: var(--text-muted);
  }

  .track-meta {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .track-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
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

  .viz-action-btn {
    width: 30px;
    height: 30px;
    border-radius: var(--radius-round);
    border: 1px solid var(--divider);
    background-color: var(--surface);
    color: var(--text-primary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .viz-action-btn:hover {
    color: var(--text-accent);
  }
</style>
