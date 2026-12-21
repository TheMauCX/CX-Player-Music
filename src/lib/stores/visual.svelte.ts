/**
 * Store visual (WP47, `docs/contracts/design-tokens.md` §6): acento dinámico desde la portada,
 * moodbar de la pista actual y las descargas opcionales de letras y portadas.
 *
 * - `--dyn-accent-source` se fija en `<html>` solo con `Settings.dynamicColors` y un
 *   `dominantColor` válido (dato, no literal de estilo). `tokens.css` deriva `--dyn-accent` de él
 *   y lo ignora en `bw` y en alto contraste.
 * - Con los ajustes por defecto no se hace ninguna petición de red: letras y portadas online solo
 *   se piden con su ajuste activo o por petición explícita del usuario.
 * - El store se arranca solo al importarse en el navegador (`$effect.root` propio), así no
 *   depende de que ninguna vista lo inicialice.
 */

import { untrack } from 'svelte';

import {
  albumFetchCover,
  isValidMoodbar,
  lyricsImport,
  pickOpenFile,
  trackGetLyrics,
  trackGetMoodbar,
} from '../ipc';
import type { LyricsData, Settings } from '../ipc';
import { playerStore } from './player.svelte';
import { settingsStore } from './settings.svelte';

const ACCENT_PROPERTY = '--dyn-accent-source';
const COLOR_PATTERN = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/;

/** Devuelve el color dominante normalizado, o `null` si no es un hex `#rgb` / `#rrggbb`. */
export function normalizeDominantColor(color: string | null | undefined): string | null {
  const trimmed = color?.trim() ?? '';
  return COLOR_PATTERN.test(trimmed) ? trimmed.toLowerCase() : null;
}

/** Valor de `--dyn-accent-source` para estos ajustes y color, o `null` si debe eliminarse. */
export function accentSourceFor(
  settings: Pick<Settings, 'dynamicColors'>,
  dominantColor: string | null | undefined,
): string | null {
  if (settings.dynamicColors !== true) return null;
  return normalizeDominantColor(dominantColor);
}

/** Aplica (o elimina con `null`) `--dyn-accent-source` en `<html>`. */
export function applyAccentSource(color: string | null): void {
  if (typeof document === 'undefined') return;
  const style = document.documentElement.style;
  if (color) style.setProperty(ACCENT_PROPERTY, color);
  else style.removeProperty(ACCENT_PROPERTY);
}

/** Mensaje legible de un error del backend (`{ code, message }`) o de una excepción. */
export function errorMessage(err: unknown): string {
  if (typeof err === 'object' && err !== null && 'message' in err) {
    const message = (err as { message?: unknown }).message;
    if (typeof message === 'string' && message.length > 0) return message;
  }
  return typeof err === 'string' && err.length > 0 ? err : 'Error desconocido.';
}

function hasLyrics(lyrics: LyricsData): boolean {
  return Boolean(lyrics.syncedLrc?.trim() || lyrics.plainText?.trim());
}

export type LyricsFetchState = 'idle' | 'loading' | 'notFound' | 'error';

export class VisualStore {
  /** Moodbar de la pista actual (3 × 200) o `null` si está desactivada o aún no llega. */
  moodbar = $state<number[] | null>(null);
  lyricsFetchState = $state<LyricsFetchState>('idle');
  lyricsMessage = $state<string | null>(null);
  /** Pista a la que corresponde `lyricsMessage` (el aviso no debe verse en otras pistas). */
  lyricsMessageTrackId = $state<number | null>(null);

  private moodbarRequest = 0;
  private readonly lyricsAttempted = new Set<number>();
  private readonly coverAttempted = new Set<string>();
  private stopEffects: (() => void) | null = null;

