<script lang="ts">
  import type { RepeatMode, TrackRow } from '../ipc/types';
  import { formatDuration } from '../mock/data';
  import { coverSrc } from '../ipc';
  import { wheelVolume } from '../actions/wheel-volume';
  import { playerStore } from '../stores';
  import PlayButton from './PlayButton.svelte';
  import NeuIconButton from './NeuIconButton.svelte';
  import NeuSlider from './NeuSlider.svelte';
  import WaveformSeekbar from './WaveformSeekbar.svelte';
  import Icon from './Icon.svelte';
  import StarIndicator from './StarIndicator.svelte';
  import EqPanel from './EqPanel.svelte';
  import AudioPathPanel from './AudioPathPanel.svelte';
  import BookmarksPopover from './BookmarksPopover.svelte';

  interface Props {
    track: TrackRow | null;
    isPlaying?: boolean;
    isLoading?: boolean;
    positionMs?: number;
    volume?: number; // 0..100
    repeat?: RepeatMode;
    shuffle?: boolean;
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
    onOpenNowPlaying?: () => void;
    onOpenMiniPlayer?: () => void;
  }

  let {
    track,
    isPlaying = false,
    isLoading = false,
    positionMs = 0,
    volume = 80,
    repeat = 'off',
    shuffle = false,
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
    onOpenNowPlaying,
    onOpenMiniPlayer,
  }: Props = $props();

  const durationMs = $derived(
    (track && track.id === playerStore.currentTrack?.id ? playerStore.durationMs : null) ??
      track?.durationMs ??
      0,
  );
  const progressRatio = $derived(
    durationMs > 0 ? Math.max(0, Math.min(1, positionMs / durationMs)) : 0,
  );
  const artworkSrc = $derived(coverSrc(track?.artworkPath));
  const isOnlineTrack = $derived(Boolean(track && track.id <= 0));
  const currentTimeText = $derived(formatDuration(positionMs));
  const totalDurationText = $derived(durationMs > 0 ? formatDuration(durationMs) : '--:--');

  let previousVolume = $state(80);
  let isSleepMenuOpen = $state(false);

  // WP46: acceso rápido al EQ, indicador de velocidad y ruta de audio
  let isEqOpen = $state(false);
  let isAudioPathOpen = $state(false);
  let eqQuickWrap = $state<HTMLElement | null>(null);
  const eqActive = $derived(playerStore.eq.enabled);
  const playbackSpeed = $derived(playerStore.dsp.speed);
  const speedActive = $derived(Math.abs(playbackSpeed - 1) > 0.001);
  const speedText = $derived(`${Number(playbackSpeed.toFixed(2))}×`);

  function toggleEqPopover() {
    isEqOpen = !isEqOpen;
    if (isEqOpen) {
      isAudioPathOpen = false;
      isSleepMenuOpen = false;
    }
  }

  function toggleAudioPathPopover() {
    isAudioPathOpen = !isAudioPathOpen;
    if (isAudioPathOpen) {
      isEqOpen = false;
      isSleepMenuOpen = false;
    }
  }

  // WP50: marcadores
  let isBookmarksOpen = $state(false);

  function toggleBookmarksPopover() {
    isBookmarksOpen = !isBookmarksOpen;
    if (isBookmarksOpen) {
      isEqOpen = false;
      isAudioPathOpen = false;
      isSleepMenuOpen = false;
    }
  }

  function resetPlaybackSpeed() {
    void playerStore.setDsp({ speed: 1 });
  }

  function handleWindowKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape' && isEqOpen) isEqOpen = false;
  }

  function handleWindowPointerDown(e: PointerEvent) {
    if (!isEqOpen || !eqQuickWrap) return;
    if (e.target instanceof Node && !eqQuickWrap.contains(e.target)) isEqOpen = false;
  }

  function toggleMute() {
    if (volume > 0) {
      previousVolume = volume;
      onVolumeChange?.(0);
    } else {
      onVolumeChange?.(previousVolume || 80);
    }
  }

  // Controles de Bucle A-B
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

  // Opciones de Sleep Timer
  const sleepOptions = [
    { label: 'Off', minutes: null },
    { label: '15m', minutes: 15 },
    { label: '30m', minutes: 30 },
    { label: '45m', minutes: 45 },
    { label: '60m', minutes: 60 },
  ] as const;

  function handleSelectSleep(minutes: number | null) {
    void playerStore.setSleepTimer(minutes);
    isSleepMenuOpen = false;
  }

  function formatSleepRemaining(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = sec % 60;
    return `${m}:${s < 10 ? '0' : ''}${s}`;
  }
