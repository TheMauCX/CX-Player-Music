/**
 * Wrappers tipados de invocación de comandos y suscripción a eventos Tauri (`docs/contracts/ipc.md`).
 * Es la ÚNICA frontera del frontend que interactúa con `@tauri-apps/api`.
 * En entornos navegador/Vitest (`!isTauri()`), proporciona un fallback reactivo con datos mock.
 */

import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import pkg from '../../../package.json';

import { MOCK_PLAYLISTS, MOCK_ROOTS, MOCK_TRACKS, queryMockTracks } from '../mock/data';
import {
  DEFAULT_SETTINGS,
  IPC_EVENTS,
  type AbLoop,
  type AlbumSummary,
  type ArtistSummary,
  type AudioDeviceInfo,
  type BackupRestoreResult,
  type CatalogCheckResult,
  type CatalogSyncProgressEvent,
  type FolderNode,
  type LibraryScanEvent,
  type LinkPlatform,
  type LyricsData,
  type PlayerErrorEvent,
  type PlayerPositionEvent,
  type PackProgressEvent,
  type PlayerStateEvent,
  type Playlist,
  type QueueAddMode,
  type QueueState,
  type RepeatMode,
  type Root,
  type RootKind,
  type Settings,
  type SmartPlaylistRules,
  type TrackDetail,
  type TrackLink,
  type TrackPatch,
  type TracksQueryParams,
  type TracksQueryResult,
  type UiStyle,
  type UpdateInfo,
  type UpdateProgressEvent,
} from './types';

export function isTauri(): boolean {
  return (
    typeof window !== 'undefined' && ('__TAURI_INTERNALS__' in window || '__TAURI__' in window)
  );
}

/**
 * Convierte la ruta de una portada en disco a una URL cargable por el WebView (`cxcover://`).
 * Fuera de Tauri (navegador/tests) o con URLs ya resolubles devuelve la ruta tal cual.
 */
export function coverSrc(path: string | null | undefined): string | null {
  if (!path) return null;
  if (/^(https?:|data:|blob:|asset:)/i.test(path)) return path;
  if (!isTauri()) return path;
  // Las miniaturas viven en la caché como `<sha1>.jpg` y las sirve el esquema `cxcover://`.
  const name = path.split(/[\\/]/).pop() ?? '';
  if (/^[0-9a-f]{40}\.jpg$/i.test(name)) return convertFileSrc(name, 'cxcover');
  return convertFileSrc(path);
}

/**
 * Aplica la escala de la interfaz con el zoom nativo del WebView, de modo que el layout
 * siga ocupando toda la ventana (el `zoom` CSS en `<html>` deja huecos a la derecha/abajo).
 */
export async function applyUiScale(scale: number): Promise<void> {
  const clamped = Number.isFinite(scale) ? Math.min(2, Math.max(0.5, scale)) : 1;
  if (!isTauri()) return;
  try {
    await getCurrentWebview().setZoom(clamped);
  } catch (err) {
    console.error('No se pudo aplicar la escala de interfaz:', err);
  }
}

// ---------------------------------------------------------------------------
// Fallback reactivo en memoria para entorno navegador y tests
// ---------------------------------------------------------------------------

type EventListener<T> = (payload: T) => void;

class MockEventBus {
  private listeners: Map<string, Set<EventListener<unknown>>> = new Map();

  on<T>(event: string, cb: EventListener<T>): UnlistenFn {
    if (!this.listeners.has(event)) {
      this.listeners.set(event, new Set());
    }
    const set = this.listeners.get(event)!;
    const handler = cb as EventListener<unknown>;
    set.add(handler);
    return () => {
      set.delete(handler);
    };
  }

  emit<T>(event: string, payload: T): void {
    const set = this.listeners.get(event);
    if (set) {
      for (const cb of Array.from(set)) {
        cb(payload);
      }
    }
  }

  clear(): void {
    this.listeners.clear();
  }
}

export const mockBus = new MockEventBus();

let mockRoots: Root[] = [...MOCK_ROOTS];
let mockPlaylists: Playlist[] = [...MOCK_PLAYLISTS];
let mockSettings: Settings = { ...DEFAULT_SETTINGS };
let mockVizEnabled = true;

const DEFAULT_MOCK_UPDATE_INFO: UpdateInfo = {
  available: false,
  currentVersion: pkg.version,
  version: null,
  body: null,
  date: null,
};
let mockUpdateInfo: UpdateInfo = { ...DEFAULT_MOCK_UPDATE_INFO };

const DEFAULT_MOCK_CATALOG_CHECK: CatalogCheckResult = {
  manifestName: "CX's Originals — MauCX",
  updatedAt: 1733000000,
  totalTracks: 12,
  newOrUpdatedTracks: 0,
  pendingBytes: 0,
  pendingKeys: [],
  upToDate: true,
};
let mockCatalogCheckResult: CatalogCheckResult = { ...DEFAULT_MOCK_CATALOG_CHECK, pendingKeys: [] };
let mockCatalogCheckError: string | null = null;
let mockCatalogSyncError: string | null = null;

const mockQueue: QueueState = {
  trackIds: MOCK_TRACKS.slice(0, 10).map((t) => t.id),
  originalTrackIds: MOCK_TRACKS.slice(0, 10).map((t) => t.id),
  currentIndex: 0,
  repeat: 'off',
  shuffle: false,
  repeatN: null,
  lastInsertedIndex: null,
};

/** Mock de `queue_set_repeat_n` (misma regla que `QueueManager::set_repeat_n`). */
export function mockQueueSetRepeatN(count: number | null): QueueState {
  const hasCurrent =
    mockQueue.currentIndex !== null && mockQueue.currentIndex < mockQueue.trackIds.length;
  mockQueue.repeatN = count !== null && count > 0 && hasCurrent ? count : null;
  return { ...mockQueue };
}

const mockPlayerState: PlayerStateEvent = {
  status: 'stopped',
  trackId: mockQueue.trackIds[0] ?? null,
  durationMs: 240000,
  volume: 1.0,
};

