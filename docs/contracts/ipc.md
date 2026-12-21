# Contrato Congelado: Capa IPC y Tipos Compartidos (`ipc.md`)

> **Estado:** CONGELADO (WP01 + Extensión Fase 2 WP16 + Portadas propias de álbum/artista y evento de mini-player + Actualizador automático WP30 + Catálogo WP36 + Fase 7 v3 WP39 + **Fase 8 v4 (WP52, aprobada el 2026-12-04)**).
> **Regla v3/v4:** todo lo añadido en v3 y v4 es **opcional con valor por defecto** en ambos lados (`#[serde(default)]` en Rust, `?` en TS), de modo que los datos y sesiones guardados con versiones anteriores siguen deserializando. Lo marcado `// v3` pertenece a WP39 y lo marcado `// v4` pertenece a WP52.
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
- `"NETWORK_ERROR"` *(v3)* — fallo de red o respuesta HTTP no válida en servicios opcionales (LRCLIB, Cover Art Archive, scrobbling).
- `"AUTH_ERROR"` *(v3)* — credenciales ausentes, revocadas o rechazadas (scrobbling, servidor Subsonic).
- `"TOOL_ERROR"` *(v4)* — fallo al instalar, verificar (SHA-256/firma) o ejecutar una herramienta externa (`yt-dlp`, motor JavaScript).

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
  | 'INTERNAL_ERROR'
  | 'NETWORK_ERROR' // v3
  | 'AUTH_ERROR'    // v3
  | 'TOOL_ERROR';   // v4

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
  | 'ctime'   // fecha de creación del archivo
  | 'rating'        // v3 (NULL al final en ambas direcciones)
  | 'lastPlayedAt'  // v3 (NULL al final en ambas direcciones)
  | 'skipCount';    // v3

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
  rating?: number | null; // v3: 1..5, null = sin valorar
}

export type ArtistRole = 'main' | 'feat' | 'album'; // v3

export interface TrackArtist { // v3
  name: string;
  role: ArtistRole;
}

export type ReplayGainSource = 'tag' | 'analyzed'; // v3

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
  skipCount?: number;                         // v3 (defecto 0)
  titleSort?: string | null;                  // v3
  artistSort?: string | null;                 // v3
  albumSort?: string | null;                  // v3
  albumArtistSort?: string | null;            // v3
  replaygainSource?: ReplayGainSource | null; // v3
  loudnessLufs?: number | null;               // v3 (EBU R128 integrado)
  eqPresetId?: number | null;                 // v3 (preset EQ por pista)
  artists?: TrackArtist[];                    // v3 (desde track_artist, ordenado por rol y posición)
  genres?: string[];                          // v3 (desde track_genre)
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
  rating?: number | null;          // v3 (1..5 o null)
  titleSort?: string | null;       // v3
  artistSort?: string | null;      // v3
  albumSort?: string | null;       // v3
  albumArtistSort?: string | null; // v3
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
  genre?: string;        // v3: coincide con track_genre.name (sin distinguir mayúsculas)
  yearFrom?: number;     // v3: inclusivo (vistas Años/Décadas)
  yearTo?: number;       // v3: inclusivo
  minRating?: number;    // v3: 1..5
  missingOnly?: boolean; // v3: solo pistas con missing = 1
  fuzzy?: boolean;       // v3: si `search` no da resultados exactos, usa track_fts_tri (tolerante a erratas)
  naturalSort?: boolean; // v3: orden natural ("Track 2" < "Track 10"); por defecto Settings.naturalSort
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

export interface GenreSummary { // v3
  genre: string;
  trackCount: number;
  durationMs: number;
  artworkPath: string | null; // portada de la pista más reproducida del género
}

export interface YearSummary { // v3
  year: number | null;   // null = pistas sin año
  decade: number | null; // 1990, 2000…; null si year es null
  trackCount: number;
  durationMs: number;
}

export type DuplicateReason = 'metadata' | 'fileSize'; // v3

export interface DuplicateGroup { // v3
  reason: DuplicateReason; // 'metadata': mismo título+artista normalizados y duración ±2 s; 'fileSize': mismo tamaño y duración
  trackIds: number[];      // >= 2, ordenados por id
}

export interface LibraryCounts { // v3 (añadido 2026-12-17, aprobado por el usuario)
  total: number;
  favorites: number;
}
```

> **Artistas v3:** `library_list_artists` pasa a agruparse por `track_artist` con rol `main` y `album` (un artista "A feat. B" ya no crea un artista combinado). Con `includeFeatured: true` también cuenta el rol `feat`. Sin separadores en los datos, el resultado es idéntico al de v2.

### 2.4 Cola y Reproducción (`QueueState`, `PlayerStatus`, `AbLoop`, `AudioDeviceInfo`)
```ts
export type RepeatMode = 'off' | 'one' | 'all';
export type QueueAddMode = 'next' | 'end' | 'afterLastInserted'; // v3: 'afterLastInserted' encadena tras lo último insertado con 'next'/'afterLastInserted'
export type PlayerStatus = 'playing' | 'paused' | 'stopped' | 'loading';

