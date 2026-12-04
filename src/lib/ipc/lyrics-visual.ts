/**
 * Wrappers IPC v3 de letras y visual (`docs/contracts/ipc.md` §2.6, §2.14 y §3.1) y utilidades
 * puras de LRC extendido (marcas `<mm:ss.xx>` por palabra) usadas por el panel de letras y el
 * editor de sincronización.
 *
 * Fuera de Tauri (navegador/Vitest) los comandos devuelven datos mock deterministas.
 */

import { invoke } from '@tauri-apps/api/core';

import { isTauri } from './client';
import type { LyricsData } from './types';

// ---------------------------------------------------------------------------
// Modelo de letras con tiempos por palabra
// ---------------------------------------------------------------------------

export interface LyricWord {
  /** Instante de inicio de la palabra (ms). */
  timeMs: number;
  /** Texto de la palabra; conserva el espacio final para poder recomponer la línea. */
  text: string;
}

export interface LyricLine {
  id: number;
  /** Instante de inicio de la línea (ms). */
  timeMs: number;
  text: string;
  /** Vacío si la línea solo tiene marca de línea (LRC clásico). */
  words: LyricWord[];
}

const LINE_STAMP = /^\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]\s*/;
const WORD_MARKER = /<(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?>/g;

/** `mm`, `ss` y fracción opcional (1–3 dígitos) a milisegundos. */
export function stampToMs(mm: string, ss: string, frac?: string): number {
  const fracMs = !frac
    ? 0
    : frac.length === 1
      ? parseInt(frac, 10) * 100
      : frac.length === 2
        ? parseInt(frac, 10) * 10
        : parseInt(frac.slice(0, 3), 10);
  return parseInt(mm, 10) * 60_000 + parseInt(ss, 10) * 1000 + fracMs;
}

/** Formatea milisegundos como `mm:ss.xx` (centésimas, truncadas). */
export function formatLrcTime(ms: number): string {
  const totalCs = Math.max(0, Math.floor(ms / 10));
  const cs = totalCs % 100;
  const totalS = Math.floor(totalCs / 100);
  const mm = String(Math.floor(totalS / 60)).padStart(2, '0');
  const ss = String(totalS % 60).padStart(2, '0');
  return `${mm}:${ss}.${String(cs).padStart(2, '0')}`;
}

/** Divide el cuerpo de una línea en palabras según los marcadores `<mm:ss.xx>`. */
function splitWords(lineMs: number, body: string): LyricWord[] {
  const words: LyricWord[] = [];
  let buffer = '';
  let currentMs = lineMs;
  let last = 0;

  const flush = () => {
    if (buffer.length === 0) return;
    if (buffer.trim().length > 0) {
      words.push({ timeMs: currentMs, text: buffer });
    } else if (words.length > 0) {
      words[words.length - 1].text += buffer;
    }
    buffer = '';
  };

  for (const match of body.matchAll(WORD_MARKER)) {
    buffer += body.slice(last, match.index);
    flush();
    currentMs = stampToMs(match[1], match[2], match[3]);
    last = (match.index ?? 0) + match[0].length;
  }
  buffer += body.slice(last);
  flush();
  return words;
}

/**
 * Interpreta LRC / LRC extendido. Una línea puede llevar varias marcas de línea
 * (`[00:12.00][00:24.00]`); el resultado queda ordenado por tiempo. Las líneas sin marca de
 * línea y los metadatos (`[ar:…]`) se ignoran.
 */
export function parseExtendedLrc(raw: string | null | undefined): LyricLine[] {
  if (!raw) return [];
  const lines: LyricLine[] = [];
  let counter = 0;

  for (const rawLine of raw.split(/\r?\n/)) {
    // `trim()` ya elimina un posible BOM inicial (U+FEFF).
    let cursor = rawLine.trim();
    const stamps: number[] = [];
    for (;;) {
      const m = LINE_STAMP.exec(cursor);
      if (!m) break;
      stamps.push(stampToMs(m[1], m[2], m[3]));
      cursor = cursor.slice(m[0].length);
    }
    if (stamps.length === 0) continue;

    for (const lineMs of stamps) {
      const words = splitWords(lineMs, cursor);
      const hasMarkers = words.length > 1 || (words.length === 1 && words[0].timeMs !== lineMs);
      if (hasMarkers) {
        lines.push({
          id: ++counter,
          timeMs: lineMs,
          text: words
            .map((w) => w.text)
            .join('')
            .trim(),
          words,
        });
      } else {
        lines.push({
          id: ++counter,
          timeMs: lineMs,
          text: (words[0]?.text ?? '').trim(),
          words: [],
        });
      }
    }
  }

  return lines.sort((a, b) => a.timeMs - b.timeMs);
}

/** Serializa a LRC extendido (`[mm:ss.xx]<mm:ss.xx>palabra <mm:ss.xx>otra`). */
export function serializeExtendedLrc(
  lines: ReadonlyArray<Pick<LyricLine, 'timeMs' | 'text' | 'words'>>,
): string {
  return lines
    .map((line) => {
      const head = `[${formatLrcTime(line.timeMs)}]`;
      if (line.words.length === 0) return `${head}${line.text}`;
      return head + line.words.map((w) => `<${formatLrcTime(w.timeMs)}>${w.text}`).join('');
    })
    .join('\n');
}

/** Texto plano (una línea por verso) de unas letras LRC / LRC extendido. */
export function plainTextFromLrc(raw: string | null | undefined): string {
  return parseExtendedLrc(raw)
    .map((l) => l.text)
    .join('\n');
}

/** Índice de la línea activa en `positionMs` (`-1` antes de la primera). */
export function activeLineIndex(lines: ReadonlyArray<{ timeMs: number }>, positionMs: number) {
  let found = -1;
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].timeMs <= positionMs) found = i;
    else break;
  }
  return found;
}