// ---------------------------------------------------------------------------
// Biblioteca (library)
// ---------------------------------------------------------------------------

export async function libraryAddRoot(path: string, kind: RootKind): Promise<Root> {
  if (!isTauri()) {
    const newRoot: Root = {
      id: Date.now(),
      path,
      kind,
      addedAt: Math.floor(Date.now() / 1000),
    };
    mockRoots.push(newRoot);
    mockBus.emit<LibraryScanEvent>(IPC_EVENTS.LIBRARY_SCAN, {
      rootId: newRoot.id,
      scanned: 10,
      total: 10,
      phase: 'done',
    });
    return newRoot;
  }
  return invoke<Root>('library_add_root', { path, kind });
}

export async function libraryRemoveRoot(id: number): Promise<void> {
  if (!isTauri()) {
    mockRoots = mockRoots.filter((r) => r.id !== id);
    return;
  }
  return invoke<void>('library_remove_root', { id });
}

export async function libraryListRoots(): Promise<Root[]> {
  if (!isTauri()) {
    return [...mockRoots];
  }
  return invoke<Root[]>('library_list_roots');
}

export async function libraryRescan(rootId?: number): Promise<void> {
  if (!isTauri()) {
    const targetId = rootId ?? mockRoots[0]?.id ?? 1;
    mockBus.emit<LibraryScanEvent>(IPC_EVENTS.LIBRARY_SCAN, {
      rootId: targetId,
      scanned: 0,
      total: 10,
      phase: 'listing',
    });
    mockBus.emit<LibraryScanEvent>(IPC_EVENTS.LIBRARY_SCAN, {
      rootId: targetId,
      scanned: 10,
      total: 10,
      phase: 'done',
    });
    return;
  }
  return invoke<void>('library_rescan', { rootId });
}

export async function pickFolderDialog(): Promise<string | null> {
  if (!isTauri()) {
    return 'C:\\Users\\MauCX\\Music';
  }
  try {
    // El plugin dialog de Tauri 2 exige los argumentos anidados bajo `options`.
    const selected = await invoke<string | null>('plugin:dialog|open', {
      options: { directory: true, multiple: false },
    });
    return selected;
  } catch (err) {
    console.error('Error al abrir el selector de carpeta:', err);
    return null;
  }
}

export interface FileDialogFilter {
  name: string;
  extensions: string[];
}

export async function pickOpenFile(filters?: FileDialogFilter[]): Promise<string | null> {
  if (!isTauri()) {
    const ext = filters?.[0]?.extensions?.[0] ?? 'json';
    return `C:\\Users\\MauCX\\Music\\backup.${ext}`;
  }
  try {
    const selected = await invoke<string | null>('plugin:dialog|open', {
      options: { directory: false, multiple: false, filters },
    });
    return selected;
  } catch (err) {
    console.error('Error al abrir el selector de archivo:', err);
    return null;
  }
}

export async function pickOpenFiles(filters?: FileDialogFilter[]): Promise<string[]> {
  if (!isTauri()) {
    return [];
  }
  try {
    const selected = await invoke<string[] | string | null>('plugin:dialog|open', {
      options: { directory: false, multiple: true, filters },
    });
    if (Array.isArray(selected)) return selected;
    if (typeof selected === 'string') return [selected];
    return [];
  } catch (err) {
    console.error('Error al abrir el selector de archivos:', err);
    return [];
  }
}

export async function pickSaveFile(
  defaultPath?: string,
  filters?: FileDialogFilter[],
): Promise<string | null> {
  if (!isTauri()) {
    if (defaultPath) return defaultPath;
    const ext = filters?.[0]?.extensions?.[0] ?? 'json';
    return `C:\\Users\\MauCX\\Music\\export.${ext}`;
  }
  try {
    const selected = await invoke<string | null>('plugin:dialog|save', {
      options: { defaultPath, filters },
    });
    return selected;
  } catch (err) {
    console.error('Error al abrir el diálogo de guardado:', err);
    return null;
  }
}

export async function libraryListAlbums(): Promise<AlbumSummary[]> {
  if (!isTauri()) {
    const map = new Map<string, AlbumSummary>();
    for (const t of MOCK_TRACKS) {
      const albumName = t.album ?? 'Unknown Album';
      const existing = map.get(albumName);
      if (!existing) {
        map.set(albumName, {
          album: albumName,
          albumArtist: t.albumArtist ?? t.artist,
          year: t.year,
          trackCount: 1,
          durationMs: t.durationMs ?? 0,
          artworkPath: t.artworkPath,
          dominantColor: t.dominantColor,
        });
      } else {
        existing.trackCount += 1;
        existing.durationMs += t.durationMs ?? 0;
      }
    }
    return Array.from(map.values());
  }
  return invoke<AlbumSummary[]>('library_list_albums');
}

export async function libraryListArtists(): Promise<ArtistSummary[]> {
  if (!isTauri()) {
    const map = new Map<string, ArtistSummary>();
    for (const t of MOCK_TRACKS) {
      const artistName = t.artist ?? 'Unknown Artist';
      const existing = map.get(artistName);
      if (!existing) {
        map.set(artistName, {
          artist: artistName,
          albumCount: 1,
          trackCount: 1,
          durationMs: t.durationMs ?? 0,
          artworkPath: t.artworkPath,
        });
      } else {
        existing.trackCount += 1;
        existing.durationMs += t.durationMs ?? 0;
      }
    }
    return Array.from(map.values());
  }
  return invoke<ArtistSummary[]>('library_list_artists');
}

/** Exporta una biblioteca (música, metadatos e imágenes de álbum/artista) a un ZIP. */
export async function libraryExportPack(rootId: number, targetPath: string): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('library_export_pack', { rootId, targetPath });
}

/** Importa un paquete: lo extrae en `destDir`, lo añade como biblioteca y restaura metadatos. */
export async function libraryImportPack(packPath: string, destDir: string): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('library_import_pack', { packPath, destDir });
}