export interface QueueState {
  trackIds: number[];
  originalTrackIds: number[];
  currentIndex: number | null;
  repeat: RepeatMode;
  shuffle: boolean;
  repeatN?: number | null;           // v3: repeticiones restantes de la pista actual (null = desactivado)
  lastInsertedIndex?: number | null; // v3: índice de la última pista insertada con 'next'/'afterLastInserted'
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
  | 'customTags'
  | 'rating'        // v3 (número 1..5)
  | 'lastPlayedAt'  // v3 (segundos Unix o días con inLastDays/notInLastDays)
  | 'addedAt'       // v3 (ídem)
  | 'durationMs'    // v3
  | 'codec'         // v3
  | 'skipCount';    // v3

export type SmartRuleOp =
  | 'contains'
  | 'equals'
  | 'gte'
  | 'lte'
  | 'notContains'    // v3
  | 'between'        // v3: value = "min..max"
  | 'inLastDays'     // v3: value = número de días (campos de fecha)
  | 'notInLastDays'  // v3: incluye pistas con fecha NULL
  | 'isEmpty';       // v3: NULL o cadena vacía; value ignorado

export interface SmartRule {
  field: SmartRuleField;
  op: SmartRuleOp;
  value: string;
}

export interface SmartPlaylistRules {
  matchAll: boolean;
  rules: SmartRule[];
  limit?: number | null;
  sortBy?: SortKey | null; // v3: orden aplicado antes de `limit`
  sortDir?: SortDir | null; // v3
}
```

> **Presets v3:** el frontend ofrece plantillas que generan reglas normales (no hay tabla nueva): "Añadidas en los últimos 30 días" (`addedAt inLastDays 30`), "Más escuchadas" (`playCount gte 1`, `sortBy playCount desc`, `limit 100`), "Nunca escuchadas" (`playCount equals 0`), "Mejor valoradas" (`rating gte 4`).

```ts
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
  syncedLrc: string | null; // v3: puede incluir marcas por palabra de LRC extendido (`<mm:ss.xx>`)
  plainText: string | null;
  source: LyricsSource;
}
```

> **Letras v3:** TTML y SRT se convierten a LRC extendido al importarlos (`lyrics_import`); la UI solo interpreta LRC/LRC extendido. `track_get_lyrics { fetchOnline: true }` consulta LRCLIB únicamente si `Settings.lyricsAutoFetch` es `true` o el usuario lo pide explícitamente, y guarda el resultado con `source: 'lrclib'`.

```ts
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
  minimizeToMiniPlayer?: boolean; // defecto: true (si es false, minimiza normal a la barra de tareas)
  openFileFocusNowPlaying?: boolean; // defecto: true (al abrir un archivo de audio desde el SO abre Ahora suena)
  autoCheckUpdates?: boolean;     // defecto: true
  catalogUrl?: string | null;     // defecto: null (usa DEFAULT_CATALOG_URL oficial)
  catalogAutoSync?: boolean;      // defecto: true (sincroniza pistas nuevas al iniciar)
  catalogDestDir?: string | null; // defecto: null (usa carpeta catalog/ en appDataDir)
  // --- v3 (Fase 7): biblioteca ---
  libraryExcludedPaths?: string[];   // defecto: [] (rutas normalizadas; se excluyen con sus subcarpetas)
  minTrackDurationS?: number;        // defecto: 0 (0 = sin mínimo)
  minTrackSizeKb?: number;           // defecto: 0
  artistSeparators?: string[];       // defecto: [';', ' feat. ', ' ft. ', ' featuring '] ('/' y '&' NO por defecto: AC/DC, Simon & Garfunkel)
  genreSeparators?: string[];        // defecto: [';', '/', ',']
  watchFolders?: boolean;            // defecto: true (vigilancia con `notify`; el reescaneo periódico sigue como respaldo)
  useFolderCovers?: boolean;         // defecto: true (cover.jpg / folder.jpg si la pista no tiene portada)
  naturalSort?: boolean;             // defecto: true
  // --- v3: audio ---
  eq?: EqState;                      // defecto: { enabled: false, presetId: null, preampDb: 0, bands: [] }
  perTrackEq?: boolean;              // defecto: true (usa track.eqPresetId si existe)
  dsp?: DspConfig;                   // defecto: ver DEFAULT_DSP_CONFIG (§2.10)
  pauseOnHeadphoneDisconnect?: boolean; // defecto: true
  followDefaultDevice?: boolean;     // defecto: true (si audioDevice es null, sigue al dispositivo por defecto del sistema)
  // --- v3: historial ---
  playCountThresholdPct?: number;    // defecto: 50 (porcentaje de la duración para contar una escucha)
  playCountMinSeconds?: number;      // defecto: 30 (o estos segundos, lo que ocurra antes; por debajo = skipped)
  // --- v3: letras y visual (red desactivada por defecto) ---
  lyricsAutoFetch?: boolean;         // defecto: false (LRCLIB)
  coverAutoFetch?: boolean;          // defecto: false (MusicBrainz + Cover Art Archive)
  metadataAutoFetch?: boolean;       // v5: defecto: false (completa metadatos en línea al terminar cada descarga yt-dlp, §2.16)
  dynamicColors?: boolean;           // defecto: false (acento desde dominantColor, ver design-tokens §6)
  showMoodbar?: boolean;             // defecto: false
  // --- v3: integraciones (todas desactivadas por defecto) ---
  globalShortcutsEnabled?: boolean;  // defecto: false
  globalShortcuts?: ShortcutBinding[]; // defecto: DEFAULT_SHORTCUTS (§2.13)
  discordRpc?: boolean;              // defecto: false
  scrobbleListenbrainz?: boolean;    // defecto: false (el token vive en keyring)
  scrobbleLastfm?: boolean;          // defecto: false (la sesión vive en keyring)
  subsonicServer?: SubsonicServerConfig; // defecto: { enabled: false, port: 4533, bindLan: false, username: 'cx' }
  // --- v4 (Fase 8): descargas con yt-dlp (desactivado por defecto) ---
  downloads?: DownloadSettings;      // defecto: { enabled: false, disclaimerAccepted: false, destDir: null, maxConcurrent: 2, maxFileSizeMb: 100 }
  // --- v6 (Híbrido Mochy, aprobado por el usuario) ---
  animatedCovers?: boolean;          // defecto: true (portadas animadas locales y caché online LRU)
  onlineEnabled?: boolean;           // defecto: true (si es false: modo solo local, 0 peticiones online)
  onlineStreamEngine?: OnlineStreamEngine; // defecto: 'ytdlp' ('innertube' = modo experimental directo)
}
```

> **Secretos v3:** ningún token, sesión ni contraseña se guarda en `Settings` ni en SQLite. Se guardan con el crate `keyring` (Windows Credential Manager) bajo el servicio `com.maucx.cxplayer` y las cuentas `listenbrainz`, `lastfm` y `subsonic`.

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

### 2.10 Audio: ecualizador, DSP y ruta de audio (v3)
```ts
export type EqBandKind = 'peaking' | 'lowShelf' | 'highShelf' | 'lowPass' | 'highPass';

