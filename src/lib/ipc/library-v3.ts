/**
 * Wrappers IPC v3 de biblioteca, historial y estadísticas (`docs/contracts/ipc.md` §3.1 y §4).
 * Fuera de Tauri (navegador/Vitest) devuelven datos mock deterministas (`../mock/data`).
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import {
  getMockArtists,
  getMockDuplicates,
  getMockGenres,
  getMockHistory,
  getMockStatsSummary,
  getMockTopArtists,
  getMockTopTracks,
  getMockYears,
  MOCK_TRACKS,
  queryMockTracks,
} from '../mock/data';
import { isTauri, mockBus } from './client';
import {
  IPC_EVENTS,
  type ArtistSummary,
  type DailyActivityResult,
  type DuplicateGroup,
  type GenreSummary,
  type HistoryQueryParams,
  type HistoryQueryResult,
  type LibraryCounts,
  type LibraryStorageSummary,
  type LibraryWatchEvent,
  type LoudnessProgressEvent,
  type StatsRangeParams,
  type StatsSummary,
  type TopArtist,
  type TopTrack,
  type TracksQueryParams,
  type YearSummary,
} from './types';

// ---------------------------------------------------------------------------
// Biblioteca
// ---------------------------------------------------------------------------

/** Asigna (1..5) o quita (`null`) la valoración de una pista. */
export async function trackSetRating(id: number, value: number | null): Promise<void> {
  if (value !== null && (!Number.isInteger(value) || value < 1 || value > 5)) {
    throw { code: 'INVALID_INPUT', message: 'La valoración debe estar entre 1 y 5.' };
  }
  if (!isTauri()) {
    const track = MOCK_TRACKS.find((t) => t.id === id);
    if (track) track.rating = value;
    return;
  }
  return invoke<void>('track_set_rating', { id, value });
}

export async function libraryListGenres(): Promise<GenreSummary[]> {
  if (!isTauri()) {
    return getMockGenres();
  }
  return invoke<GenreSummary[]>('library_list_genres');
}

export async function libraryListYears(): Promise<YearSummary[]> {
  if (!isTauri()) {
    return getMockYears();
  }
  return invoke<YearSummary[]>('library_list_years');
}

export async function libraryFindDuplicates(): Promise<DuplicateGroup[]> {
  if (!isTauri()) {
    return getMockDuplicates();
  }
  return invoke<DuplicateGroup[]>('library_find_duplicates');
}

/** Borra pistas ausentes (`ids` nulo = todas las `missing`). Devuelve las filas borradas. */
export async function libraryPurgeMissing(ids?: number[] | null): Promise<number> {
  if (!isTauri()) {
    return 0;
  }
  return invoke<number>('library_purge_missing', { ids: ids ?? null });
}

/**
 * Quita pistas de la biblioteca aunque sigan en disco (nunca borra archivos) y devuelve las
 * filas borradas. El backend también las quita de la cola, salvo la que está sonando.
 */
export async function libraryRemoveTracks(ids: number[]): Promise<number> {
  if (!isTauri()) {
    return new Set(ids).size;
  }
  return invoke<number>('library_remove_tracks', { ids });
}

/**
 * `library_list_artists` con `includeFeatured` (v3): también cuenta los artistas con rol `feat`.
 * Sin argumento equivale a `libraryListArtists()`.
 */
export async function libraryListArtistsV3(includeFeatured = false): Promise<ArtistSummary[]> {
  if (!isTauri()) {
    return getMockArtists(includeFeatured);
  }
  return invoke<ArtistSummary[]>('library_list_artists', { includeFeatured });
}

/** Devuelve el total de pistas y cuántas son favoritas en una sola consulta. */
export async function libraryCounts(): Promise<LibraryCounts> {
  if (!isTauri()) {
    let favorites = 0;
    for (const t of MOCK_TRACKS) {
      if (t.favorite) favorites++;
    }
    return { total: MOCK_TRACKS.length, favorites };
  }
  return invoke<LibraryCounts>('library_counts');
}

/** Devuelve únicamente los IDs ordenados que cumplen `params` (`limit <= 0` = todos). */
export async function tracksQueryIds(params: TracksQueryParams): Promise<number[]> {
  if (!isTauri()) {
    const res = queryMockTracks({
      ...params,
      offset: Math.max(0, params.offset),
      limit: params.limit > 0 ? params.limit : MOCK_TRACKS.length,
    });
    return res.items.map((t) => t.id);
  }
  return invoke<number[]>('tracks_query_ids', { params });
}

