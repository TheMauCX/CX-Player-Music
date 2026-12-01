# Contrato Congelado: Capa IPC y Tipos Compartidos (`ipc.md`)

> **Estado:** CONGELADO (WP01 + Extensión Fase 2 WP16 + Portadas propias de álbum/artista y evento de mini-player + Actualizador automático WP30, autorizados por el usuario).
> **Decisión sobre `tauri-specta`:** **NO se adopta `tauri-specta`**. Los tipos se mantienen sincronizados explícitamente entre `src-tauri/src/{error.rs, state.rs}` (con `#[serde(rename_all = "camelCase")]`) y `src/lib/ipc/types.ts` para evitar fricción de macros con Tauri 2 y dar visibilidad directa a todos los subagentes.
> **Frontera estricta:** Ningún archivo fuera de `src/lib/ipc/` puede importar `@tauri-apps/*`.

---

## 1. Modelo de Error (`AppError`)

Todos los comandos `#[tauri::command]` devuelven `Result<T, AppError>`. `AppError` se serializa siempre como objeto JSON plano `{ code, message }`.

### Códigos estándar (`ErrorCode`)
- `"IO_ERROR"` — fallo de lectura/escritura en sistema de archivos local o unidad virtual de Drive.
- `"OFFLINE_UNAVAILABLE"` — archivo en unidad de Google Drive no cacheado y sin conexión.
- `"DB_ERROR"` — fallo en SQLite o migraciones.
- `"NOT_FOUND"` — entidad inexistente (`root`, `track`, `playlist`).
- `"INVALID_INPUT"` — validación fallida (URL inválida, rango fuera de límites, ruta vacía).
- `"AUDIO_ERROR"` — fallo en decodificación o dispositivo de salida de audio.
- `"TAG_ERROR"` — fallo al leer o escribir metadatos/portadas con `lofty`.
- `"INTERNAL_ERROR"` — fallo interno inesperado (ej. canal cerrado).

### Rust (`src-tauri/src/error.rs`) ↔ TypeScript (`src/lib/ipc/types.ts`)
```ts
export type ErrorCode =
  | 'IO_ERROR'
  | 'OFFLINE_UNAVAILABLE'
  | 'DB_ERROR'
  | 'NOT_FOUND'
  | 'INVALID_INPUT'
  | 'AUDIO_ERROR'
  | 'TAG_ERROR'
  | 'INTERNAL_ERROR';

export interface AppError {
  code: ErrorCode;
  message: string;
}
```

---

## 2. Tipos Compartidos (Rust camelCase ↔ TypeScript)

### 2.1 Raíces de biblioteca (`Root`)
```ts
export type RootKind = 'local' | 'drive';

export interface Root {
  id: number;
  path: string;
  kind: RootKind;
  addedAt: number; // Unix timestamp en segundos
}
```

### 2.2 Pistas y metadatos (`TrackRow`, `TrackDetail`, `TrackPatch`, `TrackLink`)
```ts
export type SortKey =
  | 'title'
  | 'artist'
  | 'album'
  | 'durationMs'
  | 'addedAt'
  | 'playCount'
  | 'year'
  | 'mtime'   // fecha de modificación del archivo
  | 'ctime';  // fecha de creación del archivo

export type DateField = 'mtime' | 'ctime' | 'addedAt';

export type SortDir = 'asc' | 'desc';

export type LinkPlatform = 'youtube' | 'soundcloud' | 'bandcamp' | 'spotify' | 'other';

export interface TrackLink {
  platform: LinkPlatform | string;
  url: string;
}

export interface TrackRow {
  id: number;
  rootId: number;
  path: string;
  title: string | null;
  artist: string | null;
  album: string | null;
  albumArtist: string | null;
  trackNo: number | null;
  discNo: number | null;
  year: number | null;
  genre: string | null;
  durationMs: number | null;
  artworkPath: string | null;
  dominantColor: string | null;
  favorite: boolean;
  playCount: number;
  lastPlayedAt: number | null;
  addedAt: number;
  mtime: number;        // segundos Unix
  ctime: number | null; // segundos Unix
  missing: boolean;
}

export interface TrackDetail extends TrackRow {
  size: number;
  mtime: number;
  sampleRate: number | null;
  bitrate: number | null;
  codec: string | null;
  replaygainDb: number | null;
  rootKind: RootKind;
  links: TrackLink[];
  notes: string | null;
  customTags: string[];
  waveform: number[] | null;
  resumePosMs: number | null;
}

export interface TrackPatch {
  title?: string | null;
  artist?: string | null;
  album?: string | null;
  albumArtist?: string | null;
  trackNo?: number | null;
  discNo?: number | null;
  year?: number | null;
  genre?: string | null;
  notes?: string | null;
  customTags?: string[] | null;
  replaygainDb?: number | null;
}

export interface TracksQueryParams {
  search?: string;
  sort?: SortKey;
  dir?: SortDir;
  offset: number;
  limit: number;
  playlistId?: number;
  favoritesOnly?: boolean;
  album?: string;
  artist?: string;
  folderPrefix?: string;
  customTag?: string;
  dateField?: DateField; // por defecto 'mtime' si hay dateFrom/dateTo
  dateFrom?: number;     // inclusivo, segundos Unix
  dateTo?: number;       // exclusivo, segundos Unix
}

export interface TracksQueryResult {
  total: number;
  items: TrackRow[];
}
```