export interface EqBand {
  kind: EqBandKind;
  freqHz: number; // 20..20000
  gainDb: number; // -24..24 (ignorado en lowPass/highPass)
  q: number;      // 0.1..10
}

export type EqPresetSource = 'builtin' | 'user' | 'autoeq';

export interface EqPreset {
  id: number;
  name: string;
  preampDb: number; // -24..12
  bands: EqBand[];  // máx. 10
  source: EqPresetSource;
  createdAt: number;
}

export interface EqPresetInput { // para crear (id null) o actualizar (id existente, source 'user')
  id?: number | null;
  name: string;
  preampDb: number;
  bands: EqBand[];
}

export interface EqState {
  enabled: boolean;
  presetId: number | null; // null = curva personalizada en `bands`
  preampDb: number;
  bands: EqBand[];
}

export interface DspConfig {
  crossfadeMs: number;            // 0..12000 (0 = desactivado; con 0 se mantiene el gapless actual)
  crossfadeOnManualSkip: boolean; // aplicar también al pulsar siguiente/anterior
  skipSilence: boolean;           // recorta silencios de inicio/fin (< -60 dBFS)
  speed: number;                  // 0.5..2.0
  preservePitch: boolean;         // true = estiramiento temporal; false = remuestreo (cambia el tono)
  mono: boolean;
}

export const DEFAULT_DSP_CONFIG: DspConfig = {
  crossfadeMs: 0,
  crossfadeOnManualSkip: false,
  skipSilence: false,
  speed: 1.0,
  preservePitch: true,
  mono: false,
};

export interface AudioPathStage {
  label: string;  // ej. "Decodificador", "ReplayGain", "Ecualizador", "Velocidad", "Salida"
  detail: string; // ej. "FLAC 24 bit / 96 kHz", "-6.2 dB", "8 bandas", "WASAPI compartido 48 kHz"
  active: boolean;
}

export interface AudioPathInfo {
  trackId: number | null;
  sourceCodec: string | null;
  sourceSampleRate: number | null;
  sourceBitDepth: number | null;
  sourceChannels: number | null;
  outputDevice: string | null;
  outputSampleRate: number | null;
  outputChannels: number | null;
  bitPerfect: boolean; // true solo si no hay remuestreo ni procesado activo
  stages: AudioPathStage[];
}

export type LoudnessPhase = 'working' | 'done' | 'error';