export async function listenPackProgress(
  cb: (event: PackProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<PackProgressEvent>(IPC_EVENTS.PACK_PROGRESS, cb);
  }
  return listen<PackProgressEvent>(IPC_EVENTS.PACK_PROGRESS, (e) => cb(e.payload));
}

/** Asigna una portada propia a un álbum (no modifica la portada de sus pistas). */
export async function albumSetCover(album: string, imagePath: string): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('album_set_cover', { album, imagePath });
}

/** Asigna una imagen propia a un artista (no modifica la portada de sus pistas). */
export async function artistSetCover(artist: string, imagePath: string): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('artist_set_cover', { artist, imagePath });
}

export async function libraryListFolders(): Promise<FolderNode[]> {
  if (!isTauri()) {
    return [
      {
        path: 'C:\\Users\\MauCX\\Music\\Rock',
        name: 'Rock',
        rootKind: 'local',
        trackCount: 5,
      },
      {
        path: 'G:\\My Drive\\Music\\FLAC',
        name: 'FLAC',
        rootKind: 'drive',
        trackCount: 5,
      },
    ];
  }
  return invoke<FolderNode[]>('library_list_folders');
}

// ---------------------------------------------------------------------------
// Pistas (tracks)
// ---------------------------------------------------------------------------

/** Nombre de archivo sin carpeta ni extensión, usado como título cuando no hay etiqueta. */
export function fileStemFromPath(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf('.');
  return dot > 0 ? name.slice(0, dot) : name;
}

/** Garantiza un título visible: si la pista no tiene etiqueta `title`, usa el nombre del archivo. */
function withDisplayTitle<T extends { title: string | null; path: string }>(track: T): T {
  if (track.title && track.title.trim() !== '') return track;
  return { ...track, title: fileStemFromPath(track.path) };
}

export async function tracksQuery(params: TracksQueryParams): Promise<TracksQueryResult> {
  if (!isTauri()) {
    return queryMockTracks(params);
  }
  const result = await invoke<TracksQueryResult>('tracks_query', {
    ...params,
    params,
  });
  return { ...result, items: result.items.map(withDisplayTitle) };
}

export async function trackGet(id: number): Promise<TrackDetail> {
  if (!isTauri()) {
    const found = MOCK_TRACKS.find((t) => t.id === id) ?? MOCK_TRACKS[0];
    return {
      ...found,
      size: 1024 * 1024 * 8,
      mtime: 1700000000,
      sampleRate: 44100,
      bitrate: 320,
      codec: 'mp3',
      replaygainDb: -1.2,
      rootKind: 'local',
      links: [],
    };
  }
  return withDisplayTitle(await invoke<TrackDetail>('track_get', { id }));
}

export async function trackUpdate(
  id: number,
  patch: TrackPatch,
  writeToFile = false,
): Promise<TrackDetail> {
  if (!isTauri()) {
    const detail = await trackGet(id);
    return {
      ...detail,
      title: patch.title !== undefined ? patch.title : detail.title,
      artist: patch.artist !== undefined ? patch.artist : detail.artist,
      album: patch.album !== undefined ? patch.album : detail.album,
      genre: patch.genre !== undefined ? patch.genre : detail.genre,
      year: patch.year !== undefined ? patch.year : detail.year,
      trackNo: patch.trackNo !== undefined ? patch.trackNo : detail.trackNo,
      discNo: patch.discNo !== undefined ? patch.discNo : detail.discNo,
    };
  }
  return withDisplayTitle(await invoke<TrackDetail>('track_update', { id, patch, writeToFile }));
}

export async function trackBatchUpdate(
  ids: number[],
  patch: TrackPatch,
  writeToFile = false,
): Promise<number> {
  if (!isTauri()) {
    let count = 0;
    for (const t of MOCK_TRACKS) {
      if (ids.includes(t.id)) {
        if (patch.title !== undefined) t.title = patch.title;
        if (patch.artist !== undefined) t.artist = patch.artist;
        if (patch.album !== undefined) t.album = patch.album;
        if (patch.genre !== undefined) t.genre = patch.genre;
        if (patch.year !== undefined) t.year = patch.year;
        count++;
      }
    }
    return count;
  }
  return invoke<number>('track_batch_update', { ids, patch, writeToFile });
}

export async function trackGetLyrics(id: number, fetchOnline?: boolean): Promise<LyricsData> {
  if (!isTauri()) {
    return {
      trackId: id,
      syncedLrc:
        '[00:00.00]CX Player - Instrumental\n[00:15.00]Verse 1 starts here\n[00:30.00]Chorus vibes',
      plainText: 'CX Player - Instrumental\nVerse 1 starts here\nChorus vibes',
      source: 'local',
    };
  }
  return invoke<LyricsData>('track_get_lyrics', { id, fetchOnline });
}

export async function trackSaveLyrics(
  id: number,
  syncedLrc: string | null,
  plainText: string | null,
): Promise<LyricsData> {
  if (!isTauri()) {
    return {
      trackId: id,
      syncedLrc,
      plainText,
      source: 'local',
    };
  }
  return invoke<LyricsData>('track_save_lyrics', { id, syncedLrc, plainText });
}

export async function trackGetWaveform(id: number): Promise<number[]> {
  if (!isTauri()) {
    return Array.from({ length: 128 }, (_, i) => Math.abs(Math.sin(i / 10)) * 0.8 + 0.1);
  }
  return invoke<number[]>('track_get_waveform', { id });
}

export async function trackSetCover(
  id: number,
  opts: {
    imagePath?: string;
    imageBytesB64?: string;
    writeToFile?: boolean;
  },
): Promise<TrackDetail> {
  if (!isTauri()) {
    const detail = await trackGet(id);
    return {
      ...detail,
      artworkPath: opts.imagePath ?? '/covers/custom.jpg',
    };
  }
  return withDisplayTitle(
    await invoke<TrackDetail>('track_set_cover', {
      id,
      imagePath: opts.imagePath,
      imageBytesB64: opts.imageBytesB64,
      writeToFile: opts.writeToFile ?? false,
    }),
  );
}

