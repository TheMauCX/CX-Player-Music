/**
 * Wrappers IPC v5 de metadatos en línea (`docs/contracts/ipc.md` §2.16, §3.3 y §4):
 * búsqueda en Deezer / iTunes Search, aplicación de un candidato y autocompletado por lotes.
 * Fuera de Tauri (navegador/Vitest) devuelven datos mock deterministas.
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { isTauri, mockBus } from './client';
import {
  IPC_EVENTS,
  type MetadataApplyOptions,
  type MetadataAutofillResult,
  type MetadataCandidate,
  type MetadataProgressEvent,
  type TrackDetail,
} from './types';

function mockCandidates(query?: string | null): MetadataCandidate[] {
  const title = query?.trim() || 'Canción de prueba';
  return [
    {
      source: 'deezer',
      sourceId: '1',
      title,
      artist: 'Artista de prueba',
      album: 'Álbum de prueba',
      albumArtist: 'Artista de prueba',
      year: 2020,
      trackNo: 1,
      discNo: 1,
      genre: 'Pop',
      durationMs: 200_000,
      coverUrl: null,
      thumbUrl: null,
      score: 0.95,
    },
    {
      source: 'itunes',
      sourceId: '2',
      title,
      artist: 'Artista de prueba',
      album: 'Recopilatorio',
      albumArtist: null,
      year: 2021,
      trackNo: 7,
      discNo: 1,
      genre: 'Pop',
      durationMs: 201_000,
      coverUrl: null,
      thumbUrl: null,
      score: 0.7,
    },
  ];
}

/** Busca candidatos para la pista; `query` sustituye a título + artista si se escribe. */
export async function trackMetadataSearch(
  id: number,
  query?: string | null,
): Promise<MetadataCandidate[]> {
  if (!isTauri()) {
    return mockCandidates(query);
  }
  return invoke<MetadataCandidate[]>('track_metadata_search', { id, query: query ?? null });
}

/** Aplica el candidato elegido y devuelve la pista actualizada. */
export async function trackMetadataApply(
  id: number,
  candidate: MetadataCandidate,
  options: MetadataApplyOptions,
): Promise<TrackDetail> {
  if (!isTauri()) {
    throw { code: 'INTERNAL', message: 'Solo disponible en la aplicación de escritorio' };
  }
  return invoke<TrackDetail>('track_metadata_apply', { id, candidate, options });
}

/** Completa varias pistas con su mejor candidato si la coincidencia es segura. */
export async function tracksMetadataAutofill(
  ids: number[],
  options: MetadataApplyOptions,
): Promise<MetadataAutofillResult> {
  if (!isTauri()) {
    ids.forEach((trackId, i) =>
      mockBus.emit<MetadataProgressEvent>(IPC_EVENTS.METADATA_PROGRESS, {
        done: i + 1,
        total: ids.length,
        trackId,
      }),
    );
    return { updated: ids.length, unchanged: 0, notFound: 0, failed: 0 };
  }
  return invoke<MetadataAutofillResult>('tracks_metadata_autofill', { ids, options });
}

export async function listenMetadataProgress(
  cb: (event: MetadataProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<MetadataProgressEvent>(IPC_EVENTS.METADATA_PROGRESS, cb);
  }
  return listen<MetadataProgressEvent>(IPC_EVENTS.METADATA_PROGRESS, (e) => cb(e.payload));
}