export interface LoudnessProgressEvent {
  phase: LoudnessPhase;
  done: number;
  total: number;
  currentTrackId: number | null;
  message: string | null;
}
```

> **Reglas DSP:** el EQ (biquads), la mezcla de crossfade, el modo mono y la velocidad se procesan en el hilo de audio respetando `AGENTS.md` (sin `lock()`, sin asignaciones, sin `.unwrap()`). Los cambios de parámetros llegan por atómicos o por doble búfer precalculado fuera del hilo. El análisis EBU R128 (`library_analyze_loudness`) corre en un hilo de trabajo aparte y escribe `track.replaygain_db` (referencia -18 LUFS) con `replaygain_source = 'analyzed'` **solo** si la pista no tiene ReplayGain en etiquetas.

### 2.11 Historial, estadísticas y descubrimiento (v3)
```ts
export interface HistoryQueryParams {
  offset: number;
  limit: number;      // máx. 500
  from?: number;      // segundos Unix, inclusivo
  to?: number;        // exclusivo
  trackId?: number;
  includeSkipped?: boolean; // defecto false
}

export interface HistoryEntry {
  eventId: number;
  trackId: number;
  playedAt: number;
  listenedMs: number;
  skipped: boolean;
}

export interface HistoryQueryResult {
  total: number;
  items: HistoryEntry[];
}

export interface StatsRangeParams {
  from?: number; // segundos Unix, inclusivo; ausente = desde siempre
  to?: number;   // exclusivo; ausente = ahora
}

export interface TopTrack { trackId: number; plays: number; listenedMs: number; }
export interface TopArtist { artist: string; plays: number; listenedMs: number; }
export interface TopGenre { genre: string; plays: number; listenedMs: number; }

export interface StatsSummary {
  from: number | null;
  to: number | null;
  totalPlays: number;       // sin skipped
  totalListenedMs: number;
  uniqueTracks: number;
  uniqueArtists: number;
  topTracks: TopTrack[];    // máx. 10
  topArtists: TopArtist[];  // máx. 10
  topGenres: TopGenre[];    // máx. 10
  playsByHour: number[];    // longitud exacta 24 (hora local)
  playsByWeekday: number[]; // longitud exacta 7 (0 = lunes)
}

export interface WrappedReport extends StatsSummary {
  year: number;
  topMonth: number | null;      // 1..12
  longestStreakDays: number;    // días consecutivos con al menos una escucha
  newDiscoveries: number;       // pistas escuchadas por primera vez ese año
  firstTrackId: number | null;  // primera escucha del año
}

export interface OnThisDayGroup {
  yearsAgo: number;  // >= 1
  trackIds: number[]; // ordenadas por número de escuchas ese día
}
```

> **Umbral de escucha:** una reproducción cuenta (`play_count + 1`, `last_played_at`, `play_event.skipped = 0`) al alcanzar `playCountThresholdPct` de la duración **o** `playCountMinSeconds`, lo que ocurra antes. Si la pista cambia antes, se registra `play_event` con `skipped = 1` y `skip_count + 1`. Nunca se escribe en SQLite desde el hilo de audio.

### 2.12 Marcadores (v3)
```ts
export interface Bookmark {
  id: number;
  trackId: number;
  positionMs: number;
  label: string | null;
  createdAt: number;
}
```

### 2.13 Integraciones: atajos globales, scrobbling y Subsonic (v3)
```ts
export type ShortcutAction =
  | 'toggle'
  | 'next'
  | 'prev'
  | 'stop'
  | 'volumeUp'
  | 'volumeDown'
  | 'toggleFavorite'
  | 'toggleMiniPlayer';

export interface ShortcutBinding {
  action: ShortcutAction;
  accelerator: string; // sintaxis de tauri-plugin-global-shortcut, ej. "Ctrl+Alt+Space"
}

export const DEFAULT_SHORTCUTS: ShortcutBinding[] = [
  { action: 'toggle', accelerator: 'Ctrl+Alt+Space' },
  { action: 'next', accelerator: 'Ctrl+Alt+Right' },
  { action: 'prev', accelerator: 'Ctrl+Alt+Left' },
  { action: 'volumeUp', accelerator: 'Ctrl+Alt+Up' },
  { action: 'volumeDown', accelerator: 'Ctrl+Alt+Down' },
];

export interface ShortcutStatus {
  action: ShortcutAction;
  accelerator: string;
  registered: boolean;
  error: string | null; // ej. combinación ocupada por otra aplicación
}

export type ScrobbleService = 'listenbrainz' | 'lastfm';

export interface ScrobbleAuthStart {
  service: ScrobbleService;
  authUrl: string | null; // lastfm: URL a abrir en el navegador; listenbrainz: null (el usuario pega su token)
}

export interface ScrobbleStatus {
  service: ScrobbleService;
  enabled: boolean;
  connected: boolean;
  username: string | null;
  pending: number;          // filas en scrobble_queue
  lastError: string | null;
}

export interface SubsonicServerConfig {
  enabled: boolean;
  port: number;      // 1024..65535, defecto 4533
  bindLan: boolean;  // false = solo 127.0.0.1; true = 0.0.0.0 (red local)
  username: string;  // la contraseña vive en keyring
}

