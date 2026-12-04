/**
 * Wrappers IPC v3 de descubrimiento (WP50, `docs/contracts/ipc.md` §2.11, §2.12 y §3.1):
 * "CX Wrapped", "En este día", similares por co-escucha, repetir N veces y marcadores.
 *
 * Fuera de Tauri (navegador/Vitest) devuelven datos mock deterministas: la misma entrada
 * produce siempre la misma salida (no dependen del azar ni del reloj, salvo el "hoy" por
 * defecto de `discoveryOnThisDay`).
 */

import { invoke } from '@tauri-apps/api/core';

import { getMockHistory, getMockStatsSummary, MOCK_TRACKS } from '../mock/data';
import { isTauri, mockBus, mockQueueSetRepeatN } from './client';
import {
  IPC_EVENTS,
  type Bookmark,
  type OnThisDayGroup,
  type QueueState,
  type WrappedReport,
} from './types';

/** Repeticiones máximas aceptadas por `queue_set_repeat_n` (contrato: 1..99). */
export const REPEAT_N_MAX = 99;

/** Años válidos para `wrapped_get` (el backend rechaza el resto con `INVALID_INPUT`). */
const WRAPPED_MIN_YEAR = 1970;
const WRAPPED_MAX_YEAR = 9998;

function invalidInput(message: string): { code: 'INVALID_INPUT'; message: string } {
  return { code: 'INVALID_INPUT', message };
}

// ---------------------------------------------------------------------------
// Mocks deterministas
// ---------------------------------------------------------------------------

function mockWrapped(year: number): WrappedReport {
  const from = Math.floor(new Date(year, 0, 1).getTime() / 1000);
  const to = Math.floor(new Date(year + 1, 0, 1).getTime() / 1000);
  const summary = getMockStatsSummary({ from, to });

  // Historial completo (más reciente primero) para calcular "nuevos descubrimientos".
  const all = getMockHistory({ offset: 0, limit: 500 }).items;
  const inYear = all
    .filter((e) => e.playedAt >= from && e.playedAt < to)
    .sort((a, b) => a.playedAt - b.playedAt || a.eventId - b.eventId);

  const monthPlays = new Array<number>(12).fill(0);
  const days = new Set<number>();
  for (const e of inYear) {
    const date = new Date(e.playedAt * 1000);
    monthPlays[date.getMonth()] += 1;
    days.add(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86_400_000);
  }
  const maxMonth = Math.max(0, ...monthPlays);

  let longest = 0;
  let run = 0;
  let previous: number | null = null;
  for (const day of Array.from(days).sort((a, b) => a - b)) {
    run = previous !== null && day === previous + 1 ? run + 1 : 1;
    longest = Math.max(longest, run);
    previous = day;
  }

  const firstListen = new Map<number, number>();
  for (const e of all) {
    const seen = firstListen.get(e.trackId);
    if (seen === undefined || e.playedAt < seen) firstListen.set(e.trackId, e.playedAt);
  }
  let newDiscoveries = 0;
  for (const at of firstListen.values()) {
    if (at >= from && at < to) newDiscoveries += 1;
  }

  return {
    ...summary,
    year,
    topMonth: maxMonth > 0 ? monthPlays.indexOf(maxMonth) + 1 : null,
    longestStreakDays: longest,
    newDiscoveries,
    firstTrackId: inYear[0]?.trackId ?? null,
  };
}

function mockOnThisDay(date: number | null | undefined): OnThisDayGroup[] {
  const ref = new Date((date ?? Math.floor(Date.now() / 1000)) * 1000);
  const dayKey = ref.getMonth() * 31 + ref.getDate();
  const total = MOCK_TRACKS.length;
  if (total === 0) return [];
  const groups: OnThisDayGroup[] = [];
  for (let yearsAgo = 1; yearsAgo <= 3; yearsAgo += 1) {
    const count = 3 + ((dayKey + yearsAgo) % 3);
    const ids: number[] = [];
    for (let i = 0; ids.length < count && i < count * 4; i += 1) {
      const id = MOCK_TRACKS[(dayKey * 17 + yearsAgo * 131 + i * 29) % total].id;
      if (!ids.includes(id)) ids.push(id);
    }
    groups.push({ yearsAgo, trackIds: ids });
  }
  return groups;
}

function mockSimilar(trackId: number, limit: number): number[] {
  const total = MOCK_TRACKS.length;
  const wanted = Math.max(0, Math.min(limit, 100, total - 1));
  const ids: number[] = [];
  for (let k = 1; ids.length < wanted && k <= total * 2; k += 1) {
    const id = MOCK_TRACKS[(Math.abs(trackId) * 7 + k * 13) % total].id;
    if (id !== trackId && !ids.includes(id)) ids.push(id);
  }
  return ids;
}

