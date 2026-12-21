<script lang="ts">
  import { untrack } from 'svelte';
  import type {
    AnimatedCoverResult,
    RepeatMode,
    RichLyricLine,
    RichLyricsData,
    TrackDetail,
    TrackRow,
  } from '../ipc/types';
  import {
    artworkGetAnimated,
    coverSrc,
    listenVizBands,
    lyricsFetchRich,
    videoSrc,
    vizAcquire,
  } from '../ipc';
  import {
    getPreferredLyricsProvider,
    LYRICS_PROVIDERS,
    type LyricsProviderId,
  } from '../lyrics-provider';
  import { playerStore, settingsStore } from '../stores';
  import { formatDuration } from '../mock/data';
  import { wheelVolume } from '../actions/wheel-volume';
  import Icon from './Icon.svelte';
  import WindowControls from './WindowControls.svelte';

  interface Props {
    track: TrackRow | TrackDetail | null;
    isPlaying?: boolean;
    positionMs?: number;
    volume?: number;
    repeat?: RepeatMode;
    shuffle?: boolean;
    isQueueOpen?: boolean;
    onTogglePlay?: () => void;
    onPrev?: () => void;
    onNext?: () => void;
    onSeek?: (positionMs: number) => void;
    onVolumeChange?: (volume: number) => void;
    onToggleRepeat?: () => void;
    onToggleShuffle?: () => void;
    onToggleFavorite?: (trackId: number) => void;
    onToggleQueue?: () => void;
    onSelectTab?: (tab: 'disc' | 'lyrics' | 'immersive') => void;
    onOpenMiniPlayer?: () => void;
    onExitImmersive?: () => void;
    onClose?: () => void;
  }

  let {
    track,
    isPlaying = false,
    positionMs = 0,
    volume = 80,
    repeat = 'off',
    shuffle = false,
    isQueueOpen = false,
    onTogglePlay,
    onPrev,
    onNext,
    onSeek,
    onVolumeChange,
    onToggleRepeat,
    onToggleShuffle,
    onToggleFavorite,
    onToggleQueue,
    onSelectTab,
    onOpenMiniPlayer,
    onExitImmersive,
    onClose,
  }: Props = $props();

  let richLyrics = $state<RichLyricsData | null>(null);
  let loadingLyrics = $state(false);
  let animatedCover = $state<AnimatedCoverResult | null>(null);
  let loadingVideo = $state(false);
  let videoLoadError = $state(false);
  let videoRetryNonce = $state(0);
  let visualMode = $state<'cover' | 'video'>('cover');
  let coverFallbackUrl = $state<string | null>(null);
  let videoEl = $state<HTMLVideoElement | null>(null);
  let progressBarEl = $state<HTMLDivElement | null>(null);
  let isDraggingProgress = $state(false);
  let dragPositionMs = $state<number | null>(null);
  let lyricsViewport = $state<HTMLDivElement | null>(null);
  let dynamicBgStageEl = $state<HTMLDivElement | null>(null);
  let showVolumePopover = $state(false);
  let showLyricsMenu = $state(false);
  let lyricsVisible = $state(true);
  let topbarHover = $state(false);
  let topbarFocus = $state(false);
  let selectedProvider = $state<LyricsProviderId>(getPreferredLyricsProvider());
  let lastAutoScrolledLine = -1;
  let lyricsReqSeq = 0;
  let videoReqSeq = 0;
  let didInitialVideoSync = false;
  let lastVideoSyncUrl = '';
  let lastAutoVideoSeekAt = 0;
  let prevAudioPosMs = 0;

  const isTopbarVisible = $derived(topbarHover || topbarFocus);

  const lyricsTrackKey = $derived(
    track && track.id !== 0 ? `${track.id}:${track.title ?? ''}:${track.artist ?? ''}` : '',
  );
  const videoTrackKey = $derived(
    track && track.id !== 0
      ? `${visualMode}:${videoRetryNonce}:${track.id}:${track.title ?? ''}:${track.artist ?? ''}`
      : '',
  );

  const hasLyrics = $derived(
    Boolean((richLyrics && richLyrics.lines.length > 0) || richLyrics?.plainText),
  );
  const showLyricsColumn = $derived(lyricsVisible && (hasLyrics || loadingLyrics));

  const rawArtworkSrc = $derived(coverSrc(track?.artworkPath));
  const artworkSrc = $derived(coverFallbackUrl ?? rawArtworkSrc);
  const animatedVideoUrl = $derived(
    visualMode === 'video' || settingsStore.animatedCovers
      ? videoSrc(animatedCover?.videoPath)
      : null,
  );
  const isSyncedMusicVideo = $derived(visualMode === 'video');
  const durationMs = $derived(
    (track && track.id === playerStore.currentTrack?.id ? playerStore.durationMs : null) ??
      track?.durationMs ??
      0,
  );
  const effectivePositionMs = $derived(
    isDraggingProgress && dragPositionMs !== null ? dragPositionMs : positionMs,
  );
  const progressPct = $derived(
    durationMs > 0 ? Math.max(0, Math.min(100, (effectivePositionMs / durationMs) * 100)) : 0,
  );

  // Carga letras guardadas al cambiar de pista; limpia inmediatamente las letras anteriores
  // para que nunca se queden pegadas al cambiar de canción (ni en local ni en online).
  $effect(() => {
    const key = lyricsTrackKey;
    const seq = ++lyricsReqSeq;
    lastAutoScrolledLine = -1;
    coverFallbackUrl = null;
    richLyrics = null;
    loadingLyrics = false;

    if (!key) return;

    const { id, shouldFetchOnline, providerArg, preferred } = untrack(() => {
      const tid = track?.id ?? 0;
      const autoFetchLyrics = settingsStore.current.lyricsAutoFetch ?? false;
      const allowOnline = settingsStore.onlineEnabled;
      const fetchOnline = autoFetchLyrics && allowOnline;
      const pref = getPreferredLyricsProvider();
      return {
        id: tid,
        shouldFetchOnline: fetchOnline,
        providerArg: fetchOnline && pref !== 'auto' ? pref : null,
        preferred: pref,
      };
    });
    if (id === 0) return;

    selectedProvider = preferred;
    if (shouldFetchOnline) {
      loadingLyrics = true;
    }

    void lyricsFetchRich(id, shouldFetchOnline, providerArg)
      .then((res) => {
        if (seq !== lyricsReqSeq) return;
        richLyrics = res;
        if (res.lines.length > 0 || res.plainText) {
          void playerStore.loadLyrics(id, false);
        }
      })
      .catch(() => {
        if (seq === lyricsReqSeq) richLyrics = null;
      })
      .finally(() => {
        if (seq === lyricsReqSeq) loadingLyrics = false;
      });
  });

  // Carga portada animada o videoclip 720p al cambiar de pista o modo (sin recargar en pausa/play)
  $effect(() => {
    const key = videoTrackKey;
    const seq = ++videoReqSeq;
    animatedCover = null;
    loadingVideo = false;
    videoLoadError = false;
    didInitialVideoSync = false;
    lastVideoSyncUrl = '';
    lastAutoVideoSeekAt = 0;

    if (!key) return;

    const { id, wantsVideo, wantsLocalAnimated, allowOnline } = untrack(() => {
      const tid = track?.id ?? 0;
      const isOnlineTrack = tid === -1;
      return {
        id: tid,
        wantsVideo: visualMode === 'video',
        wantsLocalAnimated: !isOnlineTrack && settingsStore.animatedCovers,
        allowOnline: settingsStore.onlineEnabled,
      };
    });

    if (id === 0 || (!wantsVideo && !wantsLocalAnimated)) return;

    if (wantsVideo) loadingVideo = true;
    const fetchOnline = wantsVideo ? allowOnline : false;

    void artworkGetAnimated(id, fetchOnline)
      .then((res) => {
        if (seq !== videoReqSeq) return;
        animatedCover = res;
        if (wantsVideo && !res.videoPath) {
          videoLoadError = true;
        }
      })
      .catch(() => {
        if (seq === videoReqSeq) {
          animatedCover = null;
          if (wantsVideo) videoLoadError = true;
        }
      })
      .finally(() => {
        if (seq === videoReqSeq) loadingVideo = false;
      });
  });

  function tryResumeVideo(el: HTMLVideoElement) {
    const hidden = typeof document !== 'undefined' && document.visibilityState === 'hidden';
    if (isPlaying && !hidden) {
      if (el.paused) {
        void el.play().catch(() => {
          // Ignorar si autoplay/buffering aborta temporalmente; oncanplay/onseeked reintentará
        });
      }
    } else if (!el.paused) {
      el.pause();
    }
  }

  // Sincroniza el videoclip con la posición del motor de audio Rust sin entrar en bucles de seek.
  function syncVideoToPlayback(el: HTMLVideoElement, force = false, explicitMs?: number) {
    if (!isSyncedMusicVideo) return;
    if (el.readyState < 1 || !Number.isFinite(el.duration) || el.duration <= 0) return;
    if (!force && el.seeking) return;

    const now = Date.now();
    if (!force && now - lastAutoVideoSeekAt < 1800) return;

    const currentAudioMs =
      explicitMs ?? (isDraggingProgress && dragPositionMs !== null ? dragPositionMs : positionMs);
    const targetSec = Math.min(Math.max(0, el.duration - 0.15), Math.max(0, currentAudioMs / 1000));
    const threshold = force ? 0.35 : 1.15;
    if (Math.abs(el.currentTime - targetSec) > threshold) {
      lastAutoVideoSeekAt = now;
      try {
        el.currentTime = targetSec;
      } catch {
        // Algunos streams aún no tienen rango buscable hasta loadeddata
      }
    }
  }

  function handleVideoLoadedMetadata(e: Event) {
    const el = e.currentTarget as HTMLVideoElement;
    videoLoadError = false;
    if (isSyncedMusicVideo && !didInitialVideoSync) {
      didInitialVideoSync = true;
      syncVideoToPlayback(el, true);
    }
    tryResumeVideo(el);
  }

  function handleVideoCanPlayOrSeeked(e: Event) {
    const el = e.currentTarget as HTMLVideoElement;
    videoLoadError = false;
    // Jamás re-invocar seek aquí: evita el bucle infinito seek → canplay → seek que pausaba el clip.
    tryResumeVideo(el);
  }

  function handleVideoError() {
    if (visualMode === 'video') {
      videoLoadError = true;
    }
  }

  // Mantiene play/pause y corrige saltos explícitos o deriva prolongada sin re-buscar en cada tick.
  $effect(() => {
    const el = videoEl;
    const url = animatedVideoUrl ?? '';
    const playing = isPlaying;
    const pos = positionMs;
    const synced = isSyncedMusicVideo;

    if (!el) return;
    if (url !== lastVideoSyncUrl) {
      lastVideoSyncUrl = url;
      didInitialVideoSync = false;
      lastAutoVideoSeekAt = 0;
    }

    if (synced) {
      const jumped = Math.abs(pos - prevAudioPosMs) > 1600;
      prevAudioPosMs = pos;
      if (el.readyState >= 1) {
        if (!didInitialVideoSync) {
          didInitialVideoSync = true;
          syncVideoToPlayback(el, true, pos);
        } else if (jumped) {
          syncVideoToPlayback(el, true, pos);
        } else if (playing) {
          syncVideoToPlayback(el, false, pos);
        }
      }
    }

    if (el.readyState >= 1 || !synced) {
      tryResumeVideo(el);
    }
  });

  // Pide interpolación suave a 60 fps mientras suena para el barrido letra por letra estilo ytm-rs.
  $effect(() => {
    if (!isPlaying || !richLyrics?.wordSynced) return;
    return playerStore.requestSmoothPosition();
  });

  // Reactividad musical del Dynamic Background (modula escala, brillo y ritmo sin re-renders Svelte)
  $effect(() => {
    const stage = dynamicBgStageEl;
    if (!stage || typeof window === 'undefined') return;
    const reducedMotion =
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (!isPlaying || reducedMotion) {
      stage.style.setProperty('--bg-energy', '0');
      return;
    }

    let cancelled = false;
    let unlisten: (() => void) | null = null;
    let releaseViz: (() => void) | null = null;
    let smoothEnergy = 0;

    void vizAcquire('immersive-dynamic-bg').then((fn) => {
      if (cancelled) fn();
      else releaseViz = fn;
    });

    void listenVizBands((bands) => {
      if (cancelled) return;
      let sum = 0;
      const n = Math.min(24, bands.length);
      for (let i = 0; i < n; i += 1) {
        sum += bands[i] ?? 0;
      }
      const raw = n > 0 ? Math.min(1, (sum / n) * 2.1) : 0;
      smoothEnergy += (raw - smoothEnergy) * 0.16;
      stage.style.setProperty('--bg-energy', smoothEnergy.toFixed(3));
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });

    return () => {
      cancelled = true;
      unlisten?.();
      releaseViz?.();
      stage.style.setProperty('--bg-energy', '0');
    };
  });

  const activeLineIndex = $derived.by(() => {
    const lines = richLyrics?.lines ?? [];
    if (lines.length === 0) return -1;
    let active = -1;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].startMs <= positionMs + 80) {
        active = i;
      } else {
        break;
      }
    }
    return active;
  });

  // Auto-scroll suave SOLO dentro del contenedor de letras (nunca usar `scrollIntoView` porque
  // en Chromium/WebView2 desplaza los contenedores padre y levanta toda la ventana inmersiva).
  $effect(() => {
    const idx = activeLineIndex;
    const container = lyricsViewport;
    if (!container || idx < 0 || idx === lastAutoScrolledLine) return;
    lastAutoScrolledLine = idx;
    const target = container.querySelector<HTMLElement>(`[data-lyric-idx="${idx}"]`);
    if (target) {
      const targetTop = target.offsetTop - container.clientHeight / 2 + target.offsetHeight / 2;
      container.scrollTo({
        top: Math.max(0, targetTop),
        behavior: 'smooth',
      });
    }
  });

  async function handleFetchOnlineLyrics(providerOverride?: LyricsProviderId) {
    if (track?.id === undefined || track?.id === null || track.id === 0 || loadingLyrics) return;
    const provider = providerOverride ?? selectedProvider;
    selectedProvider = provider;
    showLyricsMenu = false;
    lyricsVisible = true;
    loadingLyrics = true;
    try {
      const fetched = await lyricsFetchRich(track.id, true, provider === 'auto' ? null : provider);
      richLyrics = fetched;
      // Sincroniza con playerStore para que la pestaña clásica `Letras (.lrc)` muestre exactamente lo mismo.
      if (fetched.lines.length > 0 || fetched.plainText) {
        void playerStore.loadLyrics(track.id, false);
      }
    } finally {
      loadingLyrics = false;
    }
  }

  function getProgressMsFromPointer(e: PointerEvent): number {
    if (!progressBarEl || durationMs <= 0) return 0;
    const rect = progressBarEl.getBoundingClientRect();
    if (rect.width <= 0) return 0;
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    return Math.round(ratio * durationMs);
  }

  function handleProgressPointerDown(e: PointerEvent) {
    if (e.button !== 0 || durationMs <= 0) return;
    isDraggingProgress = true;
    progressBarEl?.setPointerCapture(e.pointerId);
    dragPositionMs = getProgressMsFromPointer(e);
  }

  function handleProgressPointerMove(e: PointerEvent) {
    if (!isDraggingProgress) return;
    dragPositionMs = getProgressMsFromPointer(e);
  }

  function handleProgressPointerUp(e: PointerEvent) {
    if (!isDraggingProgress) return;
    isDraggingProgress = false;
    if (progressBarEl && progressBarEl.hasPointerCapture(e.pointerId)) {
      progressBarEl.releasePointerCapture(e.pointerId);
    }
    const targetMs = getProgressMsFromPointer(e);
    dragPositionMs = null;
    prevAudioPosMs = targetMs;
    onSeek?.(targetMs);
    if (videoEl && isSyncedMusicVideo) {
      syncVideoToPlayback(videoEl, true, targetMs);
    }
  }

  function handleSeekToLine(startMs: number) {
    prevAudioPosMs = startMs;
    onSeek?.(startMs);
    if (videoEl && isSyncedMusicVideo) {
      syncVideoToPlayback(videoEl, true, startMs);
    }
  }

  function handleShellPointerMove(e: PointerEvent) {
    const nearTop = e.clientY <= 72;
    if (nearTop !== topbarHover) {
      topbarHover = nearTop;
    }
  }

  function handleCoverImgError() {
    if (artworkSrc && artworkSrc.includes('/hq720.jpg')) {
      coverFallbackUrl = artworkSrc.replace('/hq720.jpg', '/hqdefault.jpg');
    }
  }

  function wordState(startMs: number, endMs: number | null): 'past' | 'active' | 'future' {
    if (positionMs < startMs) return 'future';
    if (endMs !== null && positionMs >= endMs) return 'past';
    return 'active';
  }

  /** Progreso continuo 0..100 de una palabra para el barrido suave letra por letra (estilo ytm-rs). */
  function wordFillPct(startMs: number, endMs: number | null, lineEndMs: number | null): number {
    if (positionMs <= startMs) return 0;
    const effectiveEnd = endMs ?? lineEndMs ?? startMs + 550;
    const span = Math.max(90, effectiveEnd - startMs);
    if (positionMs >= effectiveEnd) return 100;
    return Math.max(0, Math.min(100, ((positionMs - startMs) / span) * 100));
  }

  function lineBlurClass(idx: number): string {
    if (activeLineIndex < 0) return 'dist-0';
    const d = Math.abs(idx - activeLineIndex);
    if (d === 0) return 'dist-0';
    if (d === 1) return 'dist-1';
    if (d === 2) return 'dist-2';
    return 'dist-far';
  }

  function formatProviderLabel(p: string): string {
    switch (p) {
      case 'better-lyrics':
        return 'Better Lyrics';
      case 'lyricsplus':
        return 'LyricsPlus';
      case 'lrclib':
        return 'LRCLIB';
      case 'lrcred':
        return 'lrc.red';
      case 'local':
        return 'Local';
      case 'embedded':
        return 'Incrustadas';
      default:
        return p;
    }
  }

  function lineHasWords(line: RichLyricLine): boolean {
    return line.words.length > 0;
  }