export interface SubsonicServerStatus {
  running: boolean;
  address: string | null; // ej. "http://192.168.1.20:4533"
  port: number;
  activeStreams: number;
  error: string | null;
}
```

> **Credenciales de aplicación:** la API key/secret de Last.fm y el *client id* de Discord se inyectan **en compilación** (`option_env!("CX_LASTFM_API_KEY")`, `CX_LASTFM_SECRET`, `CX_DISCORD_CLIENT_ID`). Si faltan, la función se muestra deshabilitada y los comandos devuelven `AUTH_ERROR`. Nunca se versionan en el repositorio.
>
> **Subsonic:** subconjunto de solo lectura de la API Subsonic 1.16 (`ping`, `getLicense`, `getMusicFolders`, `getIndexes`, `getArtists`, `getArtist`, `getAlbum`, `getSong`, `getAlbumList2`, `search3`, `getPlaylists`, `getPlaylist`, `stream`, `getCoverArt`, `getLyrics`, `scrobble`) con autenticación por token+salt. Sin transcodificación: `stream` sirve el archivo original con soporte de `Range`.

### 2.14 Visual: moodbar (v3)
```ts
/**
 * Moodbar: longitud exacta 3 × 200. Por segmento, energía [graves, medios, agudos] en 0..1.
 * El color final lo decide la UI con tokens de `tokens.css` (nunca colores literales).
 */
export type MoodbarData = number[];
```
> **Aclaración (WP51, sin cambio de tipo):** el orden es segmento-mayor, `[g0, m0, a0, g1, m1, a1, …, g199, m199, a199]` (graves, medios y agudos del segmento `i` en las posiciones `3i`, `3i+1` y `3i+2`).

### 2.15 Descargas con yt-dlp (v4, Fase 8 — WP52)
```ts
export type DownloadStatus =
  | 'queued'
  | 'probing'
  | 'downloading'
  | 'processing'
  | 'done'
  | 'error'
  | 'cancelled';

export type JsRuntimeKind = 'deno' | 'quickjs';

export interface ToolInfo {
  installed: boolean;
  version: string | null;
  path: string | null;
  installedAt?: number | null; // Unix timestamp en segundos (para aviso > 30 días)
}

export interface DownloadToolsStatus {
  ytdlp: ToolInfo;
  jsRuntime: ToolInfo;
  jsRuntimeKind?: JsRuntimeKind | null;
  updateAvailable: boolean;
  staleWarning?: boolean; // true si yt-dlp supera 30 días desde su instalación
}

export type DownloadToolsPhase =
  | 'checking'
  | 'downloading'
  | 'verifying'
  | 'extracting'
  | 'done'
  | 'error';

export interface DownloadToolsProgressEvent {
  tool: 'ytdlp' | 'jsRuntime';
  phase: DownloadToolsPhase;
  downloadedBytes: number;
  totalBytes: number | null;
  percent: number | null;
  message: string | null;
}

export interface ProbeEntry {
  url: string;
  title: string;
  uploader: string | null;
  durationMs: number | null;
  thumbnailUrl: string | null;
}

export interface ProbeResult {
  isPlaylist: boolean;
  title: string;
  entries: ProbeEntry[];
  truncated: boolean; // true si la lista superó el límite de 200 elementos
}

export interface DownloadRequest {
  urls: string[];
  destDir: string | null;
  playlistId: number | null;
}

export interface DownloadItem {
  id: number;
  url: string;
  title: string | null;
  status: DownloadStatus;
  percent: number | null;
  speedBps: number | null;
  etaS: number | null;
  trackId: number | null;
  errorMessage: string | null;
  createdAt: number;
}

export interface DownloadSettings {
  enabled: boolean;            // defecto: false
  disclaimerAccepted: boolean; // defecto: false
  destDir: string | null;      // defecto: null (<Música>/CX Descargas)
  maxConcurrent: number;       // 1..3, defecto: 2
  maxFileSizeMb?: number;      // defecto: 100 (0 = sin límite)
}
```

> **Seguridad y privacidad v4:** mientras `Settings.downloads.enabled` sea `false` no se realizan peticiones de red ni se descargan herramientas externas. Las herramientas viven bajo `%APPDATA%\com.maucx.cxplayer\tools\` y su integridad se valida con SHA-256 antes de ejecutarlas. Los procesos se lanzan sin shell, con `--` antes de la URL y se cancelan matando el árbol de procesos (Job Object en Windows). Nunca se sobrescriben archivos existentes ni se borran archivos de audio desde `download_clear_history`.

### 2.16 Metadatos en línea (v5)
```ts
export type MetadataSource = 'deezer' | 'itunes';

export interface MetadataCandidate {
  source: MetadataSource;
  sourceId: string;             // id de la pista en la fuente
  title: string;
  artist: string;
  album: string | null;
  albumArtist: string | null;
  year: number | null;
  trackNo: number | null;
  discNo: number | null;
  genre: string | null;
  durationMs: number | null;
  coverUrl: string | null;      // portada grande (solo HTTPS de dzcdn.net / mzstatic.com)
  thumbUrl: string | null;      // miniatura para la vista previa
  score: number;                // 0..1: parecido con la pista (título, artista y duración)
}