### 2.3 Vistas de Biblioteca Fase 2 (`AlbumSummary`, `ArtistSummary`, `FolderNode`)
```ts
export interface AlbumSummary {
  album: string;
  albumArtist: string | null;
  year: number | null;
  trackCount: number;
  durationMs: number;
  artworkPath: string | null;
  dominantColor: string | null;
}

export interface ArtistSummary {
  artist: string;
  albumCount: number;
  trackCount: number;
  durationMs: number;
  artworkPath: string | null;
}

export interface FolderNode {
  path: string;
  name: string;
  rootKind: RootKind;
  trackCount: number;
}
```

### 2.4 Cola y Reproducción (`QueueState`, `PlayerStatus`, `AbLoop`, `AudioDeviceInfo`)
```ts
export type RepeatMode = 'off' | 'one' | 'all';
export type QueueAddMode = 'next' | 'end';
export type PlayerStatus = 'playing' | 'paused' | 'stopped' | 'loading';

export interface QueueState {
  trackIds: number[];
  originalTrackIds: number[];
  currentIndex: number | null;
  repeat: RepeatMode;
  shuffle: boolean;
}

export interface AbLoop {
  startMs: number | null;
  endMs: number | null;
  active: boolean;
}

export interface AudioDeviceInfo {
  name: string;
  isDefault: boolean;
}
```

### 2.5 Playlists y Smart Playlists (`Playlist`, `SmartPlaylistRules`)
```ts
export type SmartRuleField =
  | 'title'
  | 'artist'
  | 'album'
  | 'genre'
  | 'year'
  | 'playCount'
  | 'favorite'
  | 'rootKind'
  | 'customTags';

export type SmartRuleOp = 'contains' | 'equals' | 'gte' | 'lte';

export interface SmartRule {
  field: SmartRuleField;
  op: SmartRuleOp;
  value: string;
}

export interface SmartPlaylistRules {
  matchAll: boolean;
  rules: SmartRule[];
  limit?: number | null;
}

export interface Playlist {
  id: number;
  name: string;
  rulesJson: string | null;
  createdAt: number;
  position: number;
  trackCount: number;
  folderName: string | null;
}
```

### 2.6 Letras (`LyricsData`) y Backup (`BackupRestoreResult`)
```ts
export type LyricsSource = 'local' | 'embedded' | 'lrclib' | 'none';

export interface LyricsData {
  trackId: number;
  syncedLrc: string | null;
  plainText: string | null;
  source: LyricsSource;
}

export interface BackupRestoreResult {
  importedPlaylists: number;
  updatedTracks: number;
}
```