</script>

<svelte:window onkeydown={handleWindowKeyDown} onpointerdown={handleWindowPointerDown} />

<footer class="playerbar-shell" aria-label="Reproductor de audio">
  <!-- Izquierda: Portada raised + Info del track + Favorito -->
  <div class="playerbar-left">
    <button
      type="button"
      class="cover-art-container"
      onclick={onOpenNowPlaying}
      aria-label="Abrir vista Ahora suena"
    >
      <div class="cover-art-inner">
        {#if artworkSrc}
          <img class="cover-art-img" src={artworkSrc} alt="" draggable="false" decoding="async" />
        {:else if track?.artist === 'MauCX'}
          <StarIndicator active={isPlaying} size={22} />
        {:else}
          <Icon name="music" size={20} />
        {/if}
      </div>
    </button>

    <div class="track-meta">
      <div class="track-title-row">
        <span class="track-title" title={track?.title ?? 'Sin reproducción'}>
          {track?.title ?? 'Sin reproducción'}
        </span>
        {#if isLoading}
          <span class="loading-pill" title="Descargando audio de la nube">
            <Icon name="refresh" size={10} class="spin-icon" />
            <span>Cargando…</span>
          </span>
        {:else if track?.artist === 'MauCX'}
          <span class="maucx-pill" title="Pista de MauCX">MauCX</span>
        {/if}
      </div>
      <div class="track-artist-row">
        <span
          class="track-artist"
          title={track ? track.artist?.trim() || 'Sin artista' : 'Elige una pista'}
        >
          {track ? track.artist?.trim() || 'Sin artista' : 'Elige una pista'}
        </span>
        {#if track?.album}
          <span class="track-separator">·</span>
          <span class="track-album" title={track.album}>{track.album}</span>
        {/if}
      </div>
    </div>

    {#if track && !isOnlineTrack}
      <button
        type="button"
        class="fav-toggle-btn"
        class:is-active={track.favorite}
        onclick={() => onToggleFavorite?.(track.id)}
        aria-label={track.favorite ? 'Quitar de favoritos' : 'Añadir a favoritos'}
      >
        <Icon name={track.favorite ? 'heart-fill' : 'heart'} size={18} />
      </button>
    {/if}
  </div>

  <!-- Centro: Controles + Barra de progreso con Waveform y tiempos -->
  <div class="playerbar-center">
    <!-- Fila de botones de control + Controles de Bucle A-B compactos -->
    <div class="transport-controls-row">
      <!-- Controles Bucle A-B compactos -->
      <div class="ab-loop-controls">
        <button
          type="button"
          class="ab-btn"
          class:is-set={playerStore.abLoop.startMs !== null}
          onclick={handleSetPointA}
          title={playerStore.abLoop.startMs !== null
            ? `Punto A: ${formatDuration(playerStore.abLoop.startMs)} (clic para redefinir)`
            : 'Fijar punto A de bucle'}
          aria-label="Fijar punto A"
        >
          A
        </button>
        <button
          type="button"
          class="ab-btn"
          class:is-set={playerStore.abLoop.endMs !== null}
          onclick={handleSetPointB}
          title={playerStore.abLoop.endMs !== null
            ? `Punto B: ${formatDuration(playerStore.abLoop.endMs)} (clic para redefinir)`
            : 'Fijar punto B de bucle'}
          aria-label="Fijar punto B"
        >
          B
        </button>
        {#if playerStore.abLoop.startMs !== null || playerStore.abLoop.endMs !== null}
          <button
            type="button"
            class="ab-clear-btn"
            onclick={handleClearLoop}
            title="Limpiar bucle A-B"
            aria-label="Limpiar bucle A-B"
          >
            <Icon name="close" size={12} />
          </button>
        {/if}
      </div>

      <!-- Botones principales de transporte -->
      <div class="transport-main-btns">
        <NeuIconButton size="sm" ariaLabel="Pista anterior" onclick={onPrev}>
          <Icon name="skip-back" size={16} />
        </NeuIconButton>

        <PlayButton
          size={44}
          playing={isPlaying}
          loading={isLoading}
          progress={progressRatio}
          onclick={onTogglePlay}
        />

        <NeuIconButton size="sm" ariaLabel="Pista siguiente" onclick={onNext}>
          <Icon name="skip-forward" size={16} />
        </NeuIconButton>
      </div>

      <!-- Sleep Timer compacto -->
      <div class="sleep-timer-compact-wrap">
        <button
          type="button"
          class="sleep-toggle-btn"
          class:is-active={playerStore.sleepTimerRemainingSec !== null}
          onclick={() => (isSleepMenuOpen = !isSleepMenuOpen)}
          title="Temporizador de apagado (Sleep Timer)"
          aria-label="Temporizador de apagado"
        >
          <Icon name="moon" size={14} />
          {#if playerStore.sleepTimerRemainingSec !== null}
            <span class="sleep-badge mono-tabular">
              {formatSleepRemaining(playerStore.sleepTimerRemainingSec)}
            </span>
          {/if}
        </button>

        {#if isSleepMenuOpen}
          <div class="sleep-dropdown-menu">
            <span class="sleep-menu-title">Temporizador</span>
            {#each sleepOptions as opt}
              <button
                type="button"
                class="sleep-option-btn"
                onclick={() => handleSelectSleep(opt.minutes)}
              >
                {opt.label}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <!-- WP46: EQ (acceso rápido), velocidad y ruta de audio -->
      <div class="audio-quick-controls">
        <div class="audio-quick-wrap" bind:this={eqQuickWrap}>
          <button
            type="button"
            class="sleep-toggle-btn quick-audio-btn"
            class:is-active={eqActive}
            onclick={toggleEqPopover}
            aria-expanded={isEqOpen}
            aria-label={eqActive ? 'Ecualizador activado' : 'Ecualizador desactivado'}
            title={eqActive ? 'Ecualizador activado' : 'Ecualizador desactivado'}
          >
            <Icon name="sliders" size={14} />
            <span class="quick-audio-label">EQ{eqActive ? ' ON' : ''}</span>
          </button>
          {#if isEqOpen}
            <div class="eq-quick-popover" role="dialog" aria-label="Ecualizador">
              <EqPanel compact />
            </div>
          {/if}
        </div>

        {#if speedActive}
          <button
            type="button"
            class="sleep-toggle-btn quick-audio-btn is-active speed-pill"
            onclick={resetPlaybackSpeed}
            title="Velocidad {speedText}: clic para volver a 1×"
            aria-label="Velocidad de reproducción {speedText}. Clic para restablecer a 1×"
          >
            <span class="speed-text">{speedText}</span>
          </button>
        {/if}

        {#if !isOnlineTrack}
          <div class="audio-quick-wrap">
            <button
              type="button"
              class="sleep-toggle-btn quick-audio-btn"
              class:is-active={isAudioPathOpen}
              onclick={toggleAudioPathPopover}
              aria-expanded={isAudioPathOpen}
              title="Ruta de audio"
              aria-label="Ruta de audio"
            >
              <Icon name="disc" size={14} />
            </button>
            <AudioPathPanel open={isAudioPathOpen} onClose={() => (isAudioPathOpen = false)} />
          </div>

          <!-- WP50: marcadores de la pista actual (solo pistas locales en SQLite) -->
          <div class="audio-quick-wrap">
            <button
              type="button"
              class="sleep-toggle-btn quick-audio-btn"
              class:is-active={isBookmarksOpen}
              onclick={toggleBookmarksPopover}
              aria-expanded={isBookmarksOpen}
              title="Marcadores"
              aria-label="Marcadores de la pista"
            >
              <Icon name="tag" size={14} />
            </button>
            <BookmarksPopover
              open={isBookmarksOpen}
              {track}
              {positionMs}
              onSeek={(targetMs) => onSeek?.(targetMs)}
              onClose={() => (isBookmarksOpen = false)}
            />
          </div>
        {/if}
      </div>
    </div>

    <!-- Fila de barra de búsqueda con Waveform y tiempos tabulares mono -->
    <div class="timeline-row">
      <span class="time-label mono-tabular">{currentTimeText}</span>

      <div class="slider-wrapper">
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

      <span class="time-label mono-tabular">{totalDurationText}</span>
    </div>
  </div>

  <!-- Derecha: Modos (Repeat, Shuffle), Volumen y Vistas -->
  <div class="playerbar-right">
    <div class="mode-toggles">
      <!-- Repetición (cicla off -> all -> one -> off) -->
      <NeuIconButton
        size="sm"
        ariaLabel="Modo de repetición: {repeat}"
        active={repeat !== 'off'}
        onclick={onToggleRepeat}
      >
        {#if repeat === 'one'}
          <Icon name="repeat-one" size={16} />
        {:else}
          <Icon name="repeat" size={16} />
        {/if}
      </NeuIconButton>

      <!-- Shuffle -->
      <NeuIconButton
        size="sm"
        ariaLabel="Reproducción aleatoria"
        active={shuffle}
        onclick={onToggleShuffle}
      >
        <Icon name="shuffle" size={16} />
      </NeuIconButton>
    </div>

    <!-- Control de volumen -->
    <!-- La rueda del ratón sobre el control sube/baja el volumen (Shift: ajuste fino) -->
    <div
      class="volume-control"
      use:wheelVolume={{ value: volume, onChange: (v) => onVolumeChange?.(v) }}
    >
      <button
        type="button"
        class="vol-icon-btn"
        onclick={toggleMute}
        aria-label={volume === 0 ? 'Activar sonido' : 'Silenciar'}
      >
        <Icon name={volume === 0 ? 'volume-x' : 'volume'} size={18} />
      </button>

      <div class="volume-slider">
        <NeuSlider
          value={volume}
          min={0}
          max={100}
          step={1}
          ariaLabel="Control de volumen"
          onchange={(val) => onVolumeChange?.(val)}
        />
      </div>
    </div>

    <!-- Acceso rápido a Cola, Mini-player y Ahora suena -->
    <div class="aux-views">
      <NeuIconButton
        size="sm"
        ariaLabel="Cola de reproducción"
        active={isQueueOpen}
        onclick={onToggleQueue}
      >
        <Icon name="queue" size={16} />
      </NeuIconButton>

      <NeuIconButton size="sm" ariaLabel="Mini-player" onclick={onOpenMiniPlayer}>
        <Icon name="miniplayer" size={16} />
      </NeuIconButton>

      <NeuIconButton size="sm" ariaLabel="Pantalla completa Ahora suena" onclick={onOpenNowPlaying}>
        <Icon name="expand" size={16} />
      </NeuIconButton>
    </div>
  </div>
</footer>

<style>
  .playerbar-shell {
    min-height: 120px;
    padding: var(--space-3) var(--space-4);
    background-color: var(--surface);
    border-top: 1px solid var(--divider);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    box-sizing: border-box;
    flex-shrink: 0;
    user-select: none;
    z-index: var(--z-playerbar);
  }

  /* Left column */
  .playerbar-left {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex: 0 1 250px;
    min-width: 180px;
  }

  .cover-art-container {
    width: 48px;
    height: 48px;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    border: none;
    outline: none;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    transition: transform var(--dur-fast) var(--ease-out);
    color: var(--text-secondary);
  }

  .cover-art-container:hover {
    transform: scale(1.04);
    color: var(--brand-magenta);
  }

  .cover-art-container:focus-visible {
    box-shadow: var(--glow-active);
  }

  .cover-art-inner {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    overflow: hidden;
  }

  .cover-art-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .track-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .track-title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .track-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .loading-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 10px;
    font-weight: var(--fw-bold);
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
    letter-spacing: 0.03em;
  }

  .loading-pill :global(.spin-icon) {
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

  .maucx-pill {
    font-size: 10px;
    font-weight: var(--fw-bold);
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
    letter-spacing: 0.05em;
  }

  .track-artist-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track-artist {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track-separator {
    color: var(--text-muted);
  }

  .track-album {
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fav-toggle-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    color: var(--text-muted);
    padding: var(--space-1);
    border-radius: var(--radius-round);
    display: flex;
    align-items: center;
    justify-content: center;
    transition:
      color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .fav-toggle-btn:hover {
    color: var(--brand-magenta);
    transform: scale(1.15);
  }

  .fav-toggle-btn.is-active {
    color: var(--brand-magenta);
  }

  .fav-toggle-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Center column */
  .playerbar-center {
    flex: 1 1 320px;
    min-width: 0;
    max-width: 620px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
  }

  .transport-controls-row {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    width: 100%;
    max-width: 480px;
    flex-wrap: nowrap;
  }

  .transport-main-btns {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  /* Bucle A-B */
  .ab-loop-controls {
    display: flex;
    align-items: center;
    gap: 3px;
  }

  .ab-btn {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    border: 1px solid transparent;
    outline: none;
    cursor: pointer;
    color: var(--text-muted);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .ab-btn:hover {
    color: var(--text-primary);
  }

  .ab-btn.is-set {
    color: var(--brand-magenta-soft);
    border-color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
  }

  .ab-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .ab-clear-btn {
    width: 18px;
    height: 18px;
    border-radius: var(--radius-round);
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    color: var(--status-danger);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
  }

  /* Sleep timer */
  .sleep-timer-compact-wrap {
    position: relative;
    display: flex;
    align-items: center;
  }

  .sleep-toggle-btn {
    display: flex;
    align-items: center;
    gap: 4px;
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    color: var(--text-muted);
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    font-size: 11px;
    transition: color var(--dur-fast) var(--ease-out);
  }

  .sleep-toggle-btn:hover {
    color: var(--text-primary);
  }

  .sleep-toggle-btn.is-active {
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
  }

  .sleep-badge {
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: var(--fw-bold);
  }

  /* WP46: controles rápidos de audio (EQ, velocidad, ruta) */
  .audio-quick-controls {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  .audio-quick-wrap {
    position: relative;
    display: flex;
    align-items: center;
  }

  .quick-audio-label,
  .speed-text {
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: var(--fw-bold);
    font-variant-numeric: tabular-nums;
  }

  .eq-quick-popover {
    position: absolute;
    bottom: calc(100% + 8px);
    right: 0;
    width: 300px;
    max-width: calc(100vw - 32px);
    box-sizing: border-box;
    padding: var(--space-3);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-control);
    z-index: 60;
  }

  :global([data-contrast='high']) .eq-quick-popover {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .eq-quick-popover {
    background-color: var(--surface-elevated);
    border-radius: var(--radius-panel);
  }

  :global([data-style='bw']) .eq-quick-popover {
    border-radius: 0;
    border: var(--control-border);
    border-color: var(--border-contrast);
  }

  .sleep-dropdown-menu {
    position: absolute;
    bottom: calc(100% + 8px);
    right: 0;
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-control);
    padding: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: 3px;
    z-index: 50;
    min-width: 90px;
  }

  .sleep-menu-title {
    font-size: 10px;
    font-weight: var(--fw-bold);
    color: var(--text-muted);
    padding: 2px 6px;
    text-transform: uppercase;
  }

  .sleep-option-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    text-align: left;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .sleep-option-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  /* Timeline */
  .timeline-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .slider-wrapper {
    flex: 1;
    min-width: 0;
  }

  .mono-tabular {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
    min-width: 34px;
    text-align: center;
  }

  /* Right column: ancho automático para que jamás invada la barra de progreso central */
  .playerbar-right {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: auto;
    justify-content: flex-end;
    flex-shrink: 0;
  }

  .mode-toggles {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .volume-control {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .vol-icon-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    color: var(--text-secondary);
    padding: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: color var(--dur-fast) var(--ease-out);
  }

  .vol-icon-btn:hover {
    color: var(--text-primary);
  }

  .vol-icon-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .volume-slider {
    width: 76px;
  }

  .aux-views {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    border-left: 1px solid var(--divider);
    padding-left: var(--space-3);
  }

  @media (prefers-reduced-motion: reduce) {
    .loading-pill :global(.spin-icon) {
      animation: none !important;
    }
  }

  :global([data-contrast='high']) .playerbar-shell {
    border-top: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .cover-art-container {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .aux-views {
    border-left: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .sleep-dropdown-menu {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: consola/rack inferior nítido, portada geométrica y tiempos mono destacados */
  :global([data-style='retro-jp']) .playerbar-shell {
    background-color: var(--surface-elevated);
    border-top: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .cover-art-container {
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    border: 1.5px solid var(--text-secondary);
    box-shadow: var(--neu-raised-sm);
    transition:
      transform var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .cover-art-container:hover {
    transform: translate(-1px, -1px);
    border-color: var(--brand-magenta);
    color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .cover-art-container:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .loading-pill,
  :global([data-style='retro-jp']) .maucx-pill {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    border-radius: var(--radius-control);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--brand-magenta);
    padding: 1px 7px;
  }

  :global([data-style='retro-jp']) .track-title {
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.03em;
    line-height: 1.15;
  }

  :global([data-style='retro-jp']) .track-artist {
    font-family: var(--font-display);
    font-size: 14px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.03em;
  }

  :global([data-style='retro-jp']) .fav-toggle-btn {
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
  }

  :global([data-style='retro-jp']) .fav-toggle-btn:hover {
    background-color: var(--surface);
    border-color: var(--divider);
    transform: none;
  }

  :global([data-style='retro-jp']) .ab-btn {
    background-color: var(--surface);
    box-shadow: none;
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .ab-btn:hover:not(.is-set) {
    border-color: var(--text-secondary);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .ab-btn.is-set {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .ab-btn:focus-visible,
  :global([data-style='retro-jp']) .ab-clear-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .sleep-toggle-btn {
    background-color: var(--surface);
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-control);
    color: var(--text-secondary);
    padding: 3px 8px;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .sleep-toggle-btn:hover:not(.is-active) {
    border-color: var(--text-secondary);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .sleep-toggle-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .sleep-toggle-btn:focus-visible,
  :global([data-style='retro-jp']) .sleep-option-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .sleep-dropdown-menu {
    background-color: var(--surface-elevated);
    border: 1.5px solid var(--text-secondary);
    border-radius: var(--radius-sm);
    box-shadow: var(--neu-raised);
  }

  :global([data-style='retro-jp']) .sleep-menu-title {
    font-family: var(--font-display);
    font-size: 13px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.06em;
    color: var(--text-secondary);
    border-bottom: 1px solid var(--divider);
    padding-bottom: 4px;
    margin-bottom: 2px;
  }

  :global([data-style='retro-jp']) .sleep-option-btn {
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
  }

  :global([data-style='retro-jp']) .sleep-option-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='retro-jp']) .time-label {
    color: var(--text-primary);
    font-weight: var(--fw-bold);
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 2px 6px;
    min-width: 42px;
    letter-spacing: 0.02em;
  }

  :global([data-style='retro-jp']) .aux-views {
    border-left: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .playerbar-shell {
    border-top: 2px solid var(--border-contrast);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .cover-art-container {
    border: 2px solid var(--border-contrast);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .aux-views {
    border-left: 2px solid var(--border-contrast);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .sleep-dropdown-menu {
    border: 2px solid var(--border-contrast);
  }

  /* B&W: consola monocroma de rejilla 1px, portada 0px y tiempos mono preservando holgura vertical */
  :global([data-style='bw']) .playerbar-shell {
    background-color: var(--surface);
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .cover-art-container {
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    border: 1px solid var(--border-contrast);
    box-shadow: none;
    color: var(--text-primary);
    transition: none;
  }

  :global([data-style='bw']) .cover-art-container:hover {
    transform: none;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .cover-art-container:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .loading-pill,
  :global([data-style='bw']) .maucx-pill {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.08em;
    border-radius: var(--radius-sm);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--surface-contrast);
    padding: 1px 6px;
  }

  :global([data-style='bw']) .track-title {
    font-family: var(--font-display);
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    letter-spacing: -0.01em;
    text-transform: uppercase;
  }

  :global([data-style='bw']) .track-artist {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .track-album {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  :global([data-style='bw']) .fav-toggle-btn {
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    transition: none;
  }

  :global([data-style='bw']) .fav-toggle-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    transform: none;
  }

  :global([data-style='bw']) .fav-toggle-btn.is-active {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .fav-toggle-btn.is-active:hover {
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .fav-toggle-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .ab-btn {
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    transition: none;
  }

  :global([data-style='bw']) .ab-btn:hover:not(.is-set),
  :global([data-style='bw']) .ab-btn.is-set {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .ab-clear-btn {
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .ab-clear-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .ab-btn:focus-visible,
  :global([data-style='bw']) .ab-clear-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .sleep-toggle-btn {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    padding: 3px 8px;
    transition: none;
  }

  :global([data-style='bw']) .sleep-toggle-btn:hover:not(.is-active),
  :global([data-style='bw']) .sleep-toggle-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .sleep-toggle-btn:focus-visible,
  :global([data-style='bw']) .sleep-option-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .sleep-dropdown-menu {
    background-color: var(--surface);
    border: 1px solid var(--border-contrast);
    border-radius: var(--radius-sm);
    box-shadow: none;
  }

  :global([data-style='bw']) .sleep-menu-title {
    font-family: var(--font-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    color: var(--text-primary);
    border-bottom: 1px solid var(--divider);
    padding-bottom: 4px;
    margin-bottom: 2px;
  }

  :global([data-style='bw']) .sleep-option-btn {
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    transition: none;
  }

  :global([data-style='bw']) .sleep-option-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .time-label {
    color: var(--text-primary);
    font-weight: var(--fw-bold);
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 2px 6px;
    min-width: 44px;
    letter-spacing: 0.04em;
  }

  :global([data-style='bw']) .vol-icon-btn {
    color: var(--text-primary);
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    padding: 2px;
    transition: none;
  }

  :global([data-style='bw']) .vol-icon-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .aux-views {
    border-left: 1px solid var(--divider);
  }

  :global([data-style='bw'][data-contrast='high']) .playerbar-shell {
    border-top: 2px solid var(--border-contrast);
  }

  :global([data-style='bw'][data-contrast='high']) .cover-art-container {
    border: 2px solid var(--border-contrast);
  }

  :global([data-style='bw'][data-contrast='high']) .aux-views {
    border-left: 2px solid var(--border-contrast);
  }

  :global([data-style='bw'][data-contrast='high']) .sleep-dropdown-menu {
    border: 2px solid var(--border-contrast);
  }
</style>