export async function trackSetLinks(
  id: number,
  links: TrackLink[],
  writeToFile = false,
): Promise<TrackDetail> {
  if (!isTauri()) {
    const detail = await trackGet(id);
    return {
      ...detail,
      links,
    };
  }
  return withDisplayTitle(await invoke<TrackDetail>('track_set_links', { id, links, writeToFile }));
}

/**
 * Detecta automáticamente la plataforma musical en función del dominio de la URL.
 * Reconoce YouTube, SoundCloud, Bandcamp y Spotify; el resto se clasifica como 'other'.
 */
export function detectLinkPlatform(url: string): LinkPlatform {
  try {
    const trimmed = url.trim();
    if (!trimmed) return 'other';
    const parsed = new URL(
      trimmed.startsWith('http://') || trimmed.startsWith('https://')
        ? trimmed
        : `https://${trimmed}`,
    );
    const host = parsed.hostname.toLowerCase();
    if (host === 'youtube.com' || host.endsWith('.youtube.com') || host === 'youtu.be') {
      return 'youtube';
    }
    if (host === 'soundcloud.com' || host.endsWith('.soundcloud.com')) {
      return 'soundcloud';
    }
    if (host === 'bandcamp.com' || host.endsWith('.bandcamp.com')) {
      return 'bandcamp';
    }
    if (host === 'open.spotify.com' || host === 'spotify.com' || host.endsWith('.spotify.com')) {
      return 'spotify';
    }
  } catch {
    // Si la URL no puede parsearse
  }
  return 'other';
}

/**
 * Abre de forma segura una URL externa en el navegador predeterminado del sistema.
 * Valida estrictamente que comience por 'https://' o 'http://' para evitar ejecución de esquemas arbitrarios.
 */
export async function openExternalUrl(url: string): Promise<void> {
  const trimmed = (url || '').trim();
  if (!trimmed.startsWith('https://') && !trimmed.startsWith('http://')) {
    throw new Error('La URL debe comenzar por https:// o http://');
  }
  try {
    new URL(trimmed);
  } catch {
    throw new Error('URL no válida');
  }

  if (!isTauri()) {
    if (typeof window !== 'undefined') {
      window.open(trimmed, '_blank', 'noopener,noreferrer');
    }
    return;
  }

  try {
    await invoke('plugin:opener|open_url', { url: trimmed });
  } catch {
    await invoke('plugin:opener|open', { path: trimmed });
  }
}

export async function trackSetFavorite(id: number, value: boolean): Promise<void> {
  if (!isTauri()) {
    const item = MOCK_TRACKS.find((t) => t.id === id);
    if (item) {
      item.favorite = value;
    }
    return;
  }
  return invoke<void>('track_set_favorite', { id, value });
}

// ---------------------------------------------------------------------------
// Reproductor (player)
// ---------------------------------------------------------------------------

export async function playerPlayTracks(trackIds: number[], startIndex = 0): Promise<void> {
  if (!isTauri()) {
    const clampedIndex = Math.min(startIndex, Math.max(0, trackIds.length - 1));
    mockQueue.trackIds = [...trackIds];
    mockQueue.originalTrackIds = [...trackIds];
    mockQueue.currentIndex = clampedIndex;
    // Una cola nueva descarta la repetición y la cadena de inserciones de la anterior.
    mockQueue.repeatN = null;
    mockQueue.lastInsertedIndex = null;
    mockPlayerState.status = 'playing';
    mockPlayerState.trackId = trackIds[clampedIndex] ?? null;

    mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, { ...mockQueue });
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, { ...mockPlayerState });
    return;
  }
  return invoke<void>('player_play_tracks', { trackIds, startIndex });
}

export async function playerToggle(): Promise<void> {
  if (!isTauri()) {
    mockPlayerState.status = mockPlayerState.status === 'playing' ? 'paused' : 'playing';
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, { ...mockPlayerState });
    return;
  }
  return invoke<void>('player_toggle');
}

export async function playerNext(): Promise<void> {
  if (!isTauri()) {
    // Saltar de pista cancela `repeatN` (como `QueueManager::next_manual`).
    mockQueue.repeatN = null;
    if (mockQueue.currentIndex !== null && mockQueue.currentIndex + 1 < mockQueue.trackIds.length) {
      mockQueue.currentIndex += 1;
      mockPlayerState.trackId = mockQueue.trackIds[mockQueue.currentIndex];
      mockPlayerState.status = 'playing';
    } else if (mockQueue.repeat === 'all' && mockQueue.trackIds.length > 0) {
      mockQueue.lastInsertedIndex = null;
      mockQueue.currentIndex = 0;
      mockPlayerState.trackId = mockQueue.trackIds[0];
      mockPlayerState.status = 'playing';
    } else {
      mockPlayerState.status = 'stopped';
    }
    mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, { ...mockQueue });
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, { ...mockPlayerState });
    return;
  }
  return invoke<void>('player_next');
}

export async function playerPrev(): Promise<void> {
  if (!isTauri()) {
    if (mockQueue.currentIndex !== null && mockQueue.currentIndex > 0) {
      mockQueue.repeatN = null;
      mockQueue.currentIndex -= 1;
      mockPlayerState.trackId = mockQueue.trackIds[mockQueue.currentIndex];
      mockPlayerState.status = 'playing';
    } else {
      mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs: 0 });
    }
    mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, { ...mockQueue });
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, { ...mockPlayerState });
    return;
  }
  return invoke<void>('player_prev');
}

export async function playerStop(): Promise<void> {
  if (!isTauri()) {
    mockPlayerState.status = 'stopped';
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, { ...mockPlayerState });
    mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs: 0 });
    return;
  }
  return invoke<void>('player_stop');
}

export async function playerSeek(positionMs: number): Promise<void> {
  if (!isTauri()) {
    mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs });
    return;
  }
  // El backend espera `u64`: serde rechaza flotantes (p. ej. 12345.6 desde la barra).
  return invoke<void>('player_seek', { positionMs: toWholeMs(positionMs) });
}

/** Convierte milisegundos arbitrarios a un entero no negativo apto para `u64` en Rust. */
function toWholeMs(ms: number): number {
  return Number.isFinite(ms) ? Math.max(0, Math.round(ms)) : 0;
}