### 2.7 Ajustes (`Settings`)
```ts
export type UiStyle = 'neumorphic' | 'retro-jp' | 'bw';
export type ThemeMode = 'dark' | 'light';
export type VisualizerMode = 'bars' | 'smile_curve' | 'off';

export interface Settings {
  uiStyle?: UiStyle;              // defecto: 'neumorphic' (v5 / Fase 3 multi-tema)
  theme: ThemeMode;               // defecto: 'dark' (aplica como polaridad dentro de cada uiStyle)
  highContrast: boolean;          // defecto: false
  closeToTray: boolean;           // defecto: true
  maucxHalo: boolean;             // defecto: true
  visualizerMode: VisualizerMode; // defecto: 'bars'
  rescanIntervalMinutes: number;  // defecto: 30 (0 = desactivado)
  replaygainEnabled: boolean;     // defecto: true
  replaygainPreampDb: number;     // defecto: 0.0
  audioDevice: string | null;     // defecto: null (sistema por defecto)
  uiScale: number;                // defecto: 1.0 (0.85..1.25)
  autoBackupDrive: boolean;       // defecto: false
  backupPath: string | null;      // defecto: null
  miniPlayerAlwaysOnTop: boolean; // defecto: true
  autoCheckUpdates?: boolean;     // defecto: true
  catalogUrl?: string | null;     // defecto: null (usa DEFAULT_CATALOG_URL oficial)
  catalogAutoSync?: boolean;      // defecto: true (sincroniza pistas nuevas al iniciar)
  catalogDestDir?: string | null; // defecto: null (usa carpeta catalog/ en appDataDir)
}
```

### 2.8 Actualizaciones automáticas (`UpdateInfo`, `UpdateStage`, `UpdateProgressEvent`)
```ts
export interface UpdateInfo {
  available: boolean;
  currentVersion: string;
  version: string | null;
  body: string | null;
  date: string | null;
}

export type UpdateStage = 'downloading' | 'installing' | 'restarting' | 'error';

export interface UpdateProgressEvent {
  stage: UpdateStage;
  downloadedBytes: number;
  totalBytes: number | null;
  percent: number | null;
  message?: string | null;
}
```

### 2.9 Catálogo remoto sincronizable (`CatalogManifest`, `CatalogCheckResult`, `CatalogSyncProgressEvent`)
```ts
export interface CatalogTrackEntry {
  key: string;                  // ruta relativa segura bajo music/, ej. "Originals/pista.m4a"
  url: string;                  // URL HTTPS directa del audio
  sha256: string;               // SHA-256 hex minúsculas (64 caracteres)
  size: number;                 // bytes exactos del archivo
  title?: string | null;
  artist?: string | null;
  album?: string | null;
  links?: TrackLink[];
  lyricsUrl?: string | null;
}

export interface CatalogCoverEntry {
  kind: 'album' | 'artist';
  name: string;
  file: string;
  url: string;
  sha256: string;
}

export interface CatalogManifest {
  format: string;               // 'cx-music-catalog'
  version: number;              // 1
  id: string;                   // identificador seguro de carpeta, ej. 'maucx-originals'
  name: string;                 // nombre visible, ej. "CX's Originals — MauCX"
  updatedAt: number;            // Unix timestamp (segundos)
  tracks: CatalogTrackEntry[];
  covers?: CatalogCoverEntry[];
}

export interface CatalogCheckResult {
  manifestName: string;
  updatedAt: number;
  totalTracks: number;
  newOrUpdatedTracks: number;
  pendingBytes: number;
  pendingKeys: string[];
  upToDate: boolean;
}

export type CatalogSyncPhase = 'checking' | 'downloading' | 'applying' | 'done' | 'error';

export interface CatalogSyncProgressEvent {
  phase: CatalogSyncPhase;
  doneFiles: number;
  totalFiles: number;
  downloadedBytes: number;
  totalBytes: number;
  currentFile: string | null;
  addedTracks: number;
  message: string | null;
}
```

---

> **Paquete de biblioteca (`.cxpack`):** ZIP con `cx-library.json` (manifiesto: metadatos de usuario, playlists e imágenes propias de álbum/artista, con rutas relativas), `music/…` (audio, `.lrc`/`.txt` e imágenes de carpeta) y `covers/…`. `library_import_pack` lo extrae en `destDir`, registra `destDir/music` como biblioteca local, la escanea y restaura metadatos e imágenes sin tocar los ajustes ni otras carpetas.
>
> **Fechas de archivo (v4):** `TrackRow.mtime` es la fecha de modificación y `TrackRow.ctime` la de creación del archivo (segundos Unix; `ctime` puede ser `null` si el sistema no la informa y el escáner la rellena en segundo plano para bases anteriores). `SortKey` admite `'mtime'` y `'ctime'` (este último usa `mtime` como respaldo). `TracksQueryParams` admite `dateField` (`'mtime' | 'ctime' | 'addedAt'`), `dateFrom` (inclusivo) y `dateTo` (exclusivo).
>
> **Portadas (v3):** `album_set_cover` / `artist_set_cover` guardan una imagen **propia** del álbum o artista (tablas `album_cover` / `artist_cover`) y **no** modifican `track.artwork_id`. `AlbumSummary.artworkPath` usa la portada propia del álbum y, si no existe, la de sus pistas; `ArtistSummary.artworkPath` solo usa la imagen propia del artista (si no existe es `null`). `TrackRow.artworkPath` siempre es la portada de la propia pista.

