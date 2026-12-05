<script lang="ts">
  import type { RepeatMode, TrackDetail, TrackRow, VisualizerMode } from '../lib/ipc/types';
  import { coverSrc, listenVizBands, openExternalUrl, trackGet, vizAcquire } from '../lib/ipc';
  import { formatDuration } from '../lib/mock/data';
  import { wheelVolume } from '../lib/actions/wheel-volume';
  import { playerStore } from '../lib/stores';
  import PlayButton from '../lib/components/PlayButton.svelte';
  import NeuIconButton from '../lib/components/NeuIconButton.svelte';
  import NeuSlider from '../lib/components/NeuSlider.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';
  import WaveformSeekbar from '../lib/components/WaveformSeekbar.svelte';
  import LyricsPanel from '../lib/components/LyricsPanel.svelte';
  import Icon, { type IconName } from '../lib/components/Icon.svelte';
  import StarIndicator from '../lib/components/StarIndicator.svelte';
  import VisualizerCanvas from '../lib/components/VisualizerCanvas.svelte';
  import WindowControls from '../lib/components/WindowControls.svelte';

  interface Props {
    track: TrackRow | TrackDetail | null;
    isPlaying?: boolean;
    isLoading?: boolean;
    positionMs?: number;
    volume?: number;
    repeat?: RepeatMode;
    shuffle?: boolean;
    maucxHalo?: boolean;
    visualizerMode?: VisualizerMode;
    isQueueOpen?: boolean;
    onTogglePlay?: () => void;
    onPrev?: () => void;
    onNext?: () => void;
    onSeek?: (positionMs: number) => void;
    onScrub?: (active: boolean, tempPosMs?: number) => void;
    onVolumeChange?: (volume: number) => void;
    onToggleRepeat?: () => void;
    onToggleShuffle?: () => void;
    onToggleFavorite?: (trackId: number) => void;
    onToggleQueue?: () => void;
    onEditTrack?: (trackId: number) => void;
    onToggleVisualizer?: () => void;
    onOpenSettings?: () => void;
    onClose?: () => void;
  }

  let {
    track,
    isPlaying = false,
    isLoading = false,
    positionMs = 0,
    volume = 80,
    repeat = 'off',
    shuffle = false,
    maucxHalo = true,
    visualizerMode = 'bars',
    isQueueOpen = false,
    onTogglePlay,
    onPrev,
    onNext,
    onSeek,
    onScrub,
    onVolumeChange,
    onToggleRepeat,
    onToggleShuffle,
    onToggleFavorite,
    onToggleQueue,
    onEditTrack,
    onToggleVisualizer,
    onOpenSettings,
    onClose,
  }: Props = $props();

  let trackDetail = $state<TrackDetail | null>(null);
  let activeTab = $state<'disc' | 'lyrics'>('disc');
  let kickScale = $state(1);
  let linksExpanded = $state(false);
  let toolsExpanded = $state(false);

  // Efecto dinámico de rebote sincronizado con el kick/graves del audio FFT
  $effect(() => {
    if (!isPlaying || activeTab !== 'disc') {
      kickScale = 1;
      return;
    }

    let cancelled = false;
    let unlisten: (() => void) | null = null;
    let releaseViz: (() => void) | null = null;
    let currentKick = 0;

    void vizAcquire('now-playing-kick').then((fn) => {
      if (cancelled) {
        fn();
      } else {
        releaseViz = fn;
      }
    });

    void listenVizBands((incoming) => {
      if (cancelled) return;
      // Bandas 2 a 12 cubren sub-graves y la pegada del kick (~25 Hz a ~80 Hz)
      let sum = 0;
      const count = Math.min(incoming.length, 13);
      for (let i = 2; i < count; i++) {
        sum += incoming[i] ?? 0;
      }
      const bass = count > 2 ? sum / (count - 2) : 0;

      // Ataque instantáneo en picos de graves, caída amortiguada
      if (bass > currentKick) {
        currentKick = bass;
      } else {
        currentKick = currentKick * 0.82 + bass * 0.18;
      }

      // Umbral para aislar los golpes rítmicos del kick y evitar vibraciones por ruido
      if (currentKick > 0.16) {
        const intensity = Math.min(1, (currentKick - 0.16) / 0.74);
        kickScale = 1 + intensity * 0.052;
      } else {
        kickScale = 1;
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
      if (releaseViz) {
        releaseViz();
      }
      if (unlisten) {
        unlisten();
      }
      kickScale = 1;
    };
  });

  // Cargar links reales de TrackDetail cuando track cambia
  $effect(() => {
    const currentId = track?.id;
    if (currentId) {
      if (track && 'links' in track && Array.isArray((track as TrackDetail).links)) {
        trackDetail = track as TrackDetail;
      } else {
        void trackGet(currentId)
          .then((detail) => {
            trackDetail = detail;
          })
          .catch(() => {
            trackDetail = null;
          });
      }
    } else {
      trackDetail = null;
    }
  });

  const activeLinks = $derived(trackDetail?.links ?? []);
  const isMauCx = $derived(track?.artist === 'MauCX');
  const artworkSrc = $derived(coverSrc(track?.artworkPath));
  const durationMs = $derived(track?.durationMs ?? 180000);
  const progressRatio = $derived(
    durationMs > 0 ? Math.max(0, Math.min(1, positionMs / durationMs)) : 0,
  );
  const codecLabel = $derived(trackDetail?.codec ? trackDetail.codec.toUpperCase() : null);
  const sampleRateLabel = $derived(
    trackDetail?.sampleRate ? `${(trackDetail.sampleRate / 1000).toFixed(1)} kHz` : null,
  );
  const bitrateLabel = $derived(
    trackDetail?.bitrate ? `${Math.round(trackDetail.bitrate)} kbps` : null,
  );
  const progressPctText = $derived(`${String(Math.round(progressRatio * 100)).padStart(2, '0')}%`);

  const discRadius = 132;
  const discCircumference = 2 * Math.PI * discRadius;
  const ringDashOffset = $derived(discCircumference * (1 - progressRatio));

  // Sello radial dentado wireframe (16 puntas) exclusivo para el estilo B&W
  const bwSealPoints = Array.from({ length: 32 }, (_, idx) => {
    const angle = (idx * Math.PI) / 16 - Math.PI / 2;
    const r = idx % 2 === 0 ? 126 : 117;
    const x = (140 + r * Math.cos(angle)).toFixed(1);
    const y = (140 + r * Math.sin(angle)).toFixed(1);
    return `${x},${y}`;
  }).join(' ');

  function resolvePlatformIcon(platform: string, url: string): IconName {
    const normalized = platform.trim().toLowerCase();
    if (normalized === 'youtube') return 'youtube';
    if (normalized === 'soundcloud') return 'soundcloud';
    if (normalized === 'spotify') return 'spotify';
    if (normalized === 'bandcamp') return 'bandcamp';
    if (
      normalized === 'apple-music' ||
      normalized === 'apple_music' ||
      normalized === 'applemusic' ||
      normalized === 'apple'
    ) {
      return 'apple-music';
    }

    try {
      const host = new URL(url).hostname.toLowerCase();
      if (
        host === 'youtu.be' ||
        host.endsWith('.youtu.be') ||
        host === 'youtube.com' ||
        host.endsWith('.youtube.com')
      ) {
        return 'youtube';
      }
      if (host === 'soundcloud.com' || host.endsWith('.soundcloud.com') || host === 'snd.sc') {
        return 'soundcloud';
      }
      if (host === 'spotify.com' || host.endsWith('.spotify.com') || host === 'spoti.fi') {
        return 'spotify';
      }
      if (host === 'bandcamp.com' || host.endsWith('.bandcamp.com')) {
        return 'bandcamp';
      }
      if (host === 'music.apple.com' || host === 'itunes.apple.com') {
        return 'apple-music';
      }
    } catch {
      // URL inválida: usar icono genérico
    }

    return 'external-link';
  }

  function formatPlatformName(platform: string, url = ''): string {
    const icon = resolvePlatformIcon(platform, url);
    switch (icon) {
      case 'youtube':
        return 'YouTube';
      case 'soundcloud':
        return 'SoundCloud';
      case 'bandcamp':
        return 'Bandcamp';
      case 'spotify':
        return 'Spotify';
      case 'apple-music':
        return 'Apple Music';
      default:
        return platform.charAt(0).toUpperCase() + platform.slice(1);
    }
  }

  const linksCountLabel = $derived(
    activeLinks.length === 0
      ? 'Sin enlaces'
      : activeLinks.length === 1
        ? '1 enlace'
        : `${activeLinks.length} enlaces`,
  );

  const hasAbLoop = $derived(
    playerStore.abLoop.startMs !== null || playerStore.abLoop.endMs !== null,
  );

  const toolsSummaryParts = $derived.by(() => {
    const parts: string[] = [];
    if (hasAbLoop) {
      const a =
        playerStore.abLoop.startMs !== null ? formatDuration(playerStore.abLoop.startMs) : '—';
      const b = playerStore.abLoop.endMs !== null ? formatDuration(playerStore.abLoop.endMs) : '—';
      parts.push(`A–B ${a}–${b}`);
    }
    if (playerStore.sleepTimerRemainingSec !== null) {
      parts.push(`Sleep ${formatSleepRemaining(playerStore.sleepTimerRemainingSec)}`);
    }
    return parts;
  });

  function formatHandle(url: string): string {
    return url.replace(/^https?:\/\/(www\.)?/, '').replace(/\/$/, '');
  }

  function handleOpenLink(url: string) {
    if (url) {
      void openExternalUrl(url).catch((err) => {
        console.error('Error opening external url:', err);
      });
    }
  }

  // Bucle A-B
  function handleSetPointA() {
    const currentEnd = playerStore.abLoop.endMs;
    void playerStore.setAbLoop(positionMs, currentEnd, true);
  }

  function handleSetPointB() {
    const currentStart = playerStore.abLoop.startMs;
    void playerStore.setAbLoop(currentStart, positionMs, true);
  }

  function handleClearLoop() {
    void playerStore.clearAbLoop();
  }

  // Sleep Timer
  const sleepOptions = [
    { label: 'Off', minutes: null },
    { label: '15m', minutes: 15 },
    { label: '30m', minutes: 30 },
    { label: '45m', minutes: 45 },
    { label: '60m', minutes: 60 },
  ] as const;

  function handleSelectSleep(minutes: number | null) {
    void playerStore.setSleepTimer(minutes);
  }

  function formatSleepRemaining(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = sec % 60;
    return `${m}:${s < 10 ? '0' : ''}${s}`;
  }
</script>

<div class="now-playing-container">
  <!-- Barra superior con botón volver, firma, accesos rápidos y controles de ventana -->
  <header class="now-playing-nav" data-tauri-drag-region>
    <NeuButton variant="default" size="sm" onclick={onClose} ariaLabel="Volver a la biblioteca">
      <Icon name="arrow-left" size={16} />
      <span>Volver a Biblioteca</span>
    </NeuButton>

    <div class="brand-signature" data-tauri-drag-region>
      <StarIndicator active={isPlaying} size={18} />
      <span class="signature-text" data-tauri-drag-region>Ahora suena</span>
    </div>

    <!-- Pestañas para alternar entre Disco/Visualizador y Letras -->
    <div class="view-mode-tabs">
      <button
        type="button"
        class="tab-choice-btn"
        class:is-active={activeTab === 'disc'}
        onclick={() => (activeTab = 'disc')}
      >
        <Icon name="sliders" size={14} />
        <span>Disco y Espectro</span>
      </button>
      <button
        type="button"
        class="tab-choice-btn"
        class:is-active={activeTab === 'lyrics'}
        onclick={() => (activeTab = 'lyrics')}
      >
        <Icon name="music" size={14} />
        <span>Letras (.LRC)</span>
      </button>
    </div>

    <div class="nav-right-actions">
      <!-- Acceso al Drawer de Cola -->
      <NeuIconButton
        size="sm"
        ariaLabel="Cola de reproducción"
        active={isQueueOpen}
        onclick={onToggleQueue}
      >
        <Icon name="queue" size={16} />
      </NeuIconButton>

      {#if track}
        {#if onEditTrack}
          <NeuIconButton
            size="sm"
            ariaLabel="Editar información de la pista"
            onclick={() => onEditTrack?.(track.id)}
          >
            <Icon name="sliders" size={16} />
          </NeuIconButton>
        {/if}

        <NeuIconButton
          size="sm"
          ariaLabel={track.favorite ? 'Quitar de favoritos' : 'Añadir a favoritos'}
          active={track.favorite}
          onclick={() => onToggleFavorite?.(track.id)}
        >
          <Icon name={track.favorite ? 'heart-fill' : 'heart'} size={16} />
        </NeuIconButton>
      {/if}

      <NeuIconButton size="sm" ariaLabel="Ajustes de CX Player" onclick={onOpenSettings}>
        <Icon name="gear" size={16} />
      </NeuIconButton>

      <WindowControls />
    </div>
  </header>

  <!-- Área principal de reproducción -->
  <main class="now-playing-main">
    <!-- Columna izquierda: Disco / Visualizador O Panel de Letras -->
    <div class="visual-column">
      {#if activeTab === 'disc'}
        <div class="disc-section">
          <div class="disc-wrapper">
            <!-- Envoltura con animación de respiración y flotación suave -->
            <div class="disc-breathing-wrap" class:is-playing={isPlaying}>
              <!-- Halo radial violeta exclusivo para canciones de MauCX (§0.1) -->
              {#if isMauCx && maucxHalo}
                <div class="maucx-halo" aria-hidden="true"></div>
              {/if}

              <!-- Disco de vinilo circular neumórfico con relieve raised y rebote dinámico -->
              <div
                class="vinyl-disc"
                class:is-playing={isPlaying}
                style="--kick-scale: {kickScale};"
              >
                <!-- Anillo de progreso exterior SVG -->
                <svg class="disc-progress-ring" viewBox="0 0 280 280" aria-hidden="true">
                  <circle class="ring-track" cx="140" cy="140" r={discRadius} stroke-width="4" />
                  <circle
                    class="ring-indicator"
                    cx="140"
                    cy="140"
                    r={discRadius}
                    stroke-width="5"
                    stroke-dasharray={discCircumference}
                    stroke-dashoffset={ringDashOffset}
                  />
                </svg>

                <!-- Aros concéntricos segmentados de telemetría (visible únicamente en retro-jp) -->
                <svg class="retro-telemetry-ring" viewBox="0 0 280 280" aria-hidden="true">
                  <circle class="tele-ticks" cx="140" cy="140" r="126" stroke-width="2" />
                  <circle
                    class="tele-arc-amber"
                    class:is-orbiting={isPlaying}
                    cx="140"
                    cy="140"
                    r="118"
                    stroke-width="4"
                  />
                  <circle class="tele-arc-coral" cx="140" cy="140" r="118" stroke-width="4" />
                  <circle class="tele-arc-champagne" cx="140" cy="140" r="111" stroke-width="2" />
                  <line class="tele-crosshair" x1="140" y1="6" x2="140" y2="18" />
                  <line class="tele-crosshair" x1="140" y1="262" x2="140" y2="274" />
                  <line class="tele-crosshair" x1="6" y1="140" x2="18" y2="140" />
                  <line class="tele-crosshair" x1="262" y1="140" x2="274" y2="140" />
                </svg>

                <!-- Marco wireframe con marcas técnicas y sello radial afilado (visible únicamente en bw) -->
                <svg class="bw-wireframe-frame" viewBox="0 0 280 280" aria-hidden="true">
                  <rect class="bw-frame-outline" x="10" y="10" width="260" height="260" />
                  <circle class="bw-frame-reticle" cx="140" cy="140" r="109" />
                  <polygon
                    class="bw-wireframe-seal"
                    class:is-orbiting={isPlaying}
                    points={bwSealPoints}
                  />
                  <!-- Esquinas de registro técnico -->
                  <path class="bw-corner-mark" d="M 4 20 L 4 4 L 20 4" />
                  <path class="bw-corner-mark" d="M 260 4 L 276 4 L 276 20" />
                  <path class="bw-corner-mark" d="M 4 260 L 4 276 L 20 276" />
                  <path class="bw-corner-mark" d="M 260 276 L 276 276 L 276 260" />
                  <!-- Retícula cardinal -->
                  <line class="bw-crosshair" x1="140" y1="2" x2="140" y2="18" />
                  <line class="bw-crosshair" x1="140" y1="262" x2="140" y2="278" />
                  <line class="bw-crosshair" x1="2" y1="140" x2="18" y2="140" />
                  <line class="bw-crosshair" x1="262" y1="140" x2="278" y2="140" />
                </svg>

                {#if artworkSrc}
                  <!-- Portada del álbum recortada en círculo dentro del anillo de progreso -->
                  <img class="vinyl-cover" src={artworkSrc} alt="Portada de la pista" />
                {:else}
                  <!-- Ranuras y textura de vinilo -->
                  <div class="vinyl-groove groove-outer"></div>
                  <div class="vinyl-groove groove-mid"></div>
                  <div class="vinyl-groove groove-inner"></div>

                  <!-- Centro del disco con la estrella CX -->
                  <div class="vinyl-center-label">
                    <div class="center-core">
                      <StarIndicator active={isPlaying} size={42} />
                    </div>
                  </div>
                {/if}
              </div>
            </div>
          </div>

          <!-- Visualizador espectral FFT en tiempo real (64 bandas, WP14) -->
          {#if visualizerMode === 'off' && onToggleVisualizer}
            <button
              type="button"
              class="viz-off-pill"
              onclick={onToggleVisualizer}
              aria-label="Activar visualizador espectral"
              title="Clic para activar visualizador espectral"
            >
              <Icon name="sliders" size={13} />
              <span>Activar visualizador</span>
            </button>
          {:else}
            <VisualizerCanvas mode={visualizerMode} {isPlaying} ontoggle={onToggleVisualizer} />
          {/if}
        </div>
      {:else}
        <!-- Panel de letras sincronizadas y editor -->
        <div class="lyrics-view-wrap">
          <LyricsPanel
            trackId={track?.id ?? null}
            lyrics={playerStore.lyrics}
            {positionMs}
            {isPlaying}
            onSeek={(targetMs) => {
              onScrub?.(false, targetMs);
              onSeek?.(targetMs);
            }}
            onSaveLyrics={async (syncedLrc, plainText) => {
              if (track?.id) {
                await playerStore.saveLyrics(track.id, syncedLrc, plainText);
              }
            }}
          />
        </div>
      {/if}
    </div>

    <!-- Columna derecha: Metadatos, enlaces, Waveform Seekbar y controles hero -->
    <div class="track-info-section">
      <div class="metadata-block">
        <h1 class="track-hero-title">{track?.title ?? 'Sin pista seleccionada'}</h1>
        <div class="track-hero-artist-row">
          <span class="track-hero-artist">{track?.artist ?? 'Elige una canción'}</span>
          {#if isLoading}
            <span class="loading-badge" title="Descargando pista de la nube">
              <Icon name="refresh" size={11} class="spin-icon" />
              <span>Descargando audio…</span>
            </span>
          {:else if isMauCx}
            <span class="maucx-creator-badge">
              <Icon name="star" size={12} />
              <span>Pista oficial de MauCX</span>
            </span>
          {/if}
        </div>

        <p class="track-hero-sub">
          <span>{track?.album ?? 'Álbum'}</span>
          <span class="dot-sep">•</span>
          <span>{track?.year ?? '2025'}</span>
          <span class="dot-sep">•</span>
          <span>{track?.genre ?? 'Música'}</span>
        </p>

        <!-- Cápsulas técnicas de telemetría/codec (visibles únicamente en retro-jp) -->
        <div class="telemetry-codec-row" aria-label="Telemetría de audio">
          <span class="tele-capsule tele-capsule-cream">{codecLabel ?? 'AUDIO'}</span>
          <span class="tele-capsule tele-capsule-champagne">
            {sampleRateLabel ?? (track?.year ? String(track.year) : 'HI-RES')}
          </span>
          <span class="tele-capsule tele-capsule-amber">
            {bitrateLabel ?? progressPctText}
          </span>
          {#if bitrateLabel}
            <span class="tele-capsule tele-capsule-outline">{progressPctText}</span>
          {/if}
        </div>
      </div>

      <!-- Links reales a plataformas externas (§5 Metadatos y WP10) - Colapsable -->
      <section class="platform-links-block collapsible-panel" class:is-expanded={linksExpanded}>
        <button
          type="button"
          class="collapsible-header"
          aria-expanded={linksExpanded}
          aria-controls="now-playing-links-panel"
          onclick={() => (linksExpanded = !linksExpanded)}
        >
          <span class="collapsible-title links-title">Enlaces y perfiles</span>
          <span class="collapsible-header-meta">
            {#if !linksExpanded}
              <span class="collapsible-badge" class:is-active={activeLinks.length > 0}>
                {linksCountLabel}
              </span>
            {/if}
            <span class="collapsible-chevron" class:is-rotated={linksExpanded} aria-hidden="true">
              <Icon name="chevron-down" size={14} />
            </span>
          </span>
        </button>

        <div
          id="now-playing-links-panel"
          class="collapsible-body"
          class:is-open={linksExpanded}
          aria-hidden={!linksExpanded}
        >
          <div class="collapsible-inner">
            <div class="collapsible-content">
              {#if activeLinks.length > 0}
                <div class="links-grid">
                  {#each activeLinks as link}
                    <button
                      type="button"
                      class="link-chip"
                      title="Abrir {link.url}"
                      onclick={() => handleOpenLink(link.url)}
                    >
                      <Icon name={resolvePlatformIcon(link.platform, link.url)} size={14} />
                      <span class="platform-name">
                        {formatPlatformName(link.platform, link.url)}
                      </span>
                      <span class="platform-handle">{formatHandle(link.url)}</span>
                    </button>
                  {/each}
                </div>
              {:else}
                <div class="no-links-notice">
                  <span>Sin enlaces externos registrados para esta pista</span>
                </div>
              {/if}
            </div>
          </div>
        </div>
      </section>

      <!-- Controles adicionales: Bucle A-B y Sleep Timer - Colapsable -->
      <section class="advanced-playback-tools collapsible-panel" class:is-expanded={toolsExpanded}>
        <button
          type="button"
          class="collapsible-header"
          aria-expanded={toolsExpanded}
          aria-controls="now-playing-tools-panel"
          onclick={() => (toolsExpanded = !toolsExpanded)}
        >
          <span class="collapsible-title tools-title">Bucle A–B / Sleep Timer</span>
          <span class="collapsible-header-meta">
            {#if !toolsExpanded}
              {#if toolsSummaryParts.length > 0}
                <span class="collapsible-badge is-active mono-tabular">
                  {toolsSummaryParts.join(' · ')}
                </span>
              {:else}
                <span class="collapsible-badge">Inactivo</span>
              {/if}
            {/if}
            <span class="collapsible-chevron" class:is-rotated={toolsExpanded} aria-hidden="true">
              <Icon name="chevron-down" size={14} />
            </span>
          </span>
        </button>

        <div
          id="now-playing-tools-panel"
          class="collapsible-body"
          class:is-open={toolsExpanded}
          aria-hidden={!toolsExpanded}
        >
          <div class="collapsible-inner">
            <div class="collapsible-content tools-content-row">
              <!-- Bucle A-B -->
              <div class="tool-group">
                <span class="tool-label">Bucle A–B:</span>
                <div class="ab-tool-buttons">
                  <button
                    type="button"
                    class="ab-tool-btn"
                    class:is-active={playerStore.abLoop.startMs !== null}
                    onclick={handleSetPointA}
                    title={playerStore.abLoop.startMs !== null
                      ? `Punto A: ${formatDuration(playerStore.abLoop.startMs)}`
                      : 'Fijar punto A'}
                  >
                    Punto A
                  </button>
                  <button
                    type="button"
                    class="ab-tool-btn"
                    class:is-active={playerStore.abLoop.endMs !== null}
                    onclick={handleSetPointB}
                    title={playerStore.abLoop.endMs !== null
                      ? `Punto B: ${formatDuration(playerStore.abLoop.endMs)}`
                      : 'Fijar punto B'}
                  >
                    Punto B
                  </button>
                  {#if playerStore.abLoop.startMs !== null || playerStore.abLoop.endMs !== null}
                    <button
                      type="button"
                      class="ab-tool-btn is-clear"
                      onclick={handleClearLoop}
                      title="Limpiar bucle"
                    >
                      Limpiar
                    </button>
                  {/if}
                </div>
              </div>

              <!-- Sleep Timer -->
              <div class="tool-group">
                <span class="tool-label">Sleep Timer:</span>
                <div class="sleep-pills">
                  {#each sleepOptions as opt}
                    {@const isOptActive =
                      (opt.minutes === null && playerStore.sleepTimerRemainingSec === null) ||
                      (opt.minutes !== null &&
                        playerStore.sleepTimerRemainingSec !== null &&
                        Math.ceil(playerStore.sleepTimerRemainingSec / 60) <= opt.minutes &&
                        Math.ceil(playerStore.sleepTimerRemainingSec / 60) > opt.minutes - 15)}
                    <button
                      type="button"
                      class="sleep-pill-btn"
                      class:is-active={isOptActive}
                      onclick={() => handleSelectSleep(opt.minutes)}
                    >
                      {opt.label}
                    </button>
                  {/each}
                  {#if playerStore.sleepTimerRemainingSec !== null}
                    <span class="sleep-active-time mono-tabular">
                      ({formatSleepRemaining(playerStore.sleepTimerRemainingSec)})
                    </span>
                  {/if}
                </div>
              </div>
            </div>
          </div>
        </div>
      </section>

      <!-- Controles de reproducción principales con WaveformSeekbar -->
      <div class="playback-controls-block">
        <!-- Barra de búsqueda con forma de onda Waveform y tiempos tabulares mono -->
        <div class="hero-timeline">
          <span class="hero-time mono-tabular">{formatDuration(positionMs)}</span>
          <div class="hero-slider-wrap">
            <WaveformSeekbar
              waveform={playerStore.waveform}
              {positionMs}
              {durationMs}
              abLoop={playerStore.abLoop}
              ariaLabel="Posición de reproducción"
              onSeek={(targetMs) => {
                onScrub?.(false, targetMs);
                onSeek?.(targetMs);
              }}
              onScrub={(active, scrubPos) => {
                onScrub?.(active, scrubPos);
              }}
            />
          </div>
          <span class="hero-time mono-tabular">{formatDuration(durationMs)}</span>
        </div>

        <!-- Botones de transporte -->
        <div class="hero-transport">
          <NeuIconButton
            size="md"
            ariaLabel="Modo de repetición: {repeat}"
            active={repeat !== 'off'}
            onclick={onToggleRepeat}
          >
            {#if repeat === 'one'}
              <Icon name="repeat-one" size={18} />
            {:else}
              <Icon name="repeat" size={18} />
            {/if}
          </NeuIconButton>

          <NeuIconButton size="md" ariaLabel="Pista anterior" onclick={onPrev}>
            <Icon name="skip-back" size={20} />
          </NeuIconButton>

          <PlayButton
            size={68}
            playing={isPlaying}
            loading={isLoading}
            progress={progressRatio}
            onclick={onTogglePlay}
          />

          <NeuIconButton size="md" ariaLabel="Pista siguiente" onclick={onNext}>
            <Icon name="skip-forward" size={20} />
          </NeuIconButton>

          <NeuIconButton
            size="md"
            ariaLabel="Reproducción aleatoria"
            active={shuffle}
            onclick={onToggleShuffle}
          >
            <Icon name="shuffle" size={18} />
          </NeuIconButton>
        </div>

        <!-- Control de volumen hero -->
        <div
          class="hero-volume-row"
          use:wheelVolume={{ value: volume, onChange: (v) => onVolumeChange?.(v) }}
        >
          <span class="volume-icon-slot">
            <Icon name={volume === 0 ? 'volume-x' : 'volume'} size={18} />
          </span>
          <div class="hero-volume-slider">
            <NeuSlider
              value={volume}
              min={0}
              max={100}
              step={1}
              ariaLabel="Volumen"
              onchange={(v) => onVolumeChange?.(v)}
            />
          </div>
          <span class="volume-num mono-tabular">{volume}%</span>
        </div>
      </div>
    </div>
  </main>
</div>

<style>
  .now-playing-container {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    background-color: var(--surface);
    box-sizing: border-box;
    overflow-y: auto;
    overflow-x: hidden;
  }

  .now-playing-nav {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--divider);
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .brand-signature {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .signature-text {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    letter-spacing: 0.04em;
    color: var(--text-primary);
    text-transform: uppercase;
    white-space: nowrap;
  }

  .view-mode-tabs {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    padding: 3px;
    border-radius: var(--radius-control);
    flex-shrink: 0;
  }

  .tab-choice-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-sm);
    display: flex;
    align-items: center;
    gap: var(--space-1);
    white-space: nowrap;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .tab-choice-btn:hover {
    color: var(--text-primary);
  }

  .tab-choice-btn.is-active {
    background-color: var(--surface);
    color: var(--dyn-accent);
    font-weight: var(--fw-bold);
    box-shadow: var(--neu-raised-sm);
  }

  .tab-choice-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .nav-right-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  @media (max-width: 1080px) {
    :global([data-style='bw']) .signature-text {
      letter-spacing: 0.08em;
    }

    :global([data-style='bw']) .tab-choice-btn {
      letter-spacing: 0.04em;
      padding: var(--space-1) var(--space-2);
    }
  }

  /* Main layout */
  .now-playing-main {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-7);
    padding: var(--space-6) var(--space-6);
    max-width: 1080px;
    margin: 0 auto;
    width: 100%;
    box-sizing: border-box;
  }

  .visual-column {
    display: flex;
    flex-direction: column;
    align-items: center;
    flex: 1;
    max-width: 440px;
  }

  .lyrics-view-wrap {
    width: 100%;
    min-height: 380px;
  }

  /* Disc section */
  .disc-section {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-5);
    flex-shrink: 0;
    width: 100%;
  }

  .viz-off-pill {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-control);
    border: 1px solid var(--divider);
    outline: none;
    background-color: var(--surface);
    color: var(--text-muted);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  .viz-off-pill:hover {
    color: var(--text-primary);
    background-color: var(--surface-row-hover);
  }

  .viz-off-pill:focus-visible {
    box-shadow: var(--glow-active);
  }

  .disc-wrapper {
    position: relative;
    width: 280px;
    height: 280px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  /* Halo radial exclusivo cuando artist === 'MauCX' y settings.maucxHalo === true */
  .maucx-halo {
    position: absolute;
    inset: -38px;
    border-radius: var(--radius-round);
    background: radial-gradient(
      circle,
      var(--brand-halo) 0%,
      var(--brand-void) 65%,
      transparent 75%
    );
    filter: blur(24px);
    pointer-events: none;
    z-index: 0;
    animation: halo-pulse 3.6s ease-in-out infinite alternate;
  }

  @keyframes halo-pulse {
    0% {
      opacity: 0.7;
      transform: scale(0.96);
    }
    100% {
      opacity: 1;
      transform: scale(1.06);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .maucx-halo,
    .disc-breathing-wrap,
    .vinyl-disc,
    :global(.spin-icon) {
      animation: none !important;
      transform: none !important;
    }

    .collapsible-body,
    .collapsible-chevron {
      transition: none !important;
    }
  }

  /* Envoltura de respiración y flotación orgánica */
  .disc-breathing-wrap {
    position: relative;
    width: 280px;
    height: 280px;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: transform var(--dur-slow) var(--ease-out);
    will-change: transform;
  }

  .disc-breathing-wrap.is-playing {
    animation: disc-breathe 4.8s ease-in-out infinite;
  }

  @keyframes disc-breathe {
    0% {
      transform: translateY(0px) scale(1) rotate(0deg);
    }
    30% {
      transform: translateY(-3.5px) scale(1.012) rotate(0.35deg);
    }
    68% {
      transform: translateY(1.5px) scale(0.992) rotate(-0.3deg);
    }
    100% {
      transform: translateY(0px) scale(1) rotate(0deg);
    }
  }

  /* Vinilo con relieve raised y rebote dinámico al kick */
  .vinyl-disc {
    position: relative;
    width: 270px;
    height: 270px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1;
    box-sizing: border-box;
    transform: scale(var(--kick-scale, 1));
    transition: transform 0.07s cubic-bezier(0.2, 0.9, 0.3, 1.25);
    will-change: transform;
  }

  .vinyl-cover {
    position: absolute;
    inset: 12px;
    width: calc(100% - 24px);
    height: calc(100% - 24px);
    border-radius: var(--radius-round);
    object-fit: cover;
    z-index: 1;
    pointer-events: none;
  }

  .disc-progress-ring {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
    pointer-events: none;
    z-index: 3;
  }

  .ring-track {
    fill: none;
    stroke: var(--divider);
  }

  .ring-indicator {
    fill: none;
    stroke: var(--dyn-accent);
    stroke-linecap: round;
    transition: stroke-dashoffset var(--dur-normal) var(--ease-out);
  }

  /* Ranuras concéntricas de vinilo */
  .vinyl-groove {
    position: absolute;
    border-radius: var(--radius-round);
    border: 1px dashed var(--divider);
    pointer-events: none;
  }

  .groove-outer {
    width: 220px;
    height: 220px;
    opacity: 0.7;
  }

  .groove-mid {
    width: 170px;
    height: 170px;
    opacity: 0.5;
  }

  .groove-inner {
    width: 120px;
    height: 120px;
    opacity: 0.4;
  }

  .vinyl-center-label {
    position: relative;
    width: 84px;
    height: 84px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 2;
  }

  .center-core {
    display: flex;
    align-items: center;
    justify-content: center;
  }

  /* Track info section */
  .track-info-section {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-4);
    min-width: 320px;
  }

  .metadata-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .track-hero-title {
    font-size: var(--fs-2xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
    line-height: 1.2;
  }

  .track-hero-artist-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .track-hero-artist {
    font-size: var(--fs-lg);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
  }

  .loading-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
  }

  .loading-badge :global(.spin-icon) {
    animation: spin 1s linear infinite;
  }

  @keyframes spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .maucx-creator-badge {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-accent);
    background-color: var(--brand-magenta-subtle);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
  }

  .track-hero-sub {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-sm);
    color: var(--text-muted);
    margin: 0;
  }

  .dot-sep {
    opacity: 0.5;
  }

  /* Collapsible panels (Enlaces y perfiles + Bucle A-B / Sleep Timer) */
  .platform-links-block,
  .advanced-playback-tools {
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    overflow: hidden;
  }

  .collapsible-header {
    width: 100%;
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    text-align: left;
    color: var(--text-secondary);
    border-radius: var(--radius-control);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .collapsible-header:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  .collapsible-header:focus-visible {
    box-shadow: var(--glow-active);
  }

  .collapsible-title,
  .links-title {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .collapsible-header:hover .collapsible-title {
    color: var(--text-primary);
  }

  .collapsible-header-meta {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .collapsible-badge {
    font-size: 11px;
    font-weight: var(--fw-medium);
    color: var(--text-muted);
    background-color: var(--surface-row-hover);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    line-height: 1.3;
  }

  .collapsible-badge.is-active {
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    font-weight: var(--fw-bold);
  }

  .collapsible-chevron {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    transition:
      transform var(--dur-normal) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .collapsible-chevron.is-rotated {
    transform: rotate(180deg);
    color: var(--dyn-accent);
  }

  .collapsible-body {
    display: grid;
    grid-template-rows: 0fr;
    opacity: 0;
    visibility: hidden;
    transition:
      grid-template-rows var(--dur-normal) var(--ease-out),
      opacity var(--dur-fast) var(--ease-out),
      visibility 0ms linear var(--dur-normal);
  }

  .collapsible-body.is-open {
    grid-template-rows: 1fr;
    opacity: 1;
    visibility: visible;
    transition:
      grid-template-rows var(--dur-normal) var(--ease-out),
      opacity var(--dur-normal) var(--ease-out),
      visibility 0ms linear 0ms;
  }

  .collapsible-inner {
    overflow: hidden;
    min-height: 0;
  }

  .collapsible-content {
    padding: 0 var(--space-3) var(--space-3);
  }

  .tools-content-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
    padding-top: var(--space-1);
  }

  .links-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
    width: 100%;
    min-width: 0;
    padding-top: var(--space-1);
  }

  .no-links-notice {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    font-style: italic;
    padding: var(--space-1) 0;
  }

  .link-chip {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    font-size: var(--fs-xs);
    transition: background-color var(--dur-fast) var(--ease-out);
    text-align: left;
    min-width: 0;
    max-width: 100%;
    box-sizing: border-box;
    overflow: hidden;
  }

  .link-chip:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  .link-chip:focus-visible {
    box-shadow: var(--glow-active);
  }

  .platform-name {
    font-weight: var(--fw-bold);
    flex-shrink: 0;
  }

  .platform-handle {
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    flex: 1;
  }

  /* Herramientas de bucle A-B y Sleep Timer */
  .tool-group {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .tool-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-muted);
  }

  .ab-tool-buttons {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .ab-tool-btn {
    font-family: var(--font-sans);
    font-size: 11px;
    font-weight: var(--fw-medium);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    border: none;
    outline: none;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    cursor: pointer;
    color: var(--text-secondary);
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .ab-tool-btn:hover {
    color: var(--text-primary);
  }

  .ab-tool-btn.is-active {
    color: var(--brand-magenta-soft);
    font-weight: var(--fw-bold);
    background-color: var(--brand-magenta-subtle);
  }

  .ab-tool-btn.is-clear {
    color: var(--status-danger);
  }

  .ab-tool-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .sleep-pills {
    display: flex;
    align-items: center;
    gap: 3px;
  }

  .sleep-pill-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    font-family: var(--font-sans);
    font-size: 11px;
    color: var(--text-muted);
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .sleep-pill-btn:hover {
    color: var(--text-primary);
  }

  .sleep-pill-btn.is-active {
    background-color: var(--surface);
    color: var(--brand-magenta-soft);
    font-weight: var(--fw-bold);
    box-shadow: var(--neu-raised-sm);
  }

  .sleep-active-time {
    font-family: var(--font-mono);
    font-size: 10px;
    color: var(--brand-magenta-soft);
    margin-left: 2px;
  }

  /* Playback controls block */
  .playback-controls-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .hero-timeline {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .hero-slider-wrap {
    flex: 1;
    min-width: 0;
  }

  .hero-time {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
    min-width: 40px;
    text-align: center;
  }

  .hero-transport {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-5);
  }

  .hero-volume-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    max-width: 280px;
    margin: 0 auto;
    width: 100%;
  }

  .volume-icon-slot {
    color: var(--text-muted);
    display: flex;
    align-items: center;
  }

  .hero-volume-slider {
    flex: 1;
  }

  .volume-num {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
    min-width: 34px;
    text-align: right;
  }

  :global([data-contrast='high']) .now-playing-nav {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .vinyl-disc {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .platform-links-block {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .advanced-playback-tools {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .view-mode-tabs {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .viz-off-pill {
    border-color: var(--border-contrast);
  }

  /* Elementos exclusivos de telemetría Retro JP y marco wireframe B&W (ocultos en neumorphic) */
  .retro-telemetry-ring,
  .bw-wireframe-frame,
  .telemetry-codec-row {
    display: none;
  }

  @keyframes retro-orbit {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  /* Retro JP: módulo de telemetría retro-espacial, aros segmentados y cápsulas técnicas */
  :global([data-style='retro-jp']) .now-playing-nav {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .signature-text {
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .viz-off-pill {
    background-color: var(--surface-elevated);
    border-color: var(--divider);
    font-family: var(--font-mono);
    font-size: 11px;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .viz-off-pill:hover {
    border-color: var(--brand-magenta);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .view-mode-tabs {
    background-color: var(--surface);
    box-shadow: none;
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-control);
    padding: 3px;
    gap: 3px;
  }

  :global([data-style='retro-jp']) .tab-choice-btn {
    border-radius: var(--radius-control);
    font-family: var(--font-display);
    font-size: 14px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.05em;
    text-transform: uppercase;
    border: 1px solid transparent;
  }

  :global([data-style='retro-jp']) .tab-choice-btn:hover:not(.is-active) {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .tab-choice-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
    box-shadow: none;
  }

  :global([data-style='retro-jp']) .tab-choice-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .maucx-halo {
    inset: -18px;
    background: none;
    filter: none;
    border: 2px dashed var(--brand-magenta);
    box-shadow: inset 0 0 0 6px var(--brand-magenta-subtle);
  }

  :global([data-style='retro-jp']) .vinyl-disc {
    background-color: var(--surface-elevated);
    box-shadow: none;
    border: 2px solid var(--text-secondary);
  }

  :global([data-style='retro-jp']) .disc-progress-ring .ring-track {
    stroke: var(--divider);
    stroke-dasharray: 3 5;
  }

  :global([data-style='retro-jp']) .disc-progress-ring .ring-indicator {
    stroke: var(--dyn-accent);
    stroke-linecap: butt;
    stroke-width: 6;
  }

  :global([data-style='retro-jp']) .retro-telemetry-ring {
    display: block;
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    z-index: 2;
  }

  :global([data-style='retro-jp']) .tele-ticks {
    fill: none;
    stroke: var(--divider);
    stroke-dasharray: 2 7;
  }

  :global([data-style='retro-jp']) .tele-arc-amber {
    fill: none;
    stroke: var(--retro-amber);
    stroke-dasharray: 94 46 66 42 112 56;
    stroke-linecap: butt;
    transform-origin: 140px 140px;
  }

  :global([data-style='retro-jp']) .tele-arc-amber.is-orbiting {
    animation: retro-orbit 26s linear infinite;
  }

  :global([data-style='retro-jp']) .tele-arc-coral {
    fill: none;
    stroke: var(--retro-coral);
    stroke-dasharray: 34 710;
    stroke-dashoffset: -170;
    stroke-linecap: butt;
  }

  :global([data-style='retro-jp']) .tele-arc-champagne {
    fill: none;
    stroke: var(--retro-champagne);
    stroke-dasharray: 64 20 120 26;
    stroke-linecap: butt;
  }

  :global([data-style='retro-jp']) .tele-crosshair {
    stroke: var(--text-secondary);
    stroke-width: 1.5;
  }

  :global([data-style='retro-jp']) .vinyl-cover {
    inset: 30px;
    width: calc(100% - 60px);
    height: calc(100% - 60px);
    border: 2px solid var(--surface-contrast);
    box-sizing: border-box;
  }

  :global([data-style='retro-jp']) .vinyl-groove {
    border-color: var(--retro-champagne);
  }

  :global([data-style='retro-jp']) .vinyl-center-label {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
    border: 2px solid var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .lyrics-view-wrap {
    background-color: var(--surface-elevated);
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-panel);
    padding: var(--space-2);
    box-sizing: border-box;
  }

  :global([data-style='retro-jp']) .lyrics-view-wrap :global(.lyrics-panel-heading) {
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.05em;
  }

  :global([data-style='retro-jp']) .lyrics-view-wrap :global(.lyric-line-btn) {
    font-family: var(--font-display);
    font-size: 19px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.02em;
  }

  :global([data-style='retro-jp']) .lyrics-view-wrap :global(.lyric-line-btn.is-active) {
    font-size: 23px;
  }

  :global([data-style='retro-jp']) .lyrics-view-wrap :global(.plain-lyrics-content) {
    font-family: var(--font-display);
    font-size: 18px;
    letter-spacing: 0.02em;
  }

  :global([data-style='retro-jp']) .track-hero-title {
    font-family: var(--font-display);
    font-size: 40px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.02em;
    line-height: 1.08;
  }

  :global([data-style='retro-jp']) .track-hero-artist {
    font-family: var(--font-display);
    font-size: 22px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.03em;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .loading-badge,
  :global([data-style='retro-jp']) .maucx-creator-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--brand-magenta);
    border-radius: var(--radius-control);
    font-family: var(--font-mono);
    letter-spacing: 0.05em;
    text-transform: uppercase;
    padding: 3px 10px;
  }

  :global([data-style='retro-jp']) .track-hero-sub {
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  :global([data-style='retro-jp']) .track-hero-sub .dot-sep {
    display: none;
  }

  :global([data-style='retro-jp']) .track-hero-sub span:not(.dot-sep) {
    background-color: var(--surface-elevated);
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    padding: 2px 10px;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .telemetry-codec-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  :global([data-style='retro-jp']) .tele-capsule {
    display: inline-flex;
    align-items: center;
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    padding: 3px 10px;
    border-radius: var(--radius-control);
    line-height: 1.2;
  }

  :global([data-style='retro-jp']) .tele-capsule-cream {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .tele-capsule-champagne {
    background-color: var(--retro-champagne);
    color: var(--brand-ink);
    border: 1px solid var(--divider);
  }

  :global([data-style='retro-jp']) .tele-capsule-amber {
    background-color: var(--retro-amber);
    color: var(--brand-ink);
    border: 1px solid var(--divider);
  }

  :global([data-style='retro-jp']) .tele-capsule-outline {
    background-color: var(--surface-elevated);
    color: var(--text-primary);
    border: 1px solid var(--text-secondary);
  }

  :global([data-style='retro-jp']) .platform-links-block {
    background-color: var(--surface-elevated);
    box-shadow: none;
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .collapsible-header {
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .collapsible-title,
  :global([data-style='retro-jp']) .links-title {
    font-family: var(--font-display);
    font-size: 15px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.06em;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  :global([data-style='retro-jp']) .collapsible-title::before,
  :global([data-style='retro-jp']) .links-title::before {
    content: '';
    display: inline-block;
    width: 6px;
    height: 6px;
    border-radius: 1px;
    background-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .collapsible-badge {
    font-family: var(--font-mono);
    font-size: 10px;
    letter-spacing: 0.04em;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    border: 1px solid var(--divider);
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .collapsible-badge.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .collapsible-chevron {
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .collapsible-chevron.is-rotated {
    color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .no-links-notice {
    font-family: var(--font-mono);
    font-style: normal;
  }

  :global([data-style='retro-jp']) .link-chip {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    padding: 5px var(--space-2);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .link-chip:hover {
    background-color: var(--surface-row-hover);
    border-color: var(--brand-magenta);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .advanced-playback-tools {
    background-color: var(--surface-elevated);
    box-shadow: none;
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .tool-label {
    font-family: var(--font-display);
    font-size: 14px;
    font-weight: var(--fw-regular);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .ab-tool-btn,
  :global([data-style='retro-jp']) .sleep-pill-btn {
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
    padding: 3px 9px;
    color: var(--text-secondary);
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .ab-tool-btn:hover:not(.is-active),
  :global([data-style='retro-jp']) .sleep-pill-btn:hover:not(.is-active) {
    border-color: var(--text-secondary);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .ab-tool-btn.is-active,
  :global([data-style='retro-jp']) .sleep-pill-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
    box-shadow: none;
  }

  :global([data-style='retro-jp']) .ab-tool-btn.is-clear {
    color: var(--status-danger);
    border-color: var(--status-danger);
  }

  :global([data-style='retro-jp']) .ab-tool-btn:focus-visible,
  :global([data-style='retro-jp']) .sleep-pill-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .hero-time,
  :global([data-style='retro-jp']) .volume-num {
    background-color: var(--surface-elevated);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 2px 6px;
    color: var(--text-primary);
    font-weight: var(--fw-bold);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .now-playing-nav {
    border-bottom: 2px solid var(--border-contrast);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .vinyl-disc,
  :global([data-style='retro-jp'][data-contrast='high']) .platform-links-block,
  :global([data-style='retro-jp'][data-contrast='high']) .advanced-playback-tools,
  :global([data-style='retro-jp'][data-contrast='high']) .view-mode-tabs,
  :global([data-style='retro-jp'][data-contrast='high']) .lyrics-view-wrap {
    border: 2px solid var(--border-contrast);
  }

  @media (prefers-reduced-motion: reduce) {
    :global([data-style='retro-jp']) .tele-arc-amber.is-orbiting {
      animation: none !important;
      transform: none !important;
    }
  }

  /* B&W: marco wireframe con marcas técnicas, tipografía bold editorial, cápsulas 0px e inversión binaria */
  :global([data-style='bw']) .now-playing-nav {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .signature-text {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  :global([data-style='bw']) .signature-text::before {
    content: '>>';
    color: var(--text-muted);
  }

  :global([data-style='bw']) .signature-text::after {
    content: '';
    display: inline-block;
    width: 6px;
    height: 6px;
    border: 1px solid var(--text-muted);
    transform: rotate(45deg);
    flex-shrink: 0;
  }

  :global([data-style='bw']) .viz-off-pill {
    background-color: var(--surface);
    border-color: var(--divider);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-secondary);
    transition: none;
  }

  :global([data-style='bw']) .viz-off-pill:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .view-mode-tabs {
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 2px;
    gap: 2px;
  }

  :global([data-style='bw']) .tab-choice-btn {
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    border: 1px solid transparent;
    color: var(--text-secondary);
    transition: none;
  }

  :global([data-style='bw']) .tab-choice-btn:hover:not(.is-active),
  :global([data-style='bw']) .tab-choice-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .tab-choice-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .maucx-halo {
    inset: -14px;
    border-radius: var(--radius-sm);
    background: none;
    filter: none;
    border: 1px dashed var(--border-contrast);
  }

  :global([data-style='bw']) .vinyl-disc {
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='bw']) .disc-progress-ring .ring-track {
    stroke: var(--divider);
    stroke-width: 1;
    stroke-dasharray: 2 5;
  }

  :global([data-style='bw']) .disc-progress-ring .ring-indicator {
    stroke: var(--brand-magenta);
    stroke-linecap: butt;
    stroke-width: 3;
  }

  :global([data-style='bw']) .bw-wireframe-frame {
    display: block;
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    z-index: 2;
  }

  :global([data-style='bw']) .bw-frame-outline {
    fill: none;
    stroke: var(--divider);
    stroke-width: 1;
  }

  :global([data-style='bw']) .bw-frame-reticle {
    fill: none;
    stroke: var(--divider);
    stroke-width: 1;
    stroke-dasharray: 3 5;
  }

  :global([data-style='bw']) .bw-wireframe-seal {
    fill: none;
    stroke: var(--text-secondary);
    stroke-width: 1;
    stroke-linejoin: miter;
    transform-origin: 140px 140px;
  }

  :global([data-style='bw']) .bw-wireframe-seal.is-orbiting {
    animation: retro-orbit 34s linear infinite;
  }

  :global([data-style='bw']) .bw-corner-mark {
    fill: none;
    stroke: var(--border-contrast);
    stroke-width: 2;
    stroke-linecap: square;
  }

  :global([data-style='bw']) .bw-crosshair {
    stroke: var(--border-contrast);
    stroke-width: 1.25;
  }

  :global([data-style='bw']) .vinyl-cover {
    inset: 34px;
    width: calc(100% - 68px);
    height: calc(100% - 68px);
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-contrast);
    box-sizing: border-box;
    z-index: 3;
  }

  :global([data-style='bw']) .vinyl-groove {
    border-style: solid;
    border-color: var(--divider);
  }

  :global([data-style='bw']) .vinyl-center-label {
    border-radius: var(--radius-sm);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='bw']) .lyrics-view-wrap {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: var(--space-2);
    box-sizing: border-box;
  }

  :global([data-style='bw']) .track-hero-title {
    font-family: var(--font-display);
    font-size: 36px;
    font-weight: var(--fw-bold);
    letter-spacing: -0.04em;
    line-height: 1.05;
    text-transform: uppercase;
  }

  :global([data-style='bw']) .track-hero-artist {
    font-family: var(--font-mono);
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  :global([data-style='bw']) .track-hero-artist::before {
    content: '';
    display: inline-block;
    width: 6px;
    height: 6px;
    background-color: var(--text-muted);
    transform: rotate(45deg);
    flex-shrink: 0;
  }

  :global([data-style='bw']) .loading-badge,
  :global([data-style='bw']) .maucx-creator-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--surface-contrast);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    padding: 2px 8px;
  }

  :global([data-style='bw']) .track-hero-sub {
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  :global([data-style='bw']) .track-hero-sub .dot-sep {
    display: none;
  }

  :global([data-style='bw']) .track-hero-sub span:not(.dot-sep) {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 2px 8px;
    font-family: var(--font-mono);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .telemetry-codec-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  :global([data-style='bw']) .tele-capsule {
    display: inline-flex;
    align-items: center;
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    padding: 3px 9px;
    border-radius: var(--radius-sm);
    line-height: 1.2;
  }

  :global([data-style='bw']) .tele-capsule-cream {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--surface-contrast);
  }

  :global([data-style='bw']) .tele-capsule-champagne {
    background-color: var(--surface);
    color: var(--text-primary);
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='bw']) .tele-capsule-amber {
    background-color: var(--surface-elevated);
    color: var(--text-primary);
    border: 1px solid var(--divider);
  }

  :global([data-style='bw']) .tele-capsule-outline {
    background-color: var(--surface);
    color: var(--text-secondary);
    border: 1px dashed var(--divider);
  }

  :global([data-style='bw']) .platform-links-block,
  :global([data-style='bw']) .advanced-playback-tools {
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .collapsible-header {
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .collapsible-header:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .collapsible-title,
  :global([data-style='bw']) .links-title {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.12em;
    color: var(--text-primary);
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  :global([data-style='bw']) .collapsible-title::before,
  :global([data-style='bw']) .links-title::before {
    content: '>>';
    font-family: var(--font-mono);
    color: var(--text-muted);
  }

  :global([data-style='bw']) .collapsible-header:hover .collapsible-title,
  :global([data-style='bw']) .collapsible-header:hover .collapsible-title::before,
  :global([data-style='bw']) .collapsible-header:hover .collapsible-chevron {
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .collapsible-badge {
    font-family: var(--font-mono);
    font-size: 10px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    border: 1px solid var(--divider);
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .collapsible-badge.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .collapsible-header:hover .collapsible-badge {
    background-color: var(--surface);
    color: var(--text-primary);
    border-color: var(--surface);
  }

  :global([data-style='bw']) .collapsible-chevron {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .collapsible-chevron.is-rotated {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .no-links-notice {
    font-family: var(--font-mono);
    font-style: normal;
  }

  :global([data-style='bw']) .link-chip {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    padding: 5px var(--space-2);
    color: var(--text-primary);
    transition: none;
  }

  :global([data-style='bw']) .link-chip:hover {
    background-color: var(--surface-contrast);
    border-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .link-chip:hover .platform-handle {
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .tool-label {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .ab-tool-btn,
  :global([data-style='bw']) .sleep-pill-btn {
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    padding: 3px 9px;
    color: var(--text-secondary);
    transition: none;
  }

  :global([data-style='bw']) .ab-tool-btn:hover:not(.is-active),
  :global([data-style='bw']) .sleep-pill-btn:hover:not(.is-active),
  :global([data-style='bw']) .ab-tool-btn.is-active,
  :global([data-style='bw']) .sleep-pill-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .ab-tool-btn.is-clear {
    color: var(--text-primary);
    border: 1px dashed var(--border-contrast);
  }

  :global([data-style='bw']) .ab-tool-btn.is-clear:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-style: solid;
  }

  :global([data-style='bw']) .sleep-active-time {
    color: var(--text-primary);
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .ab-tool-btn:focus-visible,
  :global([data-style='bw']) .sleep-pill-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .hero-time,
  :global([data-style='bw']) .volume-num {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 2px 6px;
    color: var(--text-primary);
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .volume-icon-slot {
    color: var(--text-primary);
  }

  :global([data-style='bw'][data-contrast='high']) .now-playing-nav {
    border-bottom: 2px solid var(--border-contrast);
  }

  :global([data-style='bw'][data-contrast='high']) .vinyl-disc,
  :global([data-style='bw'][data-contrast='high']) .platform-links-block,
  :global([data-style='bw'][data-contrast='high']) .advanced-playback-tools,
  :global([data-style='bw'][data-contrast='high']) .view-mode-tabs,
  :global([data-style='bw'][data-contrast='high']) .lyrics-view-wrap {
    border: 2px solid var(--border-contrast);
  }

  @media (prefers-reduced-motion: reduce) {
    :global([data-style='bw']) .bw-wireframe-seal.is-orbiting {
      animation: none !important;
      transform: none !important;
    }
  }
</style>