</script>

<svelte:window onpointermove={handleShellPointerMove} onblur={() => (topbarHover = false)} />

<div
  class="immersive-shell"
  class:is-playing={isPlaying}
  use:wheelVolume={{ value: volume, onChange: onVolumeChange }}
>
  <!-- Fondo dinámico animado estilo YouTube Music Dynamic Theme 4.0 (siempre oscuro cinematográfico) -->
  {#if artworkSrc}
    <div class="dynamic-bg-stage" bind:this={dynamicBgStageEl} aria-hidden="true">
      <div class="ambient-backdrop layer-a" style="background-image: url('{artworkSrc}')"></div>
      <div class="ambient-backdrop layer-b" style="background-image: url('{artworkSrc}')"></div>
      <div class="ambient-backdrop layer-c" style="background-image: url('{artworkSrc}')"></div>
    </div>
  {/if}
  <div class="ambient-scrim"></div>

  <!-- Barra superior integrada estilo Aeri con exactamente las mismas posiciones que Ahora suena -->
  <header
    class="immersive-topbar"
    class:is-visible={isTopbarVisible}
    data-tauri-drag-region
    onfocusin={() => (topbarFocus = true)}
    onfocusout={(e) => {
      const next = e.relatedTarget as Node | null;
      if (!next || !(e.currentTarget as HTMLElement).contains(next)) {
        topbarFocus = false;
      }
    }}
  >
    <div class="topbar-edge-left">
      <button
        type="button"
        class="glass-circle-btn"
        onclick={onClose}
        aria-label="Volver a la biblioteca"
        title="Volver a la biblioteca"
      >
        <Icon name="arrow-left" size={15} />
      </button>
    </div>

    <div class="topbar-aligned-track" data-tauri-drag-region>
      <div class="topbar-slot-cover" data-tauri-drag-region>
        <!-- Switch Portada / Videoclip centrado exactamente sobre la línea media de la portada -->
        <div class="visual-mode-toggle" role="group" aria-label="Modo visual inmersivo">
          <button
            type="button"
            class="visual-mode-btn"
            class:is-active={visualMode === 'cover'}
            aria-pressed={visualMode === 'cover'}
            onclick={() => (visualMode = 'cover')}
          >
            Portada
          </button>
          <button
            type="button"
            class="visual-mode-btn"
            class:is-active={visualMode === 'video'}
            aria-pressed={visualMode === 'video'}
            onclick={() => (visualMode = 'video')}
            title="Reproducir videoclip sincronizado (local u online)"
          >
            {loadingVideo ? 'Cargando…' : 'Videoclip'}
          </button>
        </div>
      </div>

      <div class="topbar-slot-meta" data-tauri-drag-region>
        <!-- Pestañas integradas en la misma línea vertical exacta que el título en Ahora suena -->
        <div class="visual-mode-toggle" role="tablist" aria-label="Modos de Ahora suena">
          <button
            type="button"
            role="tab"
            aria-selected={false}
            class="visual-mode-btn"
            onclick={() => (onSelectTab ? onSelectTab('disc') : onExitImmersive?.())}
            title="Modo Disco y visualizador"
          >
            <Icon name="disc" size={13} />
            <span>Disco</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={false}
            class="visual-mode-btn"
            onclick={() => (onSelectTab ? onSelectTab('lyrics') : onExitImmersive?.())}
            title="Panel de letras"
          >
            <Icon name="music" size={13} />
            <span>Letras</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={true}
            class="visual-mode-btn is-active"
            title="Modo Inmersivo"
          >
            <Icon name="sparkle" size={13} />
            <span>Inmersivo</span>
          </button>
        </div>
      </div>
    </div>

    <div class="topbar-right">
      {#if track && track.id > 0 && onToggleFavorite}
        <button
          type="button"
          class="glass-circle-btn"
          class:is-active={track.favorite}
          onclick={() => onToggleFavorite?.(track.id)}
          aria-label={track.favorite ? 'Quitar de favoritos' : 'Añadir a favoritos'}
          title={track.favorite ? 'Quitar de favoritos' : 'Añadir a favoritos'}
        >
          <Icon name={track.favorite ? 'heart-fill' : 'heart'} size={14} />
        </button>
      {/if}
      {#if onOpenMiniPlayer}
        <button
          type="button"
          class="glass-pill-btn"
          onclick={onOpenMiniPlayer}
          aria-label="Abrir Mini-Player"
          title="Abrir Mini-Player"
        >
          <Icon name="miniplayer" size={13} />
          <span>Mini</span>
        </button>
      {/if}
      <WindowControls />
    </div>
  </header>

  <!-- Escenario principal: 2 columnas con letras o portada/videoclip 16:9 centrado -->
  <div
    class="immersive-stage"
    class:is-centered={!showLyricsColumn}
    class:is-video-mode={visualMode === 'video'}
  >
    <!-- Columna izquierda: Portada 1:1 siempre íntegra o Videoclip 16:9 + controles abajo -->
    <section class="visual-column" class:is-video-layout={visualMode === 'video'}>
      <div class="media-canvas" class:is-widescreen={visualMode === 'video'}>
        {#if animatedVideoUrl && !videoLoadError}
          <video
            bind:this={videoEl}
            class="animated-cover-video"
            class:is-widescreen-video={visualMode === 'video'}
            src={animatedVideoUrl}
            poster={artworkSrc ?? undefined}
            autoplay={!isSyncedMusicVideo}
            loop={!isSyncedMusicVideo}
            muted
            playsinline
            preload="auto"
            onloadedmetadata={handleVideoLoadedMetadata}
            oncanplay={handleVideoCanPlayOrSeeked}
            onseeked={handleVideoCanPlayOrSeeked}
            onerror={handleVideoError}
          ></video>
        {:else if artworkSrc}
          <img
            src={artworkSrc}
            alt={track?.album ?? track?.title ?? 'Portada'}
            class="static-cover-img"
            onerror={handleCoverImgError}
          />
        {:else}
          <div class="cover-fallback">
            <Icon name="music" size={64} />
          </div>
        {/if}
        {#if loadingVideo && visualMode === 'video'}
          <div class="video-loading-pill" role="status">
            <span>Cargando videoclip 720p…</span>
          </div>
        {:else if videoLoadError && visualMode === 'video'}
          <div class="video-loading-pill is-error" role="status">
            <span>No se pudo cargar el videoclip</span>
            <button
              type="button"
              class="video-retry-btn"
              onclick={() => {
                videoLoadError = false;
                videoRetryNonce += 1;
              }}
            >
              Reintentar
            </button>
          </div>
        {/if}
      </div>

      <div class="bottom-player-dock">
        <div class="track-heading">
          <h1 class="immersive-title">{track?.title ?? 'Sin pista activa'}</h1>
          <p class="immersive-subtitle">
            {track?.album ? `${track.album} — ` : ''}{track?.artist ?? 'Artista desconocido'}
          </p>
        </div>

        <div class="slim-progress-wrap">
          <div
            bind:this={progressBarEl}
            class="slim-progress-hitbox"
            class:is-dragging={isDraggingProgress}
            role="slider"
            tabindex="0"
            aria-label="Posición de reproducción"
            aria-valuemin={0}
            aria-valuemax={durationMs}
            aria-valuenow={Math.round(effectivePositionMs)}
            onpointerdown={handleProgressPointerDown}
            onpointermove={handleProgressPointerMove}
            onpointerup={handleProgressPointerUp}
            onpointercancel={handleProgressPointerUp}
          >
            <div class="slim-progress-bar">
              <span class="slim-progress-fill" style="width: {progressPct}%"></span>
            </div>
            <span class="slim-progress-thumb" style="left: {progressPct}%"></span>
          </div>
          <div class="slim-time-row">
            <span>{formatDuration(effectivePositionMs)}</span>
            <span>{durationMs > 0 ? formatDuration(durationMs) : '--:--'}</span>
          </div>
        </div>

        <div class="immersive-controls">
          <button
            type="button"
            class="ctrl-icon-btn"
            class:is-active={shuffle}
            onclick={onToggleShuffle}
            aria-label="Aleatorio"
          >
            <Icon name="shuffle" size={18} />
          </button>
          <button type="button" class="ctrl-icon-btn" onclick={onPrev} aria-label="Anterior">
            <Icon name="skip-back" size={22} />
          </button>
          <button
            type="button"
            class="ctrl-play-btn"
            onclick={onTogglePlay}
            aria-label={isPlaying ? 'Pausar' : 'Reproducir'}
          >
            <Icon name={isPlaying ? 'pause' : 'play'} size={26} />
          </button>
          <button type="button" class="ctrl-icon-btn" onclick={onNext} aria-label="Siguiente">
            <Icon name="skip-forward" size={22} />
          </button>
          <button
            type="button"
            class="ctrl-icon-btn"
            class:is-active={repeat !== 'off'}
            onclick={onToggleRepeat}
            aria-label="Repetir"
          >
            <Icon name={repeat === 'one' ? 'repeat-one' : 'repeat'} size={18} />
          </button>
        </div>
      </div>
    </section>

    <!-- Columna derecha: Letras sincronizadas palabra por palabra con blur progresivo -->
    {#if showLyricsColumn}
      <section class="lyrics-column">
        <div class="lyrics-viewport" bind:this={lyricsViewport}>
          {#if loadingLyrics && (!richLyrics || richLyrics.lines.length === 0)}
            <div class="lyrics-empty-state">
              <p class="lyrics-status-text">Buscando letras sincronizadas…</p>
            </div>
          {:else if richLyrics && richLyrics.lines.length > 0}
            <div class="lyrics-scroll-pad"></div>
            {#each richLyrics.lines as line, idx (idx)}
              <button
                type="button"
                data-lyric-idx={idx}
                class="lyric-line-btn {lineBlurClass(idx)}"
                class:is-active={idx === activeLineIndex}
                class:is-past={activeLineIndex >= 0 && idx < activeLineIndex}
                onclick={() => handleSeekToLine(line.startMs)}
              >
                {#if lineHasWords(line) && idx === activeLineIndex}
                  {#each line.words as w, wIdx (wIdx)}
                    {@const st = wordState(w.startMs, w.endMs)}
                    {@const pct = wordFillPct(w.startMs, w.endMs, line.endMs)}
                    <span
                      class="lyric-word"
                      class:is-word-past={st === 'past'}
                      class:is-word-active={st === 'active'}
                      style="--w-pct: {pct.toFixed(1)}%">{w.text}</span
                    >
                  {/each}
                {:else}
                  <span>{line.text || '♪'}</span>
                {/if}
              </button>
            {/each}
            <div class="lyrics-scroll-pad"></div>
          {:else if richLyrics?.plainText}
            <div class="lyrics-plain-box">
              {#each richLyrics.plainText.split('\n') as plainLine, pIdx (pIdx)}
                <p class="plain-lyric-line">{plainLine || ' '}</p>
              {/each}
            </div>
          {/if}
        </div>
      </section>
    {/if}
  </div>

  <!-- Pie dedicado (sin solaparse jamás con los controles de reproducción) -->
  <footer class="immersive-footer">
    <div class="floating-right-dock">
      {#if richLyrics && richLyrics.provider !== 'none'}
        <span class="provider-chip">
          {formatProviderLabel(richLyrics.provider)}{richLyrics.wordSynced ? ' · Palabra' : ''}
        </span>
      {/if}

      <div class="floating-pills">
        {#if showVolumePopover}
          <div class="volume-popover">
            <input
              type="range"
              min="0"
              max="100"
              value={volume}
              oninput={(e) => onVolumeChange?.(Number((e.currentTarget as HTMLInputElement).value))}
              aria-label="Volumen"
            />
            <span class="vol-label">{volume}%</span>
          </div>
        {/if}

        {#if showLyricsMenu && track && track.id !== 0}
          <div
            class="lyrics-provider-popover"
            role="menu"
            aria-label="Opciones y proveedor de letras"
          >
            <button
              type="button"
              role="menuitem"
              class="lyrics-menu-item lyrics-toggle-item"
              onclick={() => {
                lyricsVisible = !lyricsVisible;
                showLyricsMenu = false;
              }}
            >
              <span>{lyricsVisible ? 'Ocultar letras' : 'Mostrar letras'}</span>
              <span class="lyrics-menu-badge">{lyricsVisible ? 'ON' : 'OFF'}</span>
            </button>

            {#if settingsStore.onlineEnabled}
              <div class="lyrics-menu-divider"></div>
              <span class="lyrics-menu-title">Proveedor de letras</span>
              {#each LYRICS_PROVIDERS as p (p.id)}
                <button
                  type="button"
                  role="menuitem"
                  class="lyrics-menu-item"
                  class:is-selected={selectedProvider === p.id}
                  disabled={loadingLyrics}
                  onclick={() => void handleFetchOnlineLyrics(p.id)}
                >
                  <span>{p.label}</span>
                  {#if richLyrics?.provider === p.id}
                    <span class="lyrics-menu-badge">activo</span>
                  {/if}
                </button>
              {/each}
            {/if}
          </div>
        {/if}

        <button
          type="button"
          class="glass-circle-btn"
          class:is-active={showVolumePopover}
          onclick={() => {
            showVolumePopover = !showVolumePopover;
            if (showVolumePopover) showLyricsMenu = false;
          }}
          aria-label="Volumen"
          title="Volumen"
        >
          <Icon name={volume === 0 ? 'volume-x' : 'volume'} size={15} />
        </button>

        {#if track && track.id !== 0 && (settingsStore.onlineEnabled || hasLyrics)}
          <button
            type="button"
            class="glass-circle-btn"
            class:is-active={showLyricsMenu}
            onclick={() => {
              showLyricsMenu = !showLyricsMenu;
              if (showLyricsMenu) showVolumePopover = false;
            }}
            disabled={loadingLyrics}
            aria-label="Opciones y proveedor de letras"
            title="Ocultar/mostrar letras o cambiar proveedor"
          >
            <Icon name={hasLyrics ? 'sliders' : 'music'} size={15} />
          </button>
        {/if}

        <button
          type="button"
          class="glass-queue-btn"
          class:is-active={isQueueOpen}
          onclick={onToggleQueue}
          aria-label="Cola de reproducción"
        >
          <span>Cola</span>
          <Icon name="queue" size={15} />
        </button>
      </div>
    </div>
  </footer>
</div>

<style>
  /* Modo inmersivo siempre usa superficie cinematográfica oscura (inmune al modo claro) */
  .immersive-shell {
    position: relative;
    width: 100%;
    height: 100%;
    max-height: 100vh;
    overflow: hidden;
    background-color: var(--immersive-bg);
    color: var(--immersive-text);
    --surface: var(--immersive-bg);
    --surface-elevated: var(--immersive-popover);
    --surface-row-hover: var(--immersive-glass-hover);
    --text-primary: var(--immersive-text);
    --text-secondary: var(--immersive-text-secondary);
    --text-muted: var(--immersive-text-muted);
    --divider: var(--immersive-border);
    --control-border: 1px solid var(--immersive-border);
    --shadow-dark: var(--immersive-shadow);
    display: flex;
    flex-direction: column;
  }

  .dynamic-bg-stage {
    position: absolute;
    inset: -14%;
    overflow: hidden;
    pointer-events: none;
    z-index: 0;
    --bg-energy: 0;
    transform: scale(calc(1 + var(--bg-energy, 0) * 0.06));
    filter: brightness(calc(0.95 + var(--bg-energy, 0) * 0.25))
      saturate(calc(1.15 + var(--bg-energy, 0) * 0.45));
    transition:
      transform 140ms linear,
      filter 140ms linear;
  }

  .ambient-backdrop {
    position: absolute;
    inset: -24%;
    background-size: cover;
    background-position: center;
    pointer-events: none;
    will-change: transform;
  }

  .ambient-backdrop.layer-a {
    filter: blur(72px) saturate(2.15) brightness(0.78);
    opacity: 0.92;
    animation: dynamic-bg-drift-a 26s ease-in-out infinite alternate;
    animation-play-state: paused;
  }

  .ambient-backdrop.layer-b {
    filter: blur(92px) saturate(2.35) brightness(0.68);
    opacity: 0.68;
    mix-blend-mode: screen;
    animation: dynamic-bg-drift-b 34s ease-in-out infinite alternate;
    animation-play-state: paused;
  }

  .ambient-backdrop.layer-c {
    filter: blur(110px) saturate(2.5) hue-rotate(16deg) brightness(0.6);
    opacity: 0.46;
    mix-blend-mode: color-dodge;
    animation: dynamic-bg-drift-c 42s linear infinite;
    animation-play-state: paused;
  }

  .immersive-shell.is-playing .ambient-backdrop {
    animation-play-state: running;
  }

  @keyframes dynamic-bg-drift-a {
    0% {
      transform: scale(1.22) rotate(0deg) translate3d(-6%, -4%, 0);
    }
    50% {
      transform: scale(1.38) rotate(18deg) translate3d(7%, 5%, 0);
    }
    100% {
      transform: scale(1.26) rotate(-14deg) translate3d(-4%, 7%, 0);
    }
  }

  @keyframes dynamic-bg-drift-b {
    0% {
      transform: scale(1.28) rotate(12deg) translate3d(7%, -5%, 0);
    }
    50% {
      transform: scale(1.18) rotate(-20deg) translate3d(-8%, 4%, 0);
    }
    100% {
      transform: scale(1.4) rotate(10deg) translate3d(5%, 8%, 0);
    }
  }

  @keyframes dynamic-bg-drift-c {
    0% {
      transform: scale(1.3) rotate(0deg);
    }
    100% {
      transform: scale(1.3) rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .ambient-backdrop {
      animation: none;
    }
    .dynamic-bg-stage {
      transform: none;
      filter: none;
    }
  }

  .ambient-scrim {
    position: absolute;
    inset: 0;
    z-index: 1;
    backdrop-filter: blur(26px) saturate(1.35);
    background: radial-gradient(
      ellipse at 35% 42%,
      color-mix(in srgb, var(--immersive-scrim) 24%, transparent) 0%,
      color-mix(in srgb, var(--immersive-scrim) 54%, transparent) 66%,
      color-mix(in srgb, var(--immersive-scrim) 78%, transparent) 100%
    );
    pointer-events: none;
  }

  .immersive-topbar {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    z-index: 12;
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 54px;
    box-sizing: border-box;
    padding: var(--space-3) var(--space-4);
    background: linear-gradient(
      180deg,
      color-mix(in srgb, var(--immersive-scrim) 84%, transparent) 0%,
      color-mix(in srgb, var(--immersive-scrim) 42%, transparent) 72%,
      transparent 100%
    );
    opacity: 0;
    transform: translateY(-6px);
    pointer-events: none;
    transition:
      opacity var(--dur-normal) var(--ease-out),
      transform var(--dur-normal) var(--ease-out);
  }

  .immersive-topbar.is-visible,
  .immersive-topbar:hover,
  .immersive-topbar:focus-within {
    opacity: 1;
    transform: translateY(0);
    pointer-events: auto;
  }

  .topbar-edge-left,
  .topbar-right {
    position: relative;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  /* Misma pista alineada exacta que NowPlayingView: Portada/Videoclip centrado sobre portada, pestañas alineadas al título */
  .topbar-aligned-track {
    position: absolute;
    left: 50%;
    transform: translateX(-50%);
    width: min(1080px, 100%);
    padding: 0 var(--space-6);
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: var(--space-7);
    pointer-events: none;
  }

  .topbar-slot-cover {
    flex: 1;
    max-width: 440px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .topbar-slot-meta {
    flex: 1;
    min-width: 320px;
    display: flex;
    align-items: center;
    justify-content: flex-start;
    gap: var(--space-2);
  }

  .topbar-slot-cover > *,
  .topbar-slot-meta > * {
    pointer-events: auto;
  }

  @media (max-width: 1080px) {
    .topbar-aligned-track {
      position: static;
      transform: none;
      width: auto;
      flex: 1;
      padding: 0 var(--space-2);
      gap: var(--space-3);
      justify-content: center;
    }

    .topbar-slot-cover,
    .topbar-slot-meta {
      flex: 0 1 auto;
      min-width: 0;
    }
  }

  .glass-pill-btn {
    height: 32px;
    border-radius: var(--radius-control);
    border: 1px solid var(--immersive-border);
    background-color: var(--immersive-glass);
    color: var(--immersive-text-secondary);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0 var(--space-3);
    gap: var(--space-1);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .glass-pill-btn:hover {
    color: var(--immersive-text);
    background-color: var(--immersive-glass-hover);
  }

  .glass-queue-btn {
    height: 34px;
    border-radius: var(--radius-control);
    border: 1px solid var(--immersive-border);
    background-color: var(--immersive-glass);
    color: var(--immersive-text-secondary);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0 var(--space-3);
    gap: var(--space-2);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .glass-circle-btn {
    width: 32px;
    height: 32px;
    border-radius: var(--radius-round);
    border: 1px solid var(--immersive-border);
    background-color: var(--immersive-glass);
    color: var(--immersive-text-secondary);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .glass-circle-btn:hover,
  .glass-queue-btn:hover,
  .glass-circle-btn.is-active,
  .glass-queue-btn.is-active {
    color: var(--immersive-text);
    background-color: var(--immersive-glass-hover);
  }

  .visual-mode-toggle {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    height: 32px;
    box-sizing: border-box;
    border-radius: var(--radius-control);
    border: 1px solid var(--immersive-border);
    background-color: var(--immersive-glass);
  }

  .visual-mode-btn {
    height: 100%;
    padding: 0 var(--space-2);
    border-radius: var(--radius-sm);
    border: none;
    background: transparent;
    color: var(--immersive-text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .glass-pill-btn.is-active {
    color: var(--immersive-text);
    background-color: var(--immersive-glass-hover);
    border-color: color-mix(in srgb, var(--immersive-accent) 60%, var(--immersive-border));
  }

  .lyrics-menu-divider {
    height: 1px;
    background-color: var(--immersive-border);
    margin: 4px 0;
  }

  .visual-mode-btn:hover {
    color: var(--immersive-text);
  }

  .visual-mode-btn.is-active {
    background-color: color-mix(in srgb, var(--immersive-text) 18%, transparent);
    color: var(--immersive-text);
  }

  .immersive-stage {
    position: relative;
    z-index: 2;
    flex: 1 1 0;
    min-height: 0;
    width: min(1080px, 100%);
    margin: 0 auto;
    display: grid;
    grid-template-columns: minmax(0, 440px) minmax(320px, 1fr);
    gap: var(--space-7);
    padding: var(--space-6) var(--space-6) var(--space-2);
    box-sizing: border-box;
    overflow: hidden;
  }

  .immersive-stage.is-centered {
    grid-template-columns: minmax(280px, min(520px, 100%));
    justify-content: center;
  }

  .immersive-stage.is-centered.is-video-mode {
    grid-template-columns: minmax(320px, min(920px, 100%));
    justify-content: center;
  }

  .visual-column {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
    box-sizing: border-box;
    min-height: 0;
    max-height: 100%;
    overflow: hidden;
  }

  .visual-column.is-video-layout {
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
  }

  /* Portada 1:1 flotante estilo ytm-rs: siempre cuadrada y completa al redimensionar la ventana */
  .media-canvas {
    position: relative;
    flex: 0 1 auto;
    width: min(100%, 44vh, 420px);
    aspect-ratio: 1 / 1;
    max-height: 54vh;
    overflow: hidden;
    border-radius: var(--radius-panel);
    background-color: color-mix(in srgb, var(--surface-elevated) 60%, transparent);
    box-shadow: 0 22px 54px color-mix(in srgb, var(--shadow-dark) 62%, transparent);
    border: 1px solid color-mix(in srgb, var(--text-primary) 10%, transparent);
  }

  .media-canvas.is-widescreen {
    flex: 1 1 0;
    min-height: 0;
    width: 100%;
    max-width: 100%;
    max-height: 100%;
    aspect-ratio: auto;
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: transparent;
    box-shadow: none;
    border: none;
    border-radius: var(--radius-panel);
  }

  .animated-cover-video,
  .static-cover-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .animated-cover-video.is-widescreen-video {
    max-width: 100%;
    max-height: 100%;
    width: auto;
    height: auto;
    aspect-ratio: 16 / 9;
    object-fit: contain;
    border-radius: var(--radius-panel);
    background-color: var(--viz-void);
    box-shadow: 0 20px 50px color-mix(in srgb, var(--shadow-dark) 64%, transparent);
  }

  .bottom-player-dock {
    position: relative;
    z-index: 3;
    width: min(100%, 44vh, 420px);
    flex-shrink: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .visual-column.is-video-layout .bottom-player-dock {
    width: min(100%, 760px);
    padding: var(--space-1) var(--space-2) 0;
    gap: var(--space-2);
  }

  .cover-fallback {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: var(--surface-elevated);
    color: var(--text-muted);
  }

  .video-loading-pill {
    position: absolute;
    top: var(--space-3);
    left: var(--space-3);
    z-index: 4;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-control);
    border: 1px solid var(--immersive-border);
    background-color: var(--immersive-glass);
    color: var(--immersive-text);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    pointer-events: none;
  }

  .video-loading-pill.is-error {
    pointer-events: auto;
  }

  .video-retry-btn {
    border: 1px solid var(--immersive-border);
    background-color: var(--immersive-glass-hover);
    color: var(--immersive-text);
    border-radius: var(--radius-sm);
    padding: 2px var(--space-2);
    font-family: var(--font-sans);
    font-size: 11px;
    font-weight: var(--fw-semibold);
    cursor: pointer;
  }

  .video-retry-btn:hover {
    background-color: color-mix(in srgb, var(--immersive-text) 20%, transparent);
  }

  .immersive-title {
    margin: 0;
    font-size: clamp(1.15rem, 2vw, 1.65rem);
    font-weight: var(--fw-bold);
    letter-spacing: -0.02em;
    color: var(--text-primary);
    line-height: 1.18;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .immersive-subtitle {
    margin: var(--space-1) 0 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .slim-progress-wrap {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .slim-progress-hitbox {
    position: relative;
    width: 100%;
    height: 24px;
    display: flex;
    align-items: center;
    cursor: pointer;
    touch-action: none;
    user-select: none;
    outline: none;
  }

  .slim-progress-bar {
    position: relative;
    width: 100%;
    height: 8px;
    border-radius: var(--radius-round);
    background-color: color-mix(in srgb, var(--text-primary) 22%, transparent);
    overflow: hidden;
    transition: height var(--dur-fast) var(--ease-out);
  }

  .slim-progress-hitbox:hover .slim-progress-bar,
  .slim-progress-hitbox.is-dragging .slim-progress-bar {
    height: 10px;
  }

  .slim-progress-fill {
    display: block;
    height: 100%;
    border-radius: var(--radius-round);
    background-color: var(--dyn-accent);
  }

  .slim-progress-thumb {
    position: absolute;
    top: 50%;
    width: 14px;
    height: 14px;
    border-radius: var(--radius-round);
    background-color: var(--text-primary);
    border: 2px solid var(--dyn-accent);
    transform: translate(-50%, -50%) scale(0.85);
    opacity: 0.9;
    pointer-events: none;
    transition:
      transform var(--dur-fast) var(--ease-out),
      opacity var(--dur-fast) var(--ease-out);
  }

  .slim-progress-hitbox:hover .slim-progress-thumb,
  .slim-progress-hitbox.is-dragging .slim-progress-thumb {
    transform: translate(-50%, -50%) scale(1.1);
    opacity: 1;
  }

  .slim-time-row {
    display: flex;
    justify-content: space-between;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .immersive-controls {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-5);
    padding-top: var(--space-1);
  }

  .ctrl-icon-btn,
  .ctrl-play-btn {
    background: transparent;
    border: none;
    color: var(--text-secondary);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-2);
    border-radius: var(--radius-round);
    transition:
      color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .ctrl-play-btn {
    color: var(--text-primary);
    transform: scale(1.1);
  }

  .ctrl-icon-btn:hover,
  .ctrl-play-btn:hover {
    color: var(--text-primary);
    transform: scale(1.12);
  }

  .ctrl-icon-btn.is-active {
    color: var(--brand-magenta-soft);
  }

  .lyrics-column {
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .lyrics-viewport {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-4) var(--space-4) var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    mask-image: linear-gradient(
      180deg,
      transparent 0%,
      var(--surface) 14%,
      var(--surface) 84%,
      transparent 100%
    );
    scrollbar-width: none;
  }

  .lyrics-viewport::-webkit-scrollbar {
    display: none;
  }

  .lyrics-scroll-pad {
    min-height: 36%;
    flex-shrink: 0;
  }

  .lyric-line-btn {
    background: transparent;
    border: none;
    padding: var(--space-1) 0;
    text-align: left;
    font-family: var(--font-sans);
    font-size: clamp(1.35rem, 2.3vw, 2rem);
    font-weight: var(--fw-bold);
    line-height: 1.28;
    letter-spacing: -0.02em;
    color: color-mix(in srgb, var(--text-primary) 42%, transparent);
    cursor: pointer;
    transition:
      opacity var(--dur-base) var(--ease-out),
      filter var(--dur-base) var(--ease-out),
      transform var(--dur-base) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .lyric-line-btn.dist-0 {
    filter: blur(0);
    opacity: 1;
    color: color-mix(in srgb, var(--text-primary) 58%, transparent);
    transform: scale(1.03);
    transform-origin: left center;
  }

  .lyric-line-btn.dist-1 {
    filter: blur(2px);
    opacity: 0.48;
  }

  .lyric-line-btn.dist-2 {
    filter: blur(3.8px);
    opacity: 0.28;
  }

  .lyric-line-btn.dist-far {
    filter: blur(6px);
    opacity: 0.14;
  }

  .lyric-line-btn:hover {
    filter: blur(0);
    opacity: 0.94;
  }

  .lyric-line-btn.is-active:not(:has(.lyric-word)) {
    color: var(--text-primary);
    text-shadow:
      0 0 18px color-mix(in srgb, var(--text-primary) 52%, transparent),
      0 0 36px color-mix(in srgb, var(--dyn-accent) 42%, transparent);
  }

  .lyric-word {
    display: inline;
    background-image: linear-gradient(
      90deg,
      var(--text-primary) 0%,
      var(--text-primary) var(--w-pct, 0%),
      color-mix(in srgb, var(--text-primary) 34%, transparent) calc(var(--w-pct, 0%) + 10%),
      color-mix(in srgb, var(--text-primary) 34%, transparent) 100%
    );
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
    transition: filter 160ms ease-out;
  }

  .lyric-word.is-word-past,
  .lyric-word.is-word-active {
    filter: drop-shadow(0 0 12px color-mix(in srgb, var(--text-primary) 42%, transparent))
      drop-shadow(0 0 24px color-mix(in srgb, var(--dyn-accent) 36%, transparent));
  }

  .lyrics-empty-state {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    text-align: center;
  }

  .lyrics-status-text {
    margin: 0;
    font-size: var(--fs-md);
    color: var(--text-muted);
  }

  .lyrics-plain-box {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .plain-lyric-line {
    margin: 0;
    font-size: var(--fs-lg);
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .immersive-footer {
    position: relative;
    z-index: 6;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    padding: var(--space-2) var(--space-6) var(--space-4);
    box-sizing: border-box;
  }

  .floating-right-dock {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .provider-chip {
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--immersive-text-muted);
    letter-spacing: 0.01em;
    pointer-events: none;
    user-select: none;
  }

  .floating-pills {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .lyrics-provider-popover {
    position: absolute;
    right: 0;
    bottom: calc(100% + var(--space-2));
    min-width: 184px;
    padding: var(--space-2);
    border-radius: var(--radius-panel);
    background-color: var(--surface-elevated);
    border: var(--control-border);
    box-shadow: var(--neu-raised);
    display: flex;
    flex-direction: column;
    gap: 2px;
    z-index: 8;
  }

  .lyrics-menu-title {
    font-size: 11px;
    font-weight: var(--fw-semibold);
    color: var(--text-muted);
    padding: var(--space-1) var(--space-2);
  }

  .lyrics-menu-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    width: 100%;
    padding: var(--space-1) var(--space-2);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    text-align: left;
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .lyrics-menu-item:hover,
  .lyrics-menu-item.is-selected {
    background-color: color-mix(in srgb, var(--text-primary) 10%, transparent);
    color: var(--text-primary);
  }

  .lyrics-menu-badge {
    font-family: var(--font-mono);
    font-size: 10px;
    color: var(--brand-magenta-soft);
  }

  .volume-popover {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 4px 12px;
    border-radius: var(--radius-control);
    background-color: var(--surface-elevated);
    border: var(--control-border);
  }

  .volume-popover input[type='range'] {
    width: 84px;
    accent-color: var(--brand-magenta);
  }

  .vol-label {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
    min-width: 30px;
  }
</style>