## 3. Comandos Tauri (`#[tauri::command]`)

En Tauri 2 los argumentos de `invoke('cmd', { ... })` se reciben con nombres `camelCase` en JS/TS.

| Comando | Argumentos JS (`invoke`) | Retorno (`Promise<T>`) |
|---|---|---|
| `library_add_root` | `{ path: string, kind: RootKind }` | `Root` |
| `library_remove_root` | `{ id: number }` | `void` |
| `library_list_roots` | *(sin argumentos)* | `Root[]` |
| `library_rescan` | `{ rootId?: number }` | `void` |
| `library_list_albums` | *(sin argumentos)* | `AlbumSummary[]` |
| `library_list_artists` | *(sin argumentos)* | `ArtistSummary[]` |
| `library_list_folders` | *(sin argumentos)* | `FolderNode[]` |
| `tracks_query` | `TracksQueryParams` | `TracksQueryResult` |
| `track_get` | `{ id: number }` | `TrackDetail` |
| `track_update` | `{ id: number, patch: TrackPatch, writeToFile: boolean }` | `TrackDetail` |
| `track_batch_update` | `{ ids: number[], patch: TrackPatch, writeToFile: boolean }` | `number` |
| `track_set_cover` | `{ id: number, imagePath?: string, imageBytesB64?: string, writeToFile: boolean }` | `TrackDetail` |
| `album_set_cover` | `{ album: string, imagePath?: string, imageBytesB64?: string }` | `void` |
| `artist_set_cover` | `{ artist: string, imagePath?: string, imageBytesB64?: string }` | `void` |
| `library_export_pack` | `{ rootId: number, targetPath: string }` | `void` *(asíncrono: progreso por `pack://progress`)* |
| `library_import_pack` | `{ packPath: string, destDir: string }` | `void` *(asíncrono: progreso por `pack://progress` y `library://scan`)* |
| `track_set_links` | `{ id: number, links: TrackLink[], writeToFile?: boolean }` | `TrackDetail` |
| `track_set_favorite` | `{ id: number, value: boolean }` | `void` |
| `track_get_lyrics` | `{ id: number, fetchOnline?: boolean }` | `LyricsData` |
| `track_save_lyrics` | `{ id: number, syncedLrc: string \| null, plainText: string \| null }` | `LyricsData` |
| `track_get_waveform` | `{ id: number }` | `number[]` |
| `player_play_tracks` | `{ trackIds: number[], startIndex: number }` | `void` |
| `player_toggle` | *(sin argumentos)* | `void` |
| `player_next` | *(sin argumentos)* | `void` |
| `player_prev` | *(sin argumentos)* | `void` |
| `player_stop` | *(sin argumentos)* | `void` |
| `player_seek` | `{ positionMs: number }` | `void` |
| `player_set_volume` | `{ volume: number }` *(rango `0..1`)* | `void` |
| `player_set_ab_loop` | `{ startMs: number \| null, endMs: number \| null, active: boolean }` | `AbLoop` |
| `player_set_sleep_timer` | `{ minutes: number \| null }` | `number \| null` |
| `player_list_devices` | *(sin argumentos)* | `AudioDeviceInfo[]` |
| `player_set_device` | `{ name: string \| null }` | `void` |
| `viz_set_enabled` | `{ enabled: boolean }` | `void` |
| `queue_get` | *(sin argumentos)* | `QueueState` |
| `queue_add` | `{ trackIds: number[], mode: QueueAddMode }` | `QueueState` |
| `queue_remove` | `{ index: number }` | `QueueState` |
| `queue_move` | `{ from: number, to: number }` | `QueueState` |
| `queue_set_repeat` | `{ mode: RepeatMode }` | `QueueState` |
| `queue_set_shuffle` | `{ enabled: boolean }` | `QueueState` |
| `playlist_list` | *(sin argumentos)* | `Playlist[]` |
| `playlist_create` | `{ name: string }` | `Playlist` |
| `playlist_create_smart` | `{ name: string, rules: SmartPlaylistRules, folderName?: string \| null }` | `Playlist` |
| `playlist_update_smart` | `{ id: number, name: string, rules: SmartPlaylistRules, folderName?: string \| null }` | `Playlist` |
| `playlist_set_folder` | `{ id: number, folderName: string \| null }` | `Playlist` |
| `playlist_rename` | `{ id: number, name: string }` | `Playlist` |
| `playlist_delete` | `{ id: number }` | `void` |
| `playlist_add_tracks` | `{ playlistId: number, trackIds: number[] }` | `void` |
| `playlist_remove_tracks` | `{ playlistId: number, trackIds: number[] }` | `void` |
| `playlist_move_track` | `{ playlistId: number, trackId: number, newPosition: number }` | `void` |
| `playlist_export_m3u8` | `{ id: number, targetPath: string }` | `string` |
| `playlist_import_m3u8` | `{ sourcePath: string, name?: string }` | `Playlist` |
| `backup_export_json` | `{ targetPath: string }` | `string` |
| `backup_import_json` | `{ sourcePath: string }` | `BackupRestoreResult` |
| `window_set_mini_mode` | `{ enabled: boolean, alwaysOnTop?: boolean }` | `void` |
| `settings_get` | *(sin argumentos)* | `Settings` |
| `settings_set` | `{ settings: Settings }` | `Settings` |
| `app_check_update` | *(sin argumentos)* | `UpdateInfo` |
| `app_install_update` | *(sin argumentos)* | `void` *(progreso por `app://update-progress`; reinicia la app al terminar)* |
| `catalog_check` | `{ url?: string \| null }` | `CatalogCheckResult` |
| `catalog_sync` | `{ url?: string \| null, destDir?: string \| null }` | `void` *(asíncrono: progreso por `catalog://sync` y `library://scan`)* |