export async function playerSetVolume(volume: number): Promise<void> {
  const clamped = Math.max(0, Math.min(1, volume));
  if (!isTauri()) {
    mockPlayerState.volume = clamped;
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, { ...mockPlayerState });
    return;
  }
  return invoke<void>('player_set_volume', { volume: clamped });
}

export async function playerSetAbLoop(
  startMs: number | null,
  endMs: number | null,
  active: boolean,
): Promise<AbLoop> {
  if (!isTauri()) {
    return { startMs, endMs, active };
  }
  return invoke<AbLoop>('player_set_ab_loop', {
    startMs: startMs === null ? null : toWholeMs(startMs),
    endMs: endMs === null ? null : toWholeMs(endMs),
    active,
  });
}

export async function playerSetSleepTimer(minutes: number | null): Promise<number | null> {
  if (!isTauri()) {
    return minutes && minutes > 0 ? minutes * 60 : null;
  }
  return invoke<number | null>('player_set_sleep_timer', { minutes });
}

export async function playerListDevices(): Promise<AudioDeviceInfo[]> {
  if (!isTauri()) {
    return [{ name: 'Default Audio Device', isDefault: true }];
  }
  return invoke<AudioDeviceInfo[]>('player_list_devices');
}

export async function playerSetDevice(name: string | null): Promise<void> {
  if (!isTauri()) {
    mockSettings.audioDevice = name;
    return;
  }
  return invoke<void>('player_set_device', { name });
}

const activeVizConsumers = new Set<string>();

export function getMockVizEnabled(): boolean {
  return mockVizEnabled;
}

export function getActiveVizConsumersCount(): number {
  return activeVizConsumers.size;
}

export function resetVizConsumers(): void {
  activeVizConsumers.clear();
}

/**
 * Registra un consumidor del análisis espectral FFT mediante conteo de referencias.
 * Activa `viz_set_enabled(true)` en el primer consumidor y `viz_set_enabled(false)`
 * únicamente cuando todos los consumidores han liberado su suscripción.
 */
export async function vizAcquire(consumerId: string): Promise<() => void> {
  const wasEmpty = activeVizConsumers.size === 0;
  activeVizConsumers.add(consumerId);
  if (wasEmpty) {
    await vizSetEnabled(true);
  }
  let released = false;
  return () => {
    if (released) return;
    released = true;
    activeVizConsumers.delete(consumerId);
    if (activeVizConsumers.size === 0) {
      void vizSetEnabled(false);
    }
  };
}

export async function vizSetEnabled(enabled: boolean): Promise<void> {
  mockVizEnabled = enabled;
  if (!enabled) {
    activeVizConsumers.clear();
  }
  if (!isTauri()) {
    return;
  }
  return invoke<void>('viz_set_enabled', { enabled });
}

// ---------------------------------------------------------------------------
// Cola (queue)
// ---------------------------------------------------------------------------

export async function queueGet(): Promise<QueueState> {
  if (!isTauri()) {
    return { ...mockQueue };
  }
  return invoke<QueueState>('queue_get');
}

export async function queueAdd(trackIds: number[], mode: QueueAddMode): Promise<QueueState> {
  if (!isTauri()) {
    mockQueueAdd(trackIds, mode);
    mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, { ...mockQueue });
    return { ...mockQueue };
  }
  return invoke<QueueState>('queue_add', { trackIds, mode });
}

/** Mock de `QueueManager::add`: `end`, `next` y `afterLastInserted` (inserción encadenada). */
function mockQueueAdd(trackIds: number[], mode: QueueAddMode): void {
  if (trackIds.length === 0) return;
  if (mode === 'end') {
    mockQueue.trackIds.push(...trackIds);
    mockQueue.originalTrackIds.push(...trackIds);
    return;
  }
  const len = mockQueue.trackIds.length;
  const current =
    mockQueue.currentIndex !== null && mockQueue.currentIndex < len ? mockQueue.currentIndex : null;
  const last = mockQueue.lastInsertedIndex ?? null;
  const chained =
    mode === 'afterLastInserted' &&
    last !== null &&
    last < len &&
    (current === null || last >= current)
      ? last
      : null;
  const insertPos = chained !== null ? chained + 1 : current !== null ? current + 1 : 0;
  const origInSync = !mockQueue.shuffle && mockQueue.originalTrackIds.length === len;
  mockQueue.trackIds.splice(insertPos, 0, ...trackIds);
  if (origInSync) {
    mockQueue.originalTrackIds.splice(insertPos, 0, ...trackIds);
  } else {
    mockQueue.originalTrackIds.push(...trackIds);
  }
  mockQueue.lastInsertedIndex = insertPos + trackIds.length - 1;
}

export async function queueRemove(index: number): Promise<QueueState> {
  if (!isTauri()) {
    if (index >= 0 && index < mockQueue.trackIds.length) {
      mockQueue.trackIds.splice(index, 1);
      const last = mockQueue.lastInsertedIndex ?? null;
      if (last !== null) {
        mockQueue.lastInsertedIndex =
          mockQueue.trackIds.length === 0
            ? null
            : index < last
              ? last - 1
              : index === last
                ? last > 0
                  ? last - 1
                  : null
                : last;
      }
      if (mockQueue.currentIndex !== null && index < mockQueue.currentIndex) {
        mockQueue.currentIndex -= 1;
      } else if (mockQueue.currentIndex === index) {
        mockQueue.repeatN = null;
      }
    }
    mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, { ...mockQueue });
    return { ...mockQueue };
  }
  return invoke<QueueState>('queue_remove', { index });
}