let mockBookmarks: Bookmark[] = [];
let mockBookmarkSeq = 1;

/** Reinicia los marcadores del modo navegador (útil en pruebas). */
export function resetMockDiscovery(): void {
  mockBookmarks = [];
  mockBookmarkSeq = 1;
}

// ---------------------------------------------------------------------------
// Descubrimiento
// ---------------------------------------------------------------------------

/** Informe anual "CX Wrapped". Un año sin historial devuelve un informe vacío. */
export async function wrappedGet(year: number): Promise<WrappedReport> {
  if (!Number.isInteger(year) || year < WRAPPED_MIN_YEAR || year > WRAPPED_MAX_YEAR) {
    throw invalidInput(`Año no válido: ${year}`);
  }
  if (!isTauri()) {
    return mockWrapped(year);
  }
  return invoke<WrappedReport>('wrapped_get', { year });
}

/** "En este día": `date` en segundos Unix (defecto: hoy, hora local). */
export async function discoveryOnThisDay(date?: number | null): Promise<OnThisDayGroup[]> {
  if (!isTauri()) {
    return mockOnThisDay(date);
  }
  return invoke<OnThisDayGroup[]>('discovery_on_this_day', { date: date ?? null });
}

/** Pistas similares por co-escucha (ventanas de 30 min), sin la propia pista. */
export async function discoverySimilar(trackId: number, limit: number): Promise<number[]> {
  if (!isTauri()) {
    return mockSimilar(trackId, limit);
  }
  return invoke<number[]>('discovery_similar', { trackId, limit });
}

// ---------------------------------------------------------------------------
// Cola: repetir N veces
// ---------------------------------------------------------------------------

/** Valida el argumento de `queue_set_repeat_n` (`1..99` o `null`). */
export function validateRepeatN(count: number | null): void {
  if (count !== null && (!Number.isInteger(count) || count < 1 || count > REPEAT_N_MAX)) {
    throw invalidInput(`Las repeticiones deben estar entre 1 y ${REPEAT_N_MAX}.`);
  }
}

/** Fija las repeticiones restantes de la pista actual (`null` desactiva). */
export async function queueSetRepeatN(count: number | null): Promise<QueueState> {
  validateRepeatN(count);
  if (!isTauri()) {
    const next = mockQueueSetRepeatN(count);
    mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, next);
    return next;
  }
  return invoke<QueueState>('queue_set_repeat_n', { count });
}

// ---------------------------------------------------------------------------
// Marcadores
// ---------------------------------------------------------------------------

/** Marcadores de una pista ordenados por posición. */
export async function bookmarkList(trackId: number): Promise<Bookmark[]> {
  if (!isTauri()) {
    return mockBookmarks
      .filter((b) => b.trackId === trackId)
      .sort((a, b) => a.positionMs - b.positionMs || a.id - b.id)
      .map((b) => ({ ...b }));
  }
  return invoke<Bookmark[]>('bookmark_list', { trackId });
}

/** Añade un marcador en `positionMs` (ms desde el inicio de la pista). */
export async function bookmarkAdd(
  trackId: number,
  positionMs: number,
  label?: string | null,
): Promise<Bookmark> {
  if (!Number.isFinite(positionMs) || positionMs < 0) {
    throw invalidInput('La posición del marcador no puede ser negativa.');
  }
  const position = Math.round(positionMs);
  if (!isTauri()) {
    const trimmed = label?.trim();
    const bookmark: Bookmark = {
      id: mockBookmarkSeq,
      trackId,
      positionMs: position,
      label: trimmed ? trimmed : null,
      // Marca de tiempo fija: los mocks no dependen del reloj.
      createdAt: 1_733_000_000 + mockBookmarkSeq,
    };
    mockBookmarkSeq += 1;
    mockBookmarks.push(bookmark);
    return { ...bookmark };
  }
  return invoke<Bookmark>('bookmark_add', { trackId, positionMs: position, label: label ?? null });
}

export async function bookmarkRemove(id: number): Promise<void> {
  if (!isTauri()) {
    const index = mockBookmarks.findIndex((b) => b.id === id);
    if (index < 0) {
      throw { code: 'NOT_FOUND', message: `Bookmark with id ${id} not found` };
    }
    mockBookmarks.splice(index, 1);
    return;
  }
  return invoke<void>('bookmark_remove', { id });
}
