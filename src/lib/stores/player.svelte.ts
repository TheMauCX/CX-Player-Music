/**
 * Store reactivo del reproductor de audio (Svelte 5 runes).
 */

import {
  DEFAULT_DSP_CONFIG,
  DEFAULT_EQ_STATE,
  eqDeletePreset,
  eqImportAutoeq,
  eqListPresets,
  eqSavePreset,
  listenAudioPath,
  listenPlayerError,
  listenPlayerPosition,
  listenPlayerState,
  playerGetAudioPath,
  playerListDevices,
  playerNext,
  playerPlayTracks,
  playerPrev,
  playerSeek,
  playerSetAbLoop,
  playerSetDevice,
  playerSetDsp,
  playerSetEq,
  playerSetSleepTimer,
  playerSetVolume,
  playerStop,
  playerToggle,
  queueGet,
  settingsGet,
  trackGet,
  trackGetLyrics,
  trackGetWaveform,
  trackSaveLyrics,
  trackSetEqPreset,
} from '../ipc';
import type {
  AbLoop,
  AudioDeviceInfo,
  AudioPathInfo,
  DspConfig,
  EqPreset,
  EqPresetInput,
  EqState,
  LyricsData,
  PlayerErrorEvent,
  PlayerPositionEvent,
  PlayerStateEvent,
  PlayerStatus,
  TrackDetail,
} from '../ipc';
import { settingsStore } from './settings.svelte';

/**
 * Paso de la interpolación de posición mientras suena. Antes se actualizaba en cada fotograma
 * (60 Hz) aunque la mayoría no movía ningún píxel. 1/4096 de la duración es menos de un píxel
 * físico incluso en una barra de progreso de 4096 px, así que el dibujo es idéntico; se acota a
 * [16, 100] ms para que el texto de segundos cambie con un retraso imperceptible.
 */
export function interpolationStepMs(durationMs: number | null | undefined): number {
  if (!durationMs || durationMs <= 0) return 16;
  return Math.min(100, Math.max(16, durationMs / 4096));
}

export class PlayerStore {
  status = $state<PlayerStatus>('stopped');
  currentTrackId = $state<number | null>(null);
  durationMs = $state<number | null>(null);
  positionMs = $state<number>(0);
  displayPositionMs = $state<number>(0);
  volume = $state<number>(1.0);
  currentTrack = $state<TrackDetail | null>(null);
  lastError = $state<PlayerErrorEvent | null>(null);
  isScrubbing = $state<boolean>(false);
  abLoop = $state<AbLoop>({ startMs: null, endMs: null, active: false });
  sleepTimerRemainingSec = $state<number | null>(null);
  waveform = $state<number[] | null>(null);
  lyrics = $state<LyricsData | null>(null);
  audioDevices = $state<AudioDeviceInfo[]>([]);

  /** v3 (WP44): ecualizador, DSP y ruta de audio (el backend persiste EQ y DSP en `Settings`). */
  eq = $state<EqState>({ ...DEFAULT_EQ_STATE, bands: [] });
  dsp = $state<DspConfig>({ ...DEFAULT_DSP_CONFIG });
  eqPresets = $state<EqPreset[]>([]);
  audioPath = $state<AudioPathInfo | null>(null);

  private unlistenAudioPath: (() => void) | null = null;
  private unlistenState: (() => void) | null = null;
  private unlistenPos: (() => void) | null = null;
  private unlistenErr: (() => void) | null = null;
  private sleepTimerInterval: ReturnType<typeof setInterval> | null = null;
  private initialized = false;

  private interpTimer: ReturnType<typeof setTimeout> | null = null;
  /** Vistas que necesitan la posición a ritmo de fotograma (p. ej. karaoke por palabra). */
  private smoothRequests = 0;
  private lastPosTimestamp = 0;
  private lastAnchorPos = 0;
  private isWindowVisible = true;
  private visibilityHandler: (() => void) | null = null;

  get isPlaying(): boolean {
    return this.status === 'playing';
  }

  get isPaused(): boolean {
    return this.status === 'paused';
  }

  get isStopped(): boolean {
    return this.status === 'stopped';
  }

  get isLoading(): boolean {
    return this.status === 'loading';
  }

  get progress(): number {
    if (!this.durationMs || this.durationMs <= 0) return 0;
    return Math.min(1, Math.max(0, this.displayPositionMs / this.durationMs));
  }