export async function queueMove(from: number, to: number): Promise<QueueState> {
  if (!isTauri()) {
    if (
      from >= 0 &&
      from < mockQueue.trackIds.length &&
      to >= 0 &&
      to < mockQueue.trackIds.length
    ) {
      const item = mockQueue.trackIds.splice(from, 1)[0];
      mockQueue.trackIds.splice(to, 0, item);
      if (mockQueue.currentIndex === from) {
        mockQueue.currentIndex = to;
      }
      const last = mockQueue.lastInsertedIndex ?? null;
      if (last !== null) {
        mockQueue.lastInsertedIndex =
          last === from
            ? to
            : from < last && to >= last
              ? last - 1
              : from > last && to <= last
                ? last + 1
                : last;
      }
    }
    mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, { ...mockQueue });
    return { ...mockQueue };
  }
  return invoke<QueueState>('queue_move', { from, to });
}

export async function queueSetRepeat(mode: RepeatMode): Promise<QueueState> {
  if (!isTauri()) {
    mockQueue.repeat = mode;
    mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, { ...mockQueue });
    return { ...mockQueue };
  }
  return invoke<QueueState>('queue_set_repeat', { mode });
}

export async function queueSetShuffle(enabled: boolean): Promise<QueueState> {
  if (!isTauri()) {
    mockQueue.shuffle = enabled;
    if (enabled) {
      mockQueue.trackIds = [...mockQueue.trackIds].reverse();
    } else {
      mockQueue.trackIds = [...mockQueue.originalTrackIds];
    }
    mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, { ...mockQueue });
    return { ...mockQueue };
  }
  return invoke<QueueState>('queue_set_shuffle', { enabled });
}

// ---------------------------------------------------------------------------
// Listas de reproducción (playlists)
// ---------------------------------------------------------------------------

export async function playlistList(): Promise<Playlist[]> {
  if (!isTauri()) {
    return [...mockPlaylists];
  }
  return invoke<Playlist[]>('playlist_list');
}

export async function playlistCreate(name: string): Promise<Playlist> {
  if (!isTauri()) {
    const p: Playlist = {
      id: Date.now(),
      name,
      rulesJson: null,
      createdAt: Date.now(),
      position: mockPlaylists.length + 1,
      trackCount: 0,
    };
    mockPlaylists.push(p);
    return p;
  }
  return invoke<Playlist>('playlist_create', { name });
}

export async function playlistCreateSmart(
  name: string,
  rules: SmartPlaylistRules,
  folderName?: string | null,
): Promise<Playlist> {
  if (!isTauri()) {
    const p: Playlist = {
      id: Date.now(),
      name,
      rulesJson: JSON.stringify(rules),
      createdAt: Date.now(),
      position: mockPlaylists.length + 1,
      trackCount: 0,
      folderName: folderName ?? null,
    };
    mockPlaylists.push(p);
    return p;
  }
  return invoke<Playlist>('playlist_create_smart', { name, rules, folderName });
}

export async function playlistUpdateSmart(
  id: number,
  name: string,
  rules: SmartPlaylistRules,
  folderName?: string | null,
): Promise<Playlist> {
  if (!isTauri()) {
    const item = mockPlaylists.find((p) => p.id === id);
    if (item) {
      item.name = name;
      item.rulesJson = JSON.stringify(rules);
      if (folderName !== undefined) item.folderName = folderName;
      return { ...item };
    }
    throw new Error(`Playlist ${id} not found`);
  }
  return invoke<Playlist>('playlist_update_smart', { id, name, rules, folderName });
}

export async function playlistSetFolder(id: number, folderName: string | null): Promise<Playlist> {
  if (!isTauri()) {
    const item = mockPlaylists.find((p) => p.id === id);
    if (item) {
      item.folderName = folderName;
      return { ...item };
    }
    throw new Error(`Playlist ${id} not found`);
  }
  return invoke<Playlist>('playlist_set_folder', { id, folderName });
}

export async function playlistRename(id: number, name: string): Promise<Playlist> {
  if (!isTauri()) {
    const item = mockPlaylists.find((p) => p.id === id);
    if (item) {
      item.name = name;
      return { ...item };
    }
    throw new Error(`Playlist ${id} not found`);
  }
  return invoke<Playlist>('playlist_rename', { id, name });
}

export async function playlistDelete(id: number): Promise<void> {
  if (!isTauri()) {
    mockPlaylists = mockPlaylists.filter((p) => p.id !== id);
    return;
  }
  return invoke<void>('playlist_delete', { id });
}

export async function playlistAddTracks(playlistId: number, trackIds: number[]): Promise<void> {
  if (!isTauri()) {
    const item = mockPlaylists.find((p) => p.id === playlistId);
    if (item) {
      item.trackCount += trackIds.length;
    }
    return;
  }
  return invoke<void>('playlist_add_tracks', { playlistId, trackIds });
}

export async function playlistRemoveTracks(playlistId: number, trackIds: number[]): Promise<void> {
  if (!isTauri()) {
    const item = mockPlaylists.find((p) => p.id === playlistId);
    if (item) {
      item.trackCount = Math.max(0, item.trackCount - trackIds.length);
    }
    return;
  }
  return invoke<void>('playlist_remove_tracks', { playlistId, trackIds });
}

export async function playlistMoveTrack(
  playlistId: number,
  trackId: number,
  newPosition: number,
): Promise<void> {
  if (!isTauri()) {
    return;
  }
  return invoke<void>('playlist_move_track', { playlistId, trackId, newPosition });
}

export async function playlistExportM3u8(id: number, targetPath: string): Promise<string> {
  if (!isTauri()) {
    return targetPath;
  }
  return invoke<string>('playlist_export_m3u8', { id, targetPath });
}

export async function playlistImportM3u8(sourcePath: string, name?: string): Promise<Playlist> {
  if (!isTauri()) {
    const p: Playlist = {
      id: Date.now(),
      name: name ?? 'Imported Playlist',
      rulesJson: null,
      createdAt: Date.now(),
      position: mockPlaylists.length + 1,
      trackCount: 3,
    };
    mockPlaylists.push(p);
    return p;
  }
  return invoke<Playlist>('playlist_import_m3u8', { sourcePath, name });
}

// ---------------------------------------------------------------------------
// Backup y Ventana (Fase 2)
// ---------------------------------------------------------------------------

export async function backupExportJson(targetPath: string): Promise<string> {
  if (!isTauri()) {
    return targetPath;
  }
  return invoke<string>('backup_export_json', { targetPath });
}