/** Índice de la palabra activa de `line` en `positionMs` (`-1` si aún no empezó o no hay palabras). */
export function activeWordIndex(line: Pick<LyricLine, 'words'>, positionMs: number): number {
  let found = -1;
  for (let i = 0; i < line.words.length; i++) {
    if (line.words[i].timeMs <= positionMs) found = i;
    else break;
  }
  return found;
}

/** Duración máxima de la última palabra de una línea cuando no se conoce el final (ms). */
export const LAST_WORD_FALLBACK_MS = 1200;

/**
 * Progreso `0..1` de la palabra `wordIndex` en `positionMs`. El final de una palabra es el inicio
 * de la siguiente; para la última, el inicio de la línea siguiente (`nextLineMs`) o, si no existe,
 * [`LAST_WORD_FALLBACK_MS`].
 */
export function wordProgress(
  line: Pick<LyricLine, 'words'>,
  wordIndex: number,
  positionMs: number,
  nextLineMs: number | null,
): number {
  const word = line.words[wordIndex];
  if (!word) return 0;
  const next = line.words[wordIndex + 1];
  let end = next?.timeMs ?? nextLineMs ?? word.timeMs + LAST_WORD_FALLBACK_MS;
  if (!next) end = Math.min(end, word.timeMs + LAST_WORD_FALLBACK_MS * 3);
  const span = end - word.timeMs;
  if (span <= 0) return positionMs >= word.timeMs ? 1 : 0;
  return Math.max(0, Math.min(1, (positionMs - word.timeMs) / span));
}

// ---------------------------------------------------------------------------
// Moodbar
// ---------------------------------------------------------------------------

export const MOODBAR_SEGMENTS = 200;
export const MOODBAR_BANDS = 3;

/**
 * `true` si `data` es una moodbar válida: longitud exacta 3 × 200 y valores en `0..1`.
 * Disposición segmento-mayor: `[g0, m0, a0, g1, m1, a1, …]` (graves, medios, agudos).
 */
export function isValidMoodbar(data: unknown): data is number[] {
  return (
    Array.isArray(data) &&
    data.length === MOODBAR_SEGMENTS * MOODBAR_BANDS &&
    data.every((v) => typeof v === 'number' && Number.isFinite(v) && v >= 0 && v <= 1)
  );
}

/** Energías `[graves, medios, agudos]` del segmento `index`. */
export function moodbarSegment(data: readonly number[], index: number): [number, number, number] {
  const base = index * MOODBAR_BANDS;
  return [data[base] ?? 0, data[base + 1] ?? 0, data[base + 2] ?? 0];
}

/** Moodbar determinista para el modo navegador/tests (cada banda con una oscilación distinta). */
export function buildMockMoodbar(seed = 1): number[] {
  const out: number[] = [];
  for (let s = 0; s < MOODBAR_SEGMENTS; s++) {
    const t = s / MOODBAR_SEGMENTS;
    out.push(
      0.5 + 0.5 * Math.sin(t * Math.PI * 2 * seed),
      0.5 + 0.5 * Math.sin(t * Math.PI * 4 * seed + 1),
      0.5 + 0.5 * Math.sin(t * Math.PI * 6 * seed + 2),
    );
  }
  return out;
}

// ---------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------

/**
 * Importa un archivo `.lrc`, `.ttml` o `.srt` como letras de la pista (TTML y SRT se convierten
 * a LRC extendido en el backend).
 */
export async function lyricsImport(id: number, sourcePath: string): Promise<LyricsData> {
  if (!isTauri()) {
    const ext = (sourcePath.split('.').pop() ?? '').toLowerCase();
    if (!['lrc', 'ttml', 'srt'].includes(ext)) {
      throw { code: 'INVALID_INPUT', message: `Formato de letras no admitido: .${ext}` };
    }
    const syncedLrc = '[00:01.00]<00:01.00>Letra <00:01.60>importada\n[00:04.00]Segunda línea';
    return { trackId: id, syncedLrc, plainText: plainTextFromLrc(syncedLrc), source: 'local' };
  }
  return invoke<LyricsData>('lyrics_import', { id, sourcePath });
}

/**
 * Busca la portada del álbum en MusicBrainz + Cover Art Archive y la aplica. `true` si encontró
 * y aplicó una portada. Un fallo de red lanza `NETWORK_ERROR`.
 */
export async function albumFetchCover(album: string, artist?: string | null): Promise<boolean> {
  if (!isTauri()) {
    return false;
  }
  return invoke<boolean>('album_fetch_cover', { album, artist: artist ?? null });
}

/** Moodbar de la pista (3 × 200). La primera vez se calcula y cachea en el backend. */
export async function trackGetMoodbar(id: number): Promise<number[]> {
  if (!isTauri()) {
    return buildMockMoodbar((id % 5) + 1);
  }
  return invoke<number[]>('track_get_moodbar', { id });
}