  /** Arranca los efectos reactivos (idempotente). */
  start(): void {
    if (this.stopEffects) return;
    this.stopEffects = $effect.root(() => {
      // 1. Acento dinámico (§6.1).
      $effect(() => {
        applyAccentSource(
          accentSourceFor(settingsStore.settings, playerStore.currentTrack?.dominantColor),
        );
      });

      // 2. Moodbar de la pista actual (§6.2), solo con `showMoodbar`.
      $effect(() => {
        const enabled = settingsStore.settings.showMoodbar === true;
        const id = playerStore.currentTrackId;
        untrack(() => {
          if (!enabled || id === null) {
            this.moodbarRequest++;
            this.moodbar = null;
            return;
          }
          void this.loadMoodbar(id);
        });
      });

      // 3. Letras online automáticas (`lyricsAutoFetch`): una vez por pista y sesión.
      $effect(() => {
        const auto = settingsStore.settings.lyricsAutoFetch === true;
        const id = playerStore.currentTrackId;
        const lyrics = playerStore.lyrics;
        if (!auto || id === null || !lyrics || lyrics.trackId !== id) return;
        if (lyrics.source !== 'none' || hasLyrics(lyrics)) return;
        untrack(() => {
          if (this.lyricsAttempted.has(id)) return;
          this.lyricsAttempted.add(id);
          void this.fetchLyricsOnline(id);
        });
      });

      // 4. Portadas online automáticas (`coverAutoFetch`): una vez por álbum y sesión.
      $effect(() => {
        const auto = settingsStore.settings.coverAutoFetch === true;
        const track = playerStore.currentTrack;
        if (!auto || !track || !track.album || track.artworkPath) return;
        const album = track.album;
        const artist = track.artist ?? track.albumArtist ?? null;
        const trackId = track.id;
        untrack(() => {
          const key = `${album}\u0000${artist ?? ''}`;
          if (this.coverAttempted.has(key)) return;
          this.coverAttempted.add(key);
          void this.fetchCover(trackId, album, artist);
        });
      });
    });
  }

  /** Detiene los efectos y limpia el acento aplicado. */
  stop(): void {
    this.stopEffects?.();
    this.stopEffects = null;
    applyAccentSource(null);
  }

  private async loadMoodbar(trackId: number): Promise<void> {
    const request = ++this.moodbarRequest;
    this.moodbar = null;
    try {
      const data = await trackGetMoodbar(trackId);
      if (request === this.moodbarRequest && isValidMoodbar(data)) this.moodbar = data;
    } catch {
      // Sin moodbar la barra de forma de onda sigue funcionando.
    }
  }

  /**
   * Busca las letras de la pista en LRCLIB (petición explícita del usuario o ajuste activo).
   * Actualiza `playerStore.lyrics` si la pista sigue siendo la actual.
   */
  async fetchLyricsOnline(trackId: number): Promise<LyricsData | null> {
    this.lyricsFetchState = 'loading';
    this.lyricsMessage = null;
    this.lyricsMessageTrackId = trackId;
    try {
      const lyrics = await trackGetLyrics(trackId, true);
      if (playerStore.currentTrackId === trackId || playerStore.currentTrack?.id === trackId) {
        playerStore.lyrics = lyrics;
      }
      if (lyrics.source === 'none' && !hasLyrics(lyrics)) {
        this.lyricsFetchState = 'notFound';
        this.lyricsMessage = 'No se encontraron letras sincronizadas para esta pista.';
      } else {
        this.lyricsFetchState = 'idle';
      }
      return lyrics;
    } catch (err) {
      this.lyricsFetchState = 'error';
      this.lyricsMessage = errorMessage(err);
      return null;
    }
  }

  /** Abre el selector de archivos e importa `.lrc`, `.ttml` o `.srt` como letras de la pista. */
  async importLyrics(trackId: number): Promise<LyricsData | null> {
    this.lyricsMessage = null;
    this.lyricsMessageTrackId = trackId;
    const path = await pickOpenFile([{ name: 'Letras', extensions: ['lrc', 'ttml', 'srt'] }]);
    if (!path) return null;
    try {
      const lyrics = await lyricsImport(trackId, path);
      if (playerStore.currentTrackId === trackId || playerStore.currentTrack?.id === trackId) {
        playerStore.lyrics = lyrics;
      }
      this.lyricsFetchState = 'idle';
      return lyrics;
    } catch (err) {
      this.lyricsFetchState = 'error';
      this.lyricsMessage = errorMessage(err);
      return null;
    }
  }

  private async fetchCover(trackId: number, album: string, artist: string | null): Promise<void> {
    try {
      const applied = await albumFetchCover(album, artist);
      if (applied && playerStore.currentTrackId === trackId) {
        await playerStore.loadTrackDetail(trackId);
      }
    } catch {
      // Servicio opcional: un fallo de red no molesta al usuario.
    }
  }
}

export const visualStore = new VisualStore();

if (typeof document !== 'undefined') {
  visualStore.start();
}