export async function backupImportJson(sourcePath: string): Promise<BackupRestoreResult> {
  if (!isTauri()) {
    return { importedPlaylists: 1, updatedTracks: 5 };
  }
  return invoke<BackupRestoreResult>('backup_import_json', { sourcePath });
}

export async function windowSetMiniMode(enabled: boolean, alwaysOnTop?: boolean): Promise<void> {
  if (!isTauri()) {
    return;
  }
  return invoke<void>('window_set_mini_mode', { enabled, alwaysOnTop });
}

// ---------------------------------------------------------------------------
// Actualizador automático (updater)
// ---------------------------------------------------------------------------

/** Configura la respuesta mock de `appCheckUpdate()` para tests y entorno navegador. */
export function setMockUpdateInfo(info: UpdateInfo | null): void {
  mockUpdateInfo = info ? { ...info } : { ...DEFAULT_MOCK_UPDATE_INFO };
}

export async function appCheckUpdate(): Promise<UpdateInfo> {
  if (!isTauri()) {
    return { ...mockUpdateInfo };
  }
  return invoke<UpdateInfo>('app_check_update');
}

export async function appInstallUpdate(): Promise<void> {
  if (!isTauri()) {
    const totalBytes = 10_000_000;
    mockBus.emit<UpdateProgressEvent>(IPC_EVENTS.UPDATE_PROGRESS, {
      stage: 'downloading',
      downloadedBytes: 2_500_000,
      totalBytes,
      percent: 25,
      message: null,
    });
    mockBus.emit<UpdateProgressEvent>(IPC_EVENTS.UPDATE_PROGRESS, {
      stage: 'downloading',
      downloadedBytes: totalBytes,
      totalBytes,
      percent: 100,
      message: null,
    });
    mockBus.emit<UpdateProgressEvent>(IPC_EVENTS.UPDATE_PROGRESS, {
      stage: 'installing',
      downloadedBytes: totalBytes,
      totalBytes,
      percent: 100,
      message: null,
    });
    mockBus.emit<UpdateProgressEvent>(IPC_EVENTS.UPDATE_PROGRESS, {
      stage: 'restarting',
      downloadedBytes: totalBytes,
      totalBytes,
      percent: 100,
      message: null,
    });
    return;
  }
  return invoke<void>('app_install_update');
}

// ---------------------------------------------------------------------------
// Ajustes (settings)
// ---------------------------------------------------------------------------

function normalizeUiStyle(style: UiStyle | undefined): UiStyle {
  if (style === 'neumorphic' || style === 'retro-jp' || style === 'bw') {
    return style;
  }
  return 'neumorphic';
}

export async function settingsGet(): Promise<Settings> {
  if (!isTauri()) {
    return {
      ...DEFAULT_SETTINGS,
      ...mockSettings,
      uiStyle: normalizeUiStyle(mockSettings.uiStyle),
    };
  }
  return invoke<Settings>('settings_get');
}

export async function settingsSet(settings: Settings): Promise<Settings> {
  if (!isTauri()) {
    mockSettings = {
      ...DEFAULT_SETTINGS,
      ...settings,
      uiStyle: normalizeUiStyle(settings.uiStyle),
    };
    return { ...mockSettings };
  }
  return invoke<Settings>('settings_set', { settings });
}

// ---------------------------------------------------------------------------
// Suscripción a eventos tipados (listen)
// ---------------------------------------------------------------------------

export async function listenPlayerState(
  cb: (event: PlayerStateEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, cb);
  }
  return listen<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, (e) => cb(e.payload));
}

export async function listenPlayerPosition(
  cb: (event: PlayerPositionEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, cb);
  }
  return listen<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, (e) => cb(e.payload));
}

export async function listenPlayerError(
  cb: (event: PlayerErrorEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<PlayerErrorEvent>(IPC_EVENTS.PLAYER_ERROR, cb);
  }
  return listen<PlayerErrorEvent>(IPC_EVENTS.PLAYER_ERROR, (e) => cb(e.payload));
}

export async function listenQueueChanged(cb: (event: QueueState) => void): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<QueueState>(IPC_EVENTS.QUEUE_CHANGED, cb);
  }
  return listen<QueueState>(IPC_EVENTS.QUEUE_CHANGED, (e) => cb(e.payload));
}

export async function listenLibraryScan(
  cb: (event: LibraryScanEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<LibraryScanEvent>(IPC_EVENTS.LIBRARY_SCAN, cb);
  }
  return listen<LibraryScanEvent>(IPC_EVENTS.LIBRARY_SCAN, (e) => cb(e.payload));
}

export async function listenVizBands(cb: (bands: number[]) => void): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<number[]>(IPC_EVENTS.VIZ_BANDS, cb);
  }
  return listen<number[]>(IPC_EVENTS.VIZ_BANDS, (e) => cb(e.payload));
}

export async function listenFileDrop(cb: (paths: string[]) => void): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<string[]>('os://file-drop', cb);
  }
  const { getCurrentWebview } = await import('@tauri-apps/api/webview');
  return getCurrentWebview().onDragDropEvent((event) => {
    if (event.payload.type === 'drop') {
      cb(event.payload.paths);
    }
  });
}

/** El backend minimizó la ventana principal y la convirtió en mini-player. */
export async function listenEnterMiniMode(cb: () => void): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<void>(IPC_EVENTS.ENTER_MINI_MODE, cb);
  }
  return listen<void>(IPC_EVENTS.ENTER_MINI_MODE, () => cb());
}

/** La ventana mini-player se maximizó o restauró al reproductor completo. */
export async function listenExitMiniMode(cb: () => void): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<void>(IPC_EVENTS.EXIT_MINI_MODE, cb);
  }
  return listen<void>(IPC_EVENTS.EXIT_MINI_MODE, () => cb());
}

export async function listenCliFiles(cb: (paths: string[]) => void): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<string[]>('os://cli-files', cb);
  }
  return listen<string[]>('os://cli-files', (e) => cb(e.payload));
}