  private startInterpolation(): void {
    if (this.interpTimer !== null) return;
    if (typeof window === 'undefined') return;
    if (this.status !== 'playing' || !this.isWindowVisible) return;

    this.lastPosTimestamp = typeof performance !== 'undefined' ? performance.now() : Date.now();
    this.lastAnchorPos = this.positionMs;

    const tick = () => {
      if (this.status !== 'playing' || !this.isWindowVisible) {
        this.interpTimer = null;
        return;
      }

      if (!this.isScrubbing) {
        const now = typeof performance !== 'undefined' ? performance.now() : Date.now();
        const elapsed = now - this.lastPosTimestamp;
        const dur = this.durationMs ?? Infinity;
        const estimated = Math.min(dur, Math.max(0, this.lastAnchorPos + elapsed));
        this.displayPositionMs = estimated;
      }

      this.interpTimer = setTimeout(tick, this.currentStepMs());
    };

    this.interpTimer = setTimeout(tick, this.currentStepMs());
  }

  private currentStepMs(): number {
    return this.smoothRequests > 0 ? 16 : interpolationStepMs(this.durationMs);
  }

  /**
   * Pide actualizar la posición a ritmo de fotograma (16 ms) mientras la vista la necesite, como
   * el relleno por palabra del karaoke. Devuelve la función que libera la petición.
   */
  requestSmoothPosition(): () => void {
    this.smoothRequests += 1;
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.smoothRequests = Math.max(0, this.smoothRequests - 1);
    };
  }

  private stopInterpolation(): void {
    if (this.interpTimer !== null) {
      clearTimeout(this.interpTimer);
      this.interpTimer = null;
    }
  }

  setScrubbing(active: boolean, scrubPosMs?: number): void {
    this.isScrubbing = active;
    if (scrubPosMs !== undefined) {
      this.displayPositionMs = scrubPosMs;
    }
    if (!active) {
      this.lastAnchorPos = this.displayPositionMs;
      this.lastPosTimestamp = typeof performance !== 'undefined' ? performance.now() : Date.now();
    }
  }

  async init(): Promise<void> {
    if (this.initialized) return;
    this.initialized = true;

    if (typeof document !== 'undefined') {
      this.isWindowVisible = !document.hidden;
      this.visibilityHandler = () => {
        this.isWindowVisible = !document.hidden;
        if (!this.isWindowVisible) {
          this.stopInterpolation();
        } else {
          // Al volver a primer plano, resincroniza la pista por si el backend avanzó en segundo plano.
          void this.resyncWithQueue();
          if (this.status === 'playing') {
            this.lastAnchorPos = this.positionMs;
            this.lastPosTimestamp =
              typeof performance !== 'undefined' ? performance.now() : Date.now();
            this.startInterpolation();
          }
        }
      };
      document.addEventListener('visibilitychange', this.visibilityHandler);
    }

    this.unlistenState = await listenPlayerState((event: PlayerStateEvent) => {
      this.status = event.status;
      this.applyTrackChange(event.trackId);
      if (event.durationMs !== null && event.durationMs !== undefined) {
        this.durationMs = event.durationMs;
      }
      this.volume = event.volume;

      if (this.status === 'playing') {
        this.startInterpolation();
      } else {
        this.stopInterpolation();
        if (!this.isScrubbing) {
          this.displayPositionMs = this.positionMs;
        }
      }
    });

    this.unlistenPos = await listenPlayerPosition((event: PlayerPositionEvent) => {
      this.positionMs = event.positionMs;
      this.lastAnchorPos = event.positionMs;
      this.lastPosTimestamp = typeof performance !== 'undefined' ? performance.now() : Date.now();

      if (!this.isScrubbing) {
        if (this.status !== 'playing') {
          this.displayPositionMs = event.positionMs;
        } else {
          if (Math.abs(this.displayPositionMs - event.positionMs) > 800) {
            this.displayPositionMs = event.positionMs;
          }
        }
      }
    });

    this.unlistenErr = await listenPlayerError((event: PlayerErrorEvent) => {
      this.lastError = event;
    });

    this.unlistenAudioPath = await listenAudioPath((info: AudioPathInfo) => {
      this.audioPath = info;
    });
    await this.loadAudioSettings();
  }

  destroy(): void {
    this.stopInterpolation();
    if (this.sleepTimerInterval) {
      clearInterval(this.sleepTimerInterval);
      this.sleepTimerInterval = null;
    }
    if (typeof document !== 'undefined' && this.visibilityHandler) {
      document.removeEventListener('visibilitychange', this.visibilityHandler);
      this.visibilityHandler = null;
    }
    if (this.unlistenState) {
      this.unlistenState();
      this.unlistenState = null;
    }
    if (this.unlistenPos) {
      this.unlistenPos();
      this.unlistenPos = null;
    }
    if (this.unlistenErr) {
      this.unlistenErr();
      this.unlistenErr = null;
    }
    if (this.unlistenAudioPath) {
      this.unlistenAudioPath();
      this.unlistenAudioPath = null;
    }
    this.initialized = false;
  }

  /**
   * Sincroniza la pista actual con la que reporta el backend (evento de estado, cola o foco).
   * También reintenta si el detalle de la pista aún no corresponde al id vigente.
   */
  private applyTrackChange(trackId: number | null): void {
    const changed = this.currentTrackId !== trackId;
    if (changed) {
      this.currentTrackId = trackId;
      this.abLoop = { startMs: null, endMs: null, active: false };
    }
    if (trackId === null) {
      if (changed) {
        this.currentTrack = null;
        this.waveform = null;
        this.lyrics = null;
      }
      return;
    }
    if (changed) {
      void this.loadWaveform(trackId);
      void this.loadLyrics(trackId);
    }
    if (changed || this.currentTrack?.id !== trackId) {
      void this.loadTrackDetail(trackId);
    }
  }

  /**
   * Reconcilia la pista mostrada con la de la cola cuando el backend avanza solo
   * (fin de pista / gapless) y el evento de estado no llegó a procesarse.
   */
  private async resyncWithQueue(): Promise<void> {
    try {
      const q = await queueGet();
      const idx = q.currentIndex;
      this.reconcileWithQueue(idx !== null ? (q.trackIds[idx] ?? null) : null);
    } catch {
      // Sin backend (tests/navegador): nada que sincronizar.
    }
  }

  reconcileWithQueue(queueTrackId: number | null): void {
    if (queueTrackId === null) return;
    if (this.status !== 'playing' && this.status !== 'paused') return;
    if (this.currentTrackId === queueTrackId && this.currentTrack?.id === queueTrackId) return;
    this.applyTrackChange(queueTrackId);
  }

  async loadTrackDetail(id: number, attempt = 0): Promise<TrackDetail | null> {
    try {
      const detail = await trackGet(id);
      // Ignora respuestas obsoletas si mientras tanto cambió la pista.
      if (this.currentTrackId !== null && this.currentTrackId !== id) return detail;
      this.currentTrack = detail;
      if (detail.durationMs) {
        this.durationMs = detail.durationMs;
      }
      return detail;
    } catch {
      if (attempt < 3 && this.currentTrackId === id) {
        await new Promise((resolve) => setTimeout(resolve, 400 * (attempt + 1)));
        return this.loadTrackDetail(id, attempt + 1);
      }
      return null;
    }
  }

  async playTracks(trackIds: number[], startIndex = 0): Promise<void> {
    await playerPlayTracks(trackIds, startIndex);
  }

  async toggle(): Promise<void> {
    await playerToggle();
  }

  async next(): Promise<void> {
    await playerNext();
  }

  async prev(): Promise<void> {
    await playerPrev();
  }

  async stop(): Promise<void> {
    this.stopInterpolation();
    await playerStop();
    this.positionMs = 0;
    this.displayPositionMs = 0;
  }

  async seek(positionMs: number): Promise<void> {
    this.positionMs = positionMs;
    this.displayPositionMs = positionMs;
    this.lastAnchorPos = positionMs;
    this.lastPosTimestamp = typeof performance !== 'undefined' ? performance.now() : Date.now();
    await playerSeek(positionMs);
  }

  async setVolume(volume: number): Promise<void> {
    const clamped = Math.max(0, Math.min(1, volume));
    this.volume = clamped;
    await playerSetVolume(clamped);
  }

  async setAbLoop(startMs: number | null, endMs: number | null, active = true): Promise<AbLoop> {
    const loop = await playerSetAbLoop(startMs, endMs, active);
    this.abLoop = loop;
    return loop;
  }

  async clearAbLoop(): Promise<void> {
    await this.setAbLoop(null, null, false);
  }

  async setSleepTimer(minutes: number | null): Promise<number | null> {
    const sec = await playerSetSleepTimer(minutes);
    this.sleepTimerRemainingSec = sec;
    if (this.sleepTimerInterval) {
      clearInterval(this.sleepTimerInterval);
      this.sleepTimerInterval = null;
    }
    if (sec && sec > 0) {
      this.sleepTimerInterval = setInterval(() => {
        if (this.sleepTimerRemainingSec && this.sleepTimerRemainingSec > 1) {
          this.sleepTimerRemainingSec -= 1;
        } else {
          this.sleepTimerRemainingSec = null;
          if (this.sleepTimerInterval) {
            clearInterval(this.sleepTimerInterval);
            this.sleepTimerInterval = null;
          }
        }
      }, 1000);
    }
    return sec;
  }

  async loadWaveform(trackId: number): Promise<number[] | null> {
    try {
      const wf = await trackGetWaveform(trackId);
      this.waveform = wf;
      return wf;
    } catch {
      return null;
    }
  }

  async loadLyrics(trackId: number, fetchOnline = false): Promise<LyricsData | null> {
    try {
      const l = await trackGetLyrics(trackId, fetchOnline);
      this.lyrics = l;
      return l;
    } catch {
      return null;
    }
  }

  async saveLyrics(
    trackId: number,
    syncedLrc: string | null,
    plainText: string | null,
  ): Promise<LyricsData | null> {
    try {
      const saved = await trackSaveLyrics(trackId, syncedLrc, plainText);
      this.lyrics = saved;
      return saved;
    } catch {
      return null;
    }
  }

  async loadDevices(): Promise<AudioDeviceInfo[]> {
    try {
      const devs = await playerListDevices();
      this.audioDevices = devs;
      return devs;
    } catch {
      return [];
    }
  }

  async setDevice(name: string | null): Promise<void> {
    await playerSetDevice(name);
    await this.loadDevices();
  }

  /** Carga el EQ y el DSP guardados (`Settings.eq` / `Settings.dsp`) y la ruta de audio actual. */
  async loadAudioSettings(): Promise<void> {
    try {
      const s = await settingsGet();
      this.eq = { ...DEFAULT_EQ_STATE, ...s.eq, bands: [...(s.eq?.bands ?? [])] };
      this.dsp = { ...DEFAULT_DSP_CONFIG, ...s.dsp };
      this.audioPath = await playerGetAudioPath();
    } catch {
      // Sin backend (tests/navegador): se conservan los valores por defecto.
    }
  }

  async loadAudioPath(): Promise<AudioPathInfo | null> {
    try {
      this.audioPath = await playerGetAudioPath();
      return this.audioPath;
    } catch {
      return null;
    }
  }

  async loadEqPresets(): Promise<EqPreset[]> {
    this.eqPresets = await eqListPresets();
    return this.eqPresets;
  }

  /** Aplica y persiste el EQ activo; mantiene `settingsStore` en sintonía con el backend. */
  async setEq(state: EqState): Promise<EqState> {
    const applied = await playerSetEq(state);
    this.eq = applied;
    settingsStore.patchLocal({ eq: applied });
    return applied;
  }

  /** Aplica y persiste el DSP (cambios parciales sobre la configuración vigente). */
  async setDsp(partial: Partial<DspConfig>): Promise<DspConfig> {
    const applied = await playerSetDsp({ ...this.dsp, ...partial });
    this.dsp = applied;
    settingsStore.patchLocal({ dsp: applied });
    return applied;
  }

  async saveEqPreset(preset: EqPresetInput): Promise<EqPreset> {
    const saved = await eqSavePreset(preset);
    await this.loadEqPresets();
    return saved;
  }

  async deleteEqPreset(id: number): Promise<void> {
    await eqDeletePreset(id);
    if (this.eq.presetId === id) {
      this.eq = { ...this.eq, presetId: null };
      settingsStore.patchLocal({ eq: this.eq });
    }
    await this.loadEqPresets();
  }

  async importAutoeq(path: string, name?: string | null): Promise<EqPreset> {
    const preset = await eqImportAutoeq(path, name);
    await this.loadEqPresets();
    return preset;
  }

  /** Asigna (o quita con `null`) el preset de EQ propio de una pista. */
  async setTrackEqPreset(trackId: number, presetId: number | null): Promise<void> {
    await trackSetEqPreset(trackId, presetId);
    if (this.currentTrack && this.currentTrack.id === trackId) {
      this.currentTrack = { ...this.currentTrack, eqPresetId: presetId };
    }
  }
}

export const playerStore = new PlayerStore();