export interface MetadataApplyOptions {
  overwrite: boolean;           // false: solo rellena campos vacíos (y la portada si no hay)
  includeCover: boolean;        // descarga y aplica la portada del candidato
  writeToFile: boolean;         // escribe también las etiquetas en el archivo de audio
}

export interface MetadataAutofillResult {
  updated: number;              // pistas con algún campo nuevo
  unchanged: number;            // coincidencia segura pero sin nada que rellenar
  notFound: number;             // sin coincidencia segura (score < 0.8)
  failed: number;               // error de red o de escritura
}

export interface MetadataProgressEvent {
  done: number;
  total: number;
  trackId: number | null;
}
```

> **Privacidad v5:** las búsquedas envían a Deezer / iTunes Search solo el título y el artista de la pista; nunca datos del usuario. Solo se hacen cuando el usuario las pide o activa `metadataAutoFetch`. Título y artista **nunca** se reemplazan salvo con `overwrite: true`. Con `includeCover: true` también se guarda como imagen propia del artista (`artist_cover`) la foto de Deezer de hasta 3 artistas de la pista que aún no tengan imagen; nunca se reemplaza una existente. El artista del álbum recibido conserva la grafía local si coincide sin distinguir mayúsculas, y `library_list_artists` agrupa los artistas sin distinguir mayúsculas.

### 2.17 Híbrido Mochy — Letras enriquecidas, Portadas animadas y Explorar Online (v6)
```ts
export type OnlineStreamEngine = 'ytdlp' | 'innertube';

export interface RichLyricWord {
  startMs: number;
  endMs: number | null;
  text: string;
}

export interface RichLyricLine {
  startMs: number;
  endMs: number | null;
  text: string;
  words: RichLyricWord[]; // vacío si la línea solo tiene marca de línea
}

export interface RichLyricsData {
  trackId: number;
  provider: string; // 'local' | 'embedded' | 'better-lyrics' | 'lyricsplus' | 'simpmusic' | 'lrclib' | 'lrcred' | 'none'
  wordSynced: boolean;
  lines: RichLyricLine[];
  plainText: string | null;
}

export interface AnimatedCoverResult {
  trackId: number;
  source: 'local' | 'online' | 'none';
  videoPath: string | null;   // ruta local (cover.mp4/webm o caché LRU) lista para asset protocol
  mime: string | null;        // 'video/mp4' | 'video/webm'
}

export interface OnlineTrack {
  videoId: string;
  title: string;
  artist: string;
  album: string | null;
  durationMs: number | null;
  thumbnailUrl: string | null;
  url: string;                // https://music.youtube.com/watch?v=...
}

export interface OnlineAlbum {
  browseId: string;
  title: string;
  artist: string;
  year: number | null;
  thumbnailUrl: string | null;
}

export interface OnlineArtist {
  browseId: string;
  name: string;
  subscribers: string | null;
  thumbnailUrl: string | null;
}

export interface OnlineSearchResult {
  query: string;
  songs: OnlineTrack[];
  albums: OnlineAlbum[];
  artists: OnlineArtist[];
}