export async function listenUpdateProgress(
  cb: (payload: UpdateProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<UpdateProgressEvent>(IPC_EVENTS.UPDATE_PROGRESS, cb);
  }
  return listen<UpdateProgressEvent>(IPC_EVENTS.UPDATE_PROGRESS, (e) => cb(e.payload));
}

// ---------------------------------------------------------------------------
// Catálogo remoto sincronizable (WP36 / WP37)
// ---------------------------------------------------------------------------

export interface CatalogSyncOptions {
  urlOverride?: string | null;
  destDirOverride?: string | null;
}

/** Configura el resultado mock de `catalogCheck()` para pruebas y modo navegador. */
export function setMockCatalogCheckResult(result: CatalogCheckResult | null): void {
  mockCatalogCheckResult = result
    ? { ...result, pendingKeys: [...result.pendingKeys] }
    : { ...DEFAULT_MOCK_CATALOG_CHECK, pendingKeys: [] };
}

/** Configura errores simulados para `catalogCheck()` / `catalogSync()` en modo mock. */
export function setMockCatalogErrors(opts: {
  checkError?: string | null;
  syncError?: string | null;
}): void {
  if (opts.checkError !== undefined) mockCatalogCheckError = opts.checkError;
  if (opts.syncError !== undefined) mockCatalogSyncError = opts.syncError;
}

/** Restablece el estado mock del catálogo remoto. */
export function resetMockCatalog(): void {
  mockCatalogCheckResult = { ...DEFAULT_MOCK_CATALOG_CHECK, pendingKeys: [] };
  mockCatalogCheckError = null;
  mockCatalogSyncError = null;
}

export async function catalogCheck(urlOverride?: string | null): Promise<CatalogCheckResult> {
  if (!isTauri()) {
    if (mockCatalogCheckError) {
      throw new Error(mockCatalogCheckError);
    }
    return {
      ...mockCatalogCheckResult,
      pendingKeys: [...mockCatalogCheckResult.pendingKeys],
    };
  }
  return invoke<CatalogCheckResult>('catalog_check', {
    url: urlOverride ?? null,
  });
}

export async function catalogSync(options?: CatalogSyncOptions): Promise<void> {
  if (!isTauri()) {
    if (mockCatalogSyncError) {
      mockBus.emit<CatalogSyncProgressEvent>(IPC_EVENTS.CATALOG_SYNC, {
        phase: 'error',
        doneFiles: 0,
        totalFiles: mockCatalogCheckResult.newOrUpdatedTracks,
        downloadedBytes: 0,
        totalBytes: mockCatalogCheckResult.pendingBytes,
        currentFile: null,
        addedTracks: 0,
        message: mockCatalogSyncError,
      });
      throw new Error(mockCatalogSyncError);
    }

    const keys =
      mockCatalogCheckResult.pendingKeys.length > 0
        ? [...mockCatalogCheckResult.pendingKeys]
        : Array.from(
            { length: mockCatalogCheckResult.newOrUpdatedTracks },
            (_, idx) => `Originals/track-${idx + 1}.m4a`,
          );
    const totalFiles = keys.length;
    const totalBytes =
      mockCatalogCheckResult.pendingBytes > 0
        ? mockCatalogCheckResult.pendingBytes
        : totalFiles * 4_200_000;

    mockBus.emit<CatalogSyncProgressEvent>(IPC_EVENTS.CATALOG_SYNC, {
      phase: 'checking',
      doneFiles: 0,
      totalFiles,
      downloadedBytes: 0,
      totalBytes,
      currentFile: null,
      addedTracks: 0,
      message: null,
    });

    if (totalFiles > 0) {
      const perFileBytes = Math.floor(totalBytes / totalFiles);
      for (let i = 0; i < totalFiles; i++) {
        const downloadedBytes = i + 1 === totalFiles ? totalBytes : perFileBytes * (i + 1);
        mockBus.emit<CatalogSyncProgressEvent>(IPC_EVENTS.CATALOG_SYNC, {
          phase: 'downloading',
          doneFiles: i + 1,
          totalFiles,
          downloadedBytes,
          totalBytes,
          currentFile: keys[i],
          addedTracks: i,
          message: null,
        });
      }

      mockBus.emit<CatalogSyncProgressEvent>(IPC_EVENTS.CATALOG_SYNC, {
        phase: 'applying',
        doneFiles: totalFiles,
        totalFiles,
        downloadedBytes: totalBytes,
        totalBytes,
        currentFile: null,
        addedTracks: totalFiles,
        message: 'Indexando pistas en la biblioteca…',
      });

      const destPath =
        options?.destDirOverride?.trim() || 'C:\\Users\\MauCX\\AppData\\Local\\CXPlayer\\catalog';
      if (!mockRoots.some((r) => r.path === destPath)) {
        mockRoots.push({
          id: Date.now(),
          path: destPath,
          kind: 'local',
          addedAt: Math.floor(Date.now() / 1000),
        });
      }
    }

    mockCatalogCheckResult = {
      ...mockCatalogCheckResult,
      newOrUpdatedTracks: 0,
      pendingBytes: 0,
      pendingKeys: [],
      upToDate: true,
    };

    mockBus.emit<CatalogSyncProgressEvent>(IPC_EVENTS.CATALOG_SYNC, {
      phase: 'done',
      doneFiles: totalFiles,
      totalFiles,
      downloadedBytes: totalBytes,
      totalBytes,
      currentFile: null,
      addedTracks: totalFiles,
      message: totalFiles > 0 ? `${totalFiles} pistas sincronizadas` : 'Catálogo al día',
    });
    return;
  }

  return invoke<void>('catalog_sync', {
    url: options?.urlOverride ?? null,
    destDir: options?.destDirOverride ?? null,
  });
}

export async function onCatalogSync(
  cb: (event: CatalogSyncProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<CatalogSyncProgressEvent>(IPC_EVENTS.CATALOG_SYNC, cb);
  }
  return listen<CatalogSyncProgressEvent>(IPC_EVENTS.CATALOG_SYNC, (e) => cb(e.payload));
}