---

## 4. Eventos Backend → Frontend (`app.emit` / `listen`)

| Nombre del evento | Tipo de Payload | Frecuencia y reglas |
|---|---|---|
| `player://state` | `PlayerStateEvent`: `{ status: PlayerStatus, trackId: number \| null, durationMs: number \| null, volume: number }` | Solo al cambiar estado, pista o volumen |
| `player://position` | `PlayerPositionEvent`: `{ positionMs: number }` | 4 Hz únicamente mientras `status === 'playing'` |
| `player://error` | `PlayerErrorEvent`: `{ trackId: number \| null, code: ErrorCode, message: string }` | Al producirse un fallo de lectura o decodificación |
| `viz://bands` | `number[]` *(longitud exacta 64, valores en `0..1`)* | 30–60 Hz únicamente si `viz_enabled === true` y `status === 'playing'` |
| `queue://changed` | `QueueState` | Al mutar la cola, índice, repeat o shuffle |
| `library://scan` | `LibraryScanEvent`: `{ rootId: number, scanned: number, total: number, phase: 'listing' \| 'reading' \| 'done', currentPath?: string \| null }` | Máximo 10 Hz (throttled) y siempre al entrar en `'done'` |
| `app://enter-mini-mode` | *(sin payload)* | Al minimizar la ventana principal: el backend la restaura como mini-player (320×96, siempre visible según ajustes) y la UI debe mostrar `MiniPlayerView` |
| `app://exit-mini-mode` | *(sin payload)* | Al maximizar o ampliar la ventana mientras está en mini-player: el backend restaura el tamaño normal y la UI vuelve a la vista previa al mini-player |
| `pack://progress` | `PackProgressEvent`: `{ operation: 'export' \| 'import', phase: 'working' \| 'done' \| 'error', done: number, total: number, message: string \| null }` | Máximo ~10 Hz durante copia/extracción y una vez al terminar (`done` con el destino, o `error` con el motivo) |
| `app://update-progress` | `UpdateProgressEvent`: `{ stage: UpdateStage, downloadedBytes: number, totalBytes: number \| null, percent: number \| null, message: string \| null }` | Throttled durante descarga (`downloading`), al iniciar instalación (`installing`), antes de reiniciar (`restarting`) o si ocurre un fallo (`error`) |
| `catalog://sync` | `CatalogSyncProgressEvent`: `{ phase: CatalogSyncPhase, doneFiles: number, totalFiles: number, downloadedBytes: number, totalBytes: number, currentFile: string \| null, addedTracks: number, message: string \| null }` | Throttled durante descargas de pistas nuevas y una vez al cerrar en `'done'` o `'error'` |