export interface OnlineStreamPlayResult {
  videoId: string;
  title: string;
  artist: string;
  album: string | null;
  durationMs: number | null;
  thumbnailUrl: string | null;
  engine: OnlineStreamEngine;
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

### 3.1 Comandos v3 (Fase 7, WP39)

Cambios en comandos existentes (retrocompatibles):
- `library_list_artists` acepta `{ includeFeatured?: boolean }` (defecto `false`).
- `queue_add` acepta `mode: 'afterLastInserted'`.
- `track_get_lyrics { fetchOnline: true }` consulta LRCLIB (ver §2.6).
- `tracks_query`, `track_update` y `track_batch_update` aceptan los campos v3 de `TracksQueryParams` y `TrackPatch`.

| Comando | Argumentos JS (`invoke`) | Retorno (`Promise<T>`) |
|---|---|---|
| `track_set_rating` | `{ id: number, value: number \| null }` *(1..5)* | `void` |
| `library_list_genres` | *(sin argumentos)* | `GenreSummary[]` |
| `library_list_years` | *(sin argumentos)* | `YearSummary[]` |
| `library_find_duplicates` | *(sin argumentos)* | `DuplicateGroup[]` |
| `library_purge_missing` | `{ ids?: number[] \| null }` *(null = todas las `missing`)* | `number` *(filas borradas)* |
| `library_remove_tracks` | `{ ids: number[] }` | `number` *(filas borradas; **nunca** borra archivos del disco. Las pistas se quitan también de la cola, salvo la que está sonando; si cambia la cola se emite `queue://changed`. Añadido el 2026-12-03, aprobado por el usuario)* |
| `library_analyze_loudness` | `{ trackIds?: number[] \| null, onlyMissing: boolean }` | `void` *(asíncrono: progreso por `loudness://progress`)* |
| `library_cancel_loudness` | *(sin argumentos)* | `void` |
| `library_counts` | *(sin argumentos)* | `LibraryCounts` *(conteo total y favoritos de la biblioteca en una sola consulta. Añadido el 2026-12-17, aprobado por el usuario)* |
| `tracks_query_ids` | `{ params: TracksQueryParams }` | `number[]` *(solo IDs ordenados según `params`; con `limit <= 0` devuelve todos. Añadido el 2026-12-17, aprobado por el usuario)* |
| `history_query` | `HistoryQueryParams` | `HistoryQueryResult` |
| `history_delete` | `{ eventIds: number[] }` | `number` *(recalcula `play_count`, `skip_count` y `last_played_at` afectados)* |
| `stats_top_tracks` | `StatsRangeParams & { limit: number }` | `TopTrack[]` |
| `stats_top_artists` | `StatsRangeParams & { limit: number }` | `TopArtist[]` |
| `stats_summary` | `StatsRangeParams` | `StatsSummary` |
| `wrapped_get` | `{ year: number }` | `WrappedReport` |
| `discovery_on_this_day` | `{ date?: number \| null }` *(segundos Unix; defecto hoy, hora local)* | `OnThisDayGroup[]` |
| `discovery_similar` | `{ trackId: number, limit: number }` | `number[]` *(ids por co-escucha en ventanas de 30 min; sin la propia pista)* |
| `queue_set_repeat_n` | `{ count: number \| null }` *(1..99; null desactiva)* | `QueueState` |
| `bookmark_list` | `{ trackId: number }` | `Bookmark[]` |
| `bookmark_add` | `{ trackId: number, positionMs: number, label?: string \| null }` | `Bookmark` |
| `bookmark_remove` | `{ id: number }` | `void` |
| `eq_list_presets` | *(sin argumentos)* | `EqPreset[]` *(incluye los `builtin`)* |
| `eq_save_preset` | `{ preset: EqPresetInput }` | `EqPreset` *(`builtin` no se puede modificar: `INVALID_INPUT`)* |
| `eq_delete_preset` | `{ id: number }` | `void` |
| `eq_import_autoeq` | `{ path: string, name?: string \| null }` *(archivo "ParametricEQ.txt" de AutoEQ)* | `EqPreset` |
| `player_set_eq` | `{ state: EqState }` | `EqState` *(aplica en vivo y persiste en `Settings.eq`)* |
| `track_set_eq_preset` | `{ id: number, presetId: number \| null }` | `void` |
| `player_set_dsp` | `{ config: DspConfig }` | `DspConfig` *(valida rangos, aplica en vivo y persiste en `Settings.dsp`)* |
| `player_get_audio_path` | *(sin argumentos)* | `AudioPathInfo` |
| `lyrics_import` | `{ id: number, sourcePath: string }` *(`.lrc`, `.ttml`, `.srt`)* | `LyricsData` |
| `album_fetch_cover` | `{ album: string, artist?: string \| null }` | `boolean` *(true si encontró y aplicó portada vía MusicBrainz + Cover Art Archive)* |
| `track_get_moodbar` | `{ id: number }` | `MoodbarData` *(se calcula y cachea en `track.moodbar` la primera vez)* |
| `shortcuts_status` | *(sin argumentos)* | `ShortcutStatus[]` *(re-registra según `Settings`)* |
| `scrobble_begin_auth` | `{ service: ScrobbleService }` | `ScrobbleAuthStart` |
| `scrobble_connect` | `{ service: ScrobbleService, token?: string \| null }` | `ScrobbleStatus` |
| `scrobble_disconnect` | `{ service: ScrobbleService }` | `ScrobbleStatus` |
| `scrobble_status` | *(sin argumentos)* | `ScrobbleStatus[]` |
| `subsonic_server_set` | `{ config: SubsonicServerConfig, password?: string \| null }` | `SubsonicServerStatus` |
| `subsonic_server_status` | *(sin argumentos)* | `SubsonicServerStatus` |

### 3.2 Comandos v4 (Fase 8, WP52 — Descargas con yt-dlp)

| Comando | Argumentos JS (`invoke`) | Retorno (`Promise<T>`) |
|---|---|---|
| `download_tools_status` | *(sin argumentos)* | `DownloadToolsStatus` |
| `download_tools_install` | *(sin argumentos)* | `void` *(asíncrono: progreso por `download://tools`; instala o actualiza verificando SHA-256)* |
| `download_probe` | `{ url: string }` | `ProbeResult` *(solo `https://` público; máx. 200 entradas)* |
| `download_start` | `{ request: DownloadRequest }` | `DownloadItem[]` *(encola y procesa con concurrencia máx. 1..3; progreso por `download://progress`)* |
| `download_cancel` | `{ id: number }` | `void` *(mata el árbol de procesos y limpia parciales)* |
| `download_retry` | `{ id: number }` | `DownloadItem` *(reencola una descarga en estado `error` o `cancelled`)* |
| `download_list` | *(sin argumentos)* | `DownloadItem[]` *(ordenadas por `created_at DESC`)* |
| `download_clear_history` | *(sin argumentos)* | `number` *(filas borradas en estado terminal; **nunca** borra archivos del disco)* |

### 3.3 Comandos v5 (Metadatos en línea)

| Comando | Argumentos JS (`invoke`) | Retorno (`Promise<T>`) |
|---|---|---|
| `track_metadata_search` | `{ id: number, query?: string \| null }` *(sin `query`: usa título y artista de la pista)* | `MetadataCandidate[]` *(máx. 8, ordenados por `score` desc.)* |
| `track_metadata_apply` | `{ id: number, candidate: MetadataCandidate, options: MetadataApplyOptions }` | `TrackDetail` |
| `tracks_metadata_autofill` | `{ ids: number[], options: MetadataApplyOptions }` *(aplica el mejor candidato solo si `score >= 0.8`)* | `MetadataAutofillResult` *(progreso por `metadata://progress`)* |
| `stats_daily_activity` | `{ days?: number }` *(1..730, defecto 365)* | `DailyActivityResult` *(`{ days: { day, plays, listenedMs }[], currentStreakDays, longestStreakDays, activeDays }`. Añadido el 2026-12-19, aprobado por el usuario)* |
| `library_storage_summary` | *(sin argumentos)* | `LibraryStorageSummary` *(`{ totalTracks, totalDurationMs, totalBytes, losslessTracks, losslessPct, codecs: { codec, count, bytes }[] }`. Añadido el 2026-12-19, aprobado por el usuario)* |

### 3.4 Comandos v6 (Híbrido Mochy, aprobado por el usuario)

| Comando | Argumentos JS (`invoke`) | Retorno (`Promise<T>`) |
|---|---|---|
| `lyrics_fetch_rich` | `{ id: number, fetchOnline?: boolean, provider?: string \| null }` | `RichLyricsData` *(cascada local → Better Lyrics → LyricsPlus → LRCLIB → lrc.red, o proveedor explícito; guarda LRC extendido en SQLite para pistas locales)* |
| `artwork_get_animated` | `{ id: number, fetchOnline?: boolean }` | `AnimatedCoverResult` *(local `cover.mp4`/`cover.webm` o caché LRU de portadas animadas online)* |
| `online_search` | `{ query: string, filter?: 'all' \| 'songs' \| 'albums' \| 'artists' \| null }` | `OnlineSearchResult` *(InnerTube nativo `WEB_REMIX`, lazy; bloqueado si `onlineEnabled === false`)* |
| `online_get_artist` | `{ browseId: string }` | `OnlineSearchResult` *(canciones y álbumes del artista vía InnerTube)* |
| `online_get_album` | `{ browseId: string }` | `OnlineTrack[]` *(pistas del álbum vía InnerTube)* |
| `online_play_stream` | `{ track: OnlineTrack, engineOverride?: OnlineStreamEngine \| null }` | `OnlineStreamPlayResult` *(resuelve stream con `yt-dlp` o `innertube` y reproduce vía `StreamBuffer` en `cx-audio`)* |
| `online_download_track` | `{ track: OnlineTrack, destDir?: string \| null }` | `DownloadItem[]` *(envía la pista online a la cola de descargas `downloads/` para guardarla en biblioteca local)* |
| `track_delete_file` | `{ id: number }` | `boolean` *(elimina del disco y de SQLite/cola/playlists una pista local tras confirmación explícita del usuario)* |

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
| `library://watch` *(v3)* | `LibraryWatchEvent`: `{ rootId: number, added: number, updated: number, removed: number }` | Tras aplicar cambios detectados por la vigilancia de carpetas (agrupados con *debounce* de 2 s) |
| `loudness://progress` *(v3)* | `LoudnessProgressEvent` | Máximo 4 Hz durante el análisis y una vez al terminar (`done` o `error`) |
| `player://audio-path` *(v3)* | `AudioPathInfo` | Al cambiar de pista, de dispositivo o de parámetros DSP/EQ |
| `scrobble://status` *(v3)* | `ScrobbleStatus` | Al cambiar la conexión, la cola pendiente o al producirse un error |
| `subsonic://status` *(v3)* | `SubsonicServerStatus` | Al arrancar/parar el servidor, cambiar `activeStreams` o producirse un error |
| `download://progress` *(v4)* | `DownloadItem` | Máximo 4 Hz por descarga durante `downloading` y siempre en cambios de estado (`queued`, `probing`, `processing`, `done`, `error`, `cancelled`) |
| `metadata://progress` *(v5)* | `MetadataProgressEvent` | Una vez por pista durante `tracks_metadata_autofill` |
| `download://tools` *(v4)* | `DownloadToolsProgressEvent` | Throttled durante descarga/verificación de herramientas y una vez al cerrar en `'done'` o `'error'` |