// ---------------------------------------------------------------------------
// Sonoridad EBU R128
// ---------------------------------------------------------------------------

/** Inicia el análisis de sonoridad (progreso por `loudness://progress`). */
export async function libraryAnalyzeLoudness(
  trackIds: number[] | null | undefined,
  onlyMissing: boolean,
): Promise<void> {
  if (!isTauri()) {
    const total = trackIds?.length ?? MOCK_TRACKS.length;
    mockBus.emit<LoudnessProgressEvent>(IPC_EVENTS.LOUDNESS_PROGRESS, {
      phase: 'working',
      done: 0,
      total,
      currentTrackId: trackIds?.[0] ?? MOCK_TRACKS[0]?.id ?? null,
      message: null,
    });
    mockBus.emit<LoudnessProgressEvent>(IPC_EVENTS.LOUDNESS_PROGRESS, {
      phase: 'done',
      done: total,
      total,
      currentTrackId: null,
      message: null,
    });
    return;
  }
  return invoke<void>('library_analyze_loudness', { trackIds: trackIds ?? null, onlyMissing });
}

export async function libraryCancelLoudness(): Promise<void> {
  if (!isTauri()) {
    return;
  }
  return invoke<void>('library_cancel_loudness');
}

// ---------------------------------------------------------------------------
// Historial y estadísticas
// ---------------------------------------------------------------------------

export async function historyQuery(params: HistoryQueryParams): Promise<HistoryQueryResult> {
  if (!isTauri()) {
    return getMockHistory(params);
  }
  return invoke<HistoryQueryResult>('history_query', { ...params });
}

/** Borra eventos del historial. Devuelve cuántos se borraron. */
export async function historyDelete(eventIds: number[]): Promise<number> {
  if (!isTauri()) {
    return 0;
  }
  return invoke<number>('history_delete', { eventIds });
}

export async function statsTopTracks(
  params: StatsRangeParams & { limit: number },
): Promise<TopTrack[]> {
  if (!isTauri()) {
    return getMockTopTracks(params.limit);
  }
  return invoke<TopTrack[]>('stats_top_tracks', { ...params });
}

export async function statsTopArtists(
  params: StatsRangeParams & { limit: number },
): Promise<TopArtist[]> {
  if (!isTauri()) {
    return getMockTopArtists(params.limit);
  }
  return invoke<TopArtist[]>('stats_top_artists', { ...params });
}

export async function statsSummary(params: StatsRangeParams = {}): Promise<StatsSummary> {
  if (!isTauri()) {
    return getMockStatsSummary(params);
  }
  return invoke<StatsSummary>('stats_summary', { ...params });
}

export async function statsDailyActivity(days = 365): Promise<DailyActivityResult> {
  if (!isTauri()) {
    return { days: [], currentStreakDays: 0, longestStreakDays: 0, activeDays: 0 };
  }
  return invoke<DailyActivityResult>('stats_daily_activity', { days });
}

export async function libraryStorageSummary(): Promise<LibraryStorageSummary> {
  if (!isTauri()) {
    const totalDurationMs = MOCK_TRACKS.reduce((acc, t) => acc + (t.durationMs ?? 0), 0);
    return {
      totalTracks: MOCK_TRACKS.length,
      totalDurationMs,
      totalBytes: MOCK_TRACKS.length * 8_000_000,
      losslessTracks: 0,
      losslessPct: 0,
      codecs: [{ codec: 'MP3', count: MOCK_TRACKS.length, bytes: MOCK_TRACKS.length * 8_000_000 }],
    };
  }
  return invoke<LibraryStorageSummary>('library_storage_summary');
}

// ---------------------------------------------------------------------------
// Eventos
// ---------------------------------------------------------------------------

export async function listenLibraryWatch(
  cb: (event: LibraryWatchEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<LibraryWatchEvent>(IPC_EVENTS.LIBRARY_WATCH, cb);
  }
  return listen<LibraryWatchEvent>(IPC_EVENTS.LIBRARY_WATCH, (e) => cb(e.payload));
}

export async function listenLoudnessProgress(
  cb: (event: LoudnessProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<LoudnessProgressEvent>(IPC_EVENTS.LOUDNESS_PROGRESS, cb);
  }
  return listen<LoudnessProgressEvent>(IPC_EVENTS.LOUDNESS_PROGRESS, (e) => cb(e.payload));
}
