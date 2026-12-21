/**
 * Tipos compartidos congelados de la frontera IPC (WP01 + Fase 2 WP16 + Fase 7 v3 WP39 + Fase 8 v4 WP52).
 * Los campos `// v3` y `// v4` son opcionales para mantener compatibilidad con datos anteriores.
 * Espejo exacto campo a campo de `docs/contracts/ipc.md` y `src-tauri/src/{error.rs, state.rs}`.
 */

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
  | 'AUTH_ERROR' // v3
  | 'TOOL_ERROR'; // v4

export interface AppError {
  code: ErrorCode;
  message: string;
}

export type RootKind = 'local' | 'drive';

export interface Root {
  id: number;
  path: string;
  kind: RootKind;
  addedAt: number;
}

export type SortKey =
  | 'title'
  | 'artist'
  | 'album'
  | 'durationMs'
  | 'addedAt'
  | 'playCount'
  | 'year'
  /** Fecha de modificación del archivo. */
  | 'mtime'
  /** Fecha de creación del archivo. */
  | 'ctime'
  /** v3: valoración (NULL al final). */
  | 'rating'
  /** v3: última escucha (NULL al final). */
  | 'lastPlayedAt'
  /** v3: número de saltos. */
  | 'skipCount';

/** Campo de fecha sobre el que se filtra una consulta de pistas. */
export type DateField = 'mtime' | 'ctime' | 'addedAt';

export type SortDir = 'asc' | 'desc';

export type LinkPlatform = 'youtube' | 'soundcloud' | 'bandcamp' | 'spotify' | 'other';

export interface TrackLink {
  platform: LinkPlatform | (string & {});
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
  /** Fecha de modificación del archivo (segundos Unix). */
  mtime: number;
  /** Fecha de creación del archivo (segundos Unix); `null` si el sistema no la informa. */
  ctime: number | null;
  missing: boolean;
  /** v3: valoración 1..5 (`null` = sin valorar). */
  rating?: number | null;
}

/** v3: rol de un artista dentro de una pista. */
export type ArtistRole = 'main' | 'feat' | 'album';

/** v3: artista normalizado de una pista. */
export interface TrackArtist {
  name: string;
  role: ArtistRole;
}

/** v3: origen del valor de ReplayGain. */
export type ReplayGainSource = 'tag' | 'analyzed';

export interface TrackDetail extends TrackRow {
  size: number;
  mtime: number;
  sampleRate: number | null;
  bitrate: number | null;
  codec: string | null;
  replaygainDb: number | null;
  rootKind: RootKind;
  links: TrackLink[];
  notes?: string | null;
  customTags?: string[];
  waveform?: number[] | null;
  resumePosMs?: number | null;
  skipCount?: number; // v3
  titleSort?: string | null; // v3
  artistSort?: string | null; // v3
  albumSort?: string | null; // v3
  albumArtistSort?: string | null; // v3
  replaygainSource?: ReplayGainSource | null; // v3
  /** v3: sonoridad integrada EBU R128 (LUFS). */
  loudnessLufs?: number | null;
  eqPresetId?: number | null; // v3
  artists?: TrackArtist[]; // v3
  genres?: string[]; // v3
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
  rating?: number | null; // v3
  titleSort?: string | null; // v3
  artistSort?: string | null; // v3
  albumSort?: string | null; // v3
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
  /** Campo de fecha a filtrar; por defecto `mtime` si hay `dateFrom`/`dateTo`. */
  dateField?: DateField;
  /** Límite inferior inclusivo (segundos Unix). */
  dateFrom?: number;
  /** Límite superior exclusivo (segundos Unix). */
  dateTo?: number;
  /** v3: género exacto (`track_genre.name`). */
  genre?: string;
  /** v3: año mínimo inclusivo. */
  yearFrom?: number;
  /** v3: año máximo inclusivo. */
  yearTo?: number;
  /** v3: valoración mínima 1..5. */
  minRating?: number;
  /** v3: solo pistas con archivo perdido. */
  missingOnly?: boolean;
  /** v3: búsqueda tolerante a erratas. */
  fuzzy?: boolean;
  /** v3: orden natural; por defecto `Settings.naturalSort`. */
  naturalSort?: boolean;
}

export interface TracksQueryResult {
  total: number;
  items: TrackRow[];
}

export interface LibraryCounts {
  total: number;
  favorites: number;
}

export interface DailyActivityPoint {
  day: string;
  plays: number;
  listenedMs: number;
}

export interface DailyActivityResult {
  days: DailyActivityPoint[];
  currentStreakDays: number;
  longestStreakDays: number;
  activeDays: number;
}

export interface CodecBreakdown {
  codec: string;
  count: number;
  bytes: number;
}

export interface LibraryStorageSummary {
  totalTracks: number;
  totalDurationMs: number;
  totalBytes: number;
  losslessTracks: number;
  losslessPct: number;
  codecs: CodecBreakdown[];
}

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

/** v3: resumen de la vista Géneros. */
export interface GenreSummary {
  genre: string;
  trackCount: number;
  durationMs: number;
  artworkPath: string | null;
}

/** v3: resumen de la vista Años/Décadas. */
export interface YearSummary {
  year: number | null;
  decade: number | null;
  trackCount: number;
  durationMs: number;
}

/** v3: criterio de agrupación de duplicados. */
export type DuplicateReason = 'metadata' | 'fileSize';

/** v3: grupo de pistas duplicadas (>= 2 ids). */
export interface DuplicateGroup {
  reason: DuplicateReason;
  trackIds: number[];
}

export type RepeatMode = 'off' | 'one' | 'all';
/** v3: `afterLastInserted` encadena tras lo último insertado con `next`/`afterLastInserted`. */
export type QueueAddMode = 'next' | 'end' | 'afterLastInserted';
export type PlayerStatus = 'playing' | 'paused' | 'stopped' | 'loading';

export interface QueueState {
  trackIds: number[];
  originalTrackIds: number[];
  currentIndex: number | null;
  repeat: RepeatMode;
  shuffle: boolean;
  /** v3: repeticiones restantes de la pista actual (`null` = desactivado). */
  repeatN?: number | null;
  /** v3: índice de la última pista insertada con `next`/`afterLastInserted`. */
  lastInsertedIndex?: number | null;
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
  | 'rating' // v3
  | 'lastPlayedAt' // v3
  | 'addedAt' // v3
  | 'durationMs' // v3
  | 'codec' // v3
  | 'skipCount'; // v3

export type SmartRuleOp =
  | 'contains'
  | 'equals'
  | 'gte'
  | 'lte'
  | 'notContains' // v3
  | 'between' // v3: value = "min..max"
  | 'inLastDays' // v3: value = días
  | 'notInLastDays' // v3: incluye fechas NULL
  | 'isEmpty'; // v3: NULL o vacío

export interface SmartRule {
  field: SmartRuleField;
  op: SmartRuleOp;
  value: string;
}

export interface SmartPlaylistRules {
  matchAll: boolean;
  rules: SmartRule[];
  limit?: number | null;
  /** v3: orden aplicado antes de `limit`. */
  sortBy?: SortKey | null;
  sortDir?: SortDir | null; // v3
}

export interface Playlist {
  id: number;
  name: string;
  rulesJson: string | null;
  createdAt: number;
  position: number;
  trackCount: number;
  folderName?: string | null;
}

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

export type UiStyle = 'neumorphic' | 'retro-jp' | 'bw';
export type ThemeMode = 'dark' | 'light';
export type VisualizerMode = 'bars' | 'smile_curve' | 'off';

export const DEFAULT_CATALOG_URL =
  'https://github.com/TheMauCX/CX-Music-Catalog/releases/latest/download/catalog.json';

export interface Settings {
  uiStyle?: UiStyle;
  theme: ThemeMode;
  highContrast: boolean;
  closeToTray: boolean;
  maucxHalo: boolean;
  visualizerMode: VisualizerMode;
  rescanIntervalMinutes: number;
  replaygainEnabled?: boolean;
  replaygainPreampDb?: number;
  audioDevice?: string | null;
  uiScale?: number;
  autoBackupDrive?: boolean;
  backupPath?: string | null;
  miniPlayerAlwaysOnTop?: boolean;
  minimizeToMiniPlayer?: boolean;
  openFileFocusNowPlaying?: boolean;
  autoCheckUpdates?: boolean;
  catalogUrl?: string | null;
  catalogAutoSync?: boolean;
  catalogDestDir?: string | null;
  // --- v3 (Fase 7): biblioteca ---
  libraryExcludedPaths?: string[];
  minTrackDurationS?: number;
  minTrackSizeKb?: number;
  artistSeparators?: string[];
  genreSeparators?: string[];
  watchFolders?: boolean;
  useFolderCovers?: boolean;
  naturalSort?: boolean;
  // --- v3: audio ---
  eq?: EqState;
  perTrackEq?: boolean;
  dsp?: DspConfig;
  pauseOnHeadphoneDisconnect?: boolean;
  followDefaultDevice?: boolean;
  // --- v3: historial ---
  playCountThresholdPct?: number;
  playCountMinSeconds?: number;
  // --- v3: letras y visual ---
  lyricsAutoFetch?: boolean;
  coverAutoFetch?: boolean;
  /** v5: completa metadatos en línea al terminar cada descarga de yt-dlp. */
  metadataAutoFetch?: boolean;
  dynamicColors?: boolean;
  showMoodbar?: boolean;
  // --- v3: integraciones (tokens y contraseñas viven en keyring, nunca aquí) ---
  globalShortcutsEnabled?: boolean;
  globalShortcuts?: ShortcutBinding[];
  discordRpc?: boolean;
  scrobbleListenbrainz?: boolean;
  scrobbleLastfm?: boolean;
  subsonicServer?: SubsonicServerConfig;
  // --- v4 (Fase 8): descargas con yt-dlp (desactivado por defecto) ---
  downloads?: DownloadSettings;
  // --- v6 (Híbrido Mochy): portadas animadas y Explorar Online ---
  animatedCovers?: boolean;
  onlineEnabled?: boolean;
  onlineStreamEngine?: OnlineStreamEngine;
}

// ---------------------------------------------------------------------------
// v3 (Fase 7, WP39): audio, historial, marcadores e integraciones (ipc.md §2.10–§2.14)
// ---------------------------------------------------------------------------

export type EqBandKind = 'peaking' | 'lowShelf' | 'highShelf' | 'lowPass' | 'highPass';

export interface EqBand {
  kind: EqBandKind;
  /** 20..20000 */
  freqHz: number;
  /** -24..24 (ignorado en lowPass/highPass) */
  gainDb: number;
  /** 0.1..10 */
  q: number;
}

export type EqPresetSource = 'builtin' | 'user' | 'autoeq';

export interface EqPreset {
  id: number;
  name: string;
  preampDb: number;
  /** Máximo 10 bandas. */
  bands: EqBand[];
  source: EqPresetSource;
  createdAt: number;
}

export interface EqPresetInput {
  id?: number | null;
  name: string;
  preampDb: number;
  bands: EqBand[];
}

export interface EqState {
  enabled: boolean;
  /** `null` = curva personalizada en `bands`. */
  presetId: number | null;
  preampDb: number;
  bands: EqBand[];
}

export const DEFAULT_EQ_STATE: Readonly<EqState> = {
  enabled: false,
  presetId: null,
  preampDb: 0,
  bands: [],
};

export interface DspConfig {
  /** 0..12000 (0 = desactivado, se mantiene gapless). */
  crossfadeMs: number;
  crossfadeOnManualSkip: boolean;
  skipSilence: boolean;
  /** 0.5..2.0 */
  speed: number;
  preservePitch: boolean;
  mono: boolean;
}

export const DEFAULT_DSP_CONFIG: Readonly<DspConfig> = {
  crossfadeMs: 0,
  crossfadeOnManualSkip: false,
  skipSilence: false,
  speed: 1.0,
  preservePitch: true,
  mono: false,
};

export interface AudioPathStage {
  label: string;
  detail: string;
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
  bitPerfect: boolean;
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

export interface HistoryQueryParams {
  offset: number;
  /** Máximo 500. */
  limit: number;
  from?: number;
  to?: number;
  trackId?: number;
  includeSkipped?: boolean;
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
  from?: number;
  to?: number;
}

export interface TopTrack {
  trackId: number;
  plays: number;
  listenedMs: number;
}

export interface TopArtist {
  artist: string;
  plays: number;
  listenedMs: number;
}

export interface TopGenre {
  genre: string;
  plays: number;
  listenedMs: number;
}

export interface StatsSummary {
  from: number | null;
  to: number | null;
  totalPlays: number;
  totalListenedMs: number;
  uniqueTracks: number;
  uniqueArtists: number;
  topTracks: TopTrack[];
  topArtists: TopArtist[];
  topGenres: TopGenre[];
  /** Longitud exacta 24 (hora local). */
  playsByHour: number[];
  /** Longitud exacta 7 (0 = lunes). */
  playsByWeekday: number[];
}

export interface WrappedReport extends StatsSummary {
  year: number;
  topMonth: number | null;
  longestStreakDays: number;
  newDiscoveries: number;
  firstTrackId: number | null;
}

export interface OnThisDayGroup {
  yearsAgo: number;
  trackIds: number[];
}

export interface Bookmark {
  id: number;
  trackId: number;
  positionMs: number;
  label: string | null;
  createdAt: number;
}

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
  /** Sintaxis de tauri-plugin-global-shortcut, ej. "Ctrl+Alt+Space". */
  accelerator: string;
}

export const DEFAULT_SHORTCUTS: readonly ShortcutBinding[] = [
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
  error: string | null;
}

export type ScrobbleService = 'listenbrainz' | 'lastfm';

export interface ScrobbleAuthStart {
  service: ScrobbleService;
  /** lastfm: URL a abrir en el navegador; listenbrainz: `null` (el usuario pega su token). */
  authUrl: string | null;
}

export interface ScrobbleStatus {
  service: ScrobbleService;
  enabled: boolean;
  connected: boolean;
  username: string | null;
  pending: number;
  lastError: string | null;
}

export interface SubsonicServerConfig {
  enabled: boolean;
  /** 1024..65535 */
  port: number;
  /** false = solo 127.0.0.1; true = red local. */
  bindLan: boolean;
  /** La contraseña vive en keyring. */
  username: string;
}

export const DEFAULT_SUBSONIC_SERVER: Readonly<SubsonicServerConfig> = {
  enabled: false,
  port: 4533,
  bindLan: false,
  username: 'cx',
};

export interface SubsonicServerStatus {
  running: boolean;
  address: string | null;
  port: number;
  activeStreams: number;
  error: string | null;
}

export interface LibraryWatchEvent {
  rootId: number;
  added: number;
  updated: number;
  removed: number;
}

/** Moodbar: longitud exacta 3 × 200, `[graves, medios, agudos]` en 0..1 por segmento. */
export type MoodbarData = number[];

// ---------------------------------------------------------------------------
// v4 (Fase 8, WP52): descargas con yt-dlp (ipc.md §2.15)
// ---------------------------------------------------------------------------

export type DownloadStatus =
  'queued' | 'probing' | 'downloading' | 'processing' | 'done' | 'error' | 'cancelled';

export type JsRuntimeKind = 'deno' | 'quickjs';

export interface ToolInfo {
  installed: boolean;
  version: string | null;
  path: string | null;
  /** Unix timestamp en segundos (para aviso de > 30 días). */
  installedAt?: number | null;
}

export interface DownloadToolsStatus {
  ytdlp: ToolInfo;
  jsRuntime: ToolInfo;
  jsRuntimeKind?: JsRuntimeKind | null;
  updateAvailable: boolean;
  /** `true` si `yt-dlp` supera 30 días desde su instalación. */
  staleWarning?: boolean;
}

export type DownloadToolsPhase =
  'checking' | 'downloading' | 'verifying' | 'extracting' | 'done' | 'error';

export type DownloadToolTarget = 'ytdlp' | 'jsRuntime';

export interface DownloadToolsProgressEvent {
  tool: DownloadToolTarget;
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
  truncated: boolean;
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
  enabled: boolean;
  disclaimerAccepted: boolean;
  destDir: string | null;
  /** 1..3 */
  maxConcurrent: number;
  /** 0 = sin límite */
  maxFileSizeMb?: number;
}

export const DEFAULT_DOWNLOAD_SETTINGS: Readonly<DownloadSettings> = {
  enabled: false,
  disclaimerAccepted: false,
  destDir: null,
  maxConcurrent: 2,
  maxFileSizeMb: 100,
};

export const DEFAULT_SETTINGS: Readonly<Settings> = {
  uiStyle: 'neumorphic',
  theme: 'dark',
  highContrast: false,
  closeToTray: true,
  maucxHalo: true,
  visualizerMode: 'bars',
  rescanIntervalMinutes: 30,
  replaygainEnabled: true,
  replaygainPreampDb: 0,
  audioDevice: null,
  uiScale: 1.0,
  autoBackupDrive: false,
  backupPath: null,
  miniPlayerAlwaysOnTop: true,
  minimizeToMiniPlayer: true,
  openFileFocusNowPlaying: true,
  autoCheckUpdates: true,
  catalogUrl: null,
  catalogAutoSync: true,
  catalogDestDir: null,
  libraryExcludedPaths: [],
  minTrackDurationS: 0,
  minTrackSizeKb: 0,
  artistSeparators: [';', ' feat. ', ' ft. ', ' featuring '],
  genreSeparators: [';', '/', ','],
  watchFolders: true,
  useFolderCovers: true,
  naturalSort: true,
  eq: DEFAULT_EQ_STATE,
  perTrackEq: true,
  dsp: DEFAULT_DSP_CONFIG,
  pauseOnHeadphoneDisconnect: true,
  followDefaultDevice: true,
  playCountThresholdPct: 50,
  playCountMinSeconds: 30,
  lyricsAutoFetch: false,
  coverAutoFetch: false,
  metadataAutoFetch: false,
  dynamicColors: false,
  showMoodbar: false,
  globalShortcutsEnabled: false,
  globalShortcuts: [...DEFAULT_SHORTCUTS],
  discordRpc: false,
  scrobbleListenbrainz: false,
  scrobbleLastfm: false,
  subsonicServer: DEFAULT_SUBSONIC_SERVER,
  downloads: DEFAULT_DOWNLOAD_SETTINGS,
  animatedCovers: true,
  onlineEnabled: true,
  onlineStreamEngine: 'innertube',
};

export interface PlayerStateEvent {
  status: PlayerStatus;
  trackId: number | null;
  durationMs: number | null;
  volume: number;
}

export interface PlayerPositionEvent {
  positionMs: number;
}

export interface PlayerErrorEvent {
  trackId: number | null;
  code: ErrorCode;
  message: string;
}

export type VizBandsEvent = number[];

export type ScanPhase = 'listing' | 'reading' | 'done';

export interface LibraryScanEvent {
  rootId: number;
  scanned: number;
  total: number;
  phase: ScanPhase;
  currentPath?: string | null;
}

export type PackOperation = 'export' | 'import';
export type PackPhase = 'working' | 'done' | 'error';

/** Progreso de exportación/importación de un paquete de biblioteca (`pack://progress`). */
export interface PackProgressEvent {
  operation: PackOperation;
  phase: PackPhase;
  done: number;
  total: number;
  /** Archivo actual, resultado final o mensaje de error según la fase. */
  message: string | null;
}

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

export interface CatalogTrackEntry {
  key: string;
  url: string;
  sha256: string;
  size: number;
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
  format: string;
  version: number;
  id: string;
  name: string;
  updatedAt: number;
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

export const IPC_EVENTS = {
  PLAYER_STATE: 'player://state',
  PLAYER_POSITION: 'player://position',
  PLAYER_ERROR: 'player://error',
  VIZ_BANDS: 'viz://bands',
  QUEUE_CHANGED: 'queue://changed',
  LIBRARY_SCAN: 'library://scan',
  PACK_PROGRESS: 'pack://progress',
  ENTER_MINI_MODE: 'app://enter-mini-mode',
  EXIT_MINI_MODE: 'app://exit-mini-mode',
  UPDATE_PROGRESS: 'app://update-progress',
  CATALOG_SYNC: 'catalog://sync',
  LIBRARY_WATCH: 'library://watch', // v3
  LOUDNESS_PROGRESS: 'loudness://progress', // v3
  AUDIO_PATH: 'player://audio-path', // v3
  SCROBBLE_STATUS: 'scrobble://status', // v3
  SUBSONIC_STATUS: 'subsonic://status', // v3
  DOWNLOAD_PROGRESS: 'download://progress', // v4
  DOWNLOAD_TOOLS: 'download://tools', // v4
  METADATA_PROGRESS: 'metadata://progress', // v5
} as const;

// ---------------------------------------------------------------------------
// Metadatos en línea (v5, `docs/contracts/ipc.md` §2.16)
// ---------------------------------------------------------------------------

export type MetadataSource = 'deezer' | 'itunes';

export interface MetadataCandidate {
  source: MetadataSource;
  sourceId: string;
  title: string;
  artist: string;
  album: string | null;
  albumArtist: string | null;
  year: number | null;
  trackNo: number | null;
  discNo: number | null;
  genre: string | null;
  durationMs: number | null;
  coverUrl: string | null;
  thumbUrl: string | null;
  /** 0..1: parecido con la pista (título, artista y duración). */
  score: number;
}

export interface MetadataApplyOptions {
  /** false: solo rellena campos vacíos (y la portada si no hay). */
  overwrite: boolean;
  includeCover: boolean;
  writeToFile: boolean;
}

export interface MetadataAutofillResult {
  updated: number;
  unchanged: number;
  notFound: number;
  failed: number;
}

export interface MetadataProgressEvent {
  done: number;
  total: number;
  trackId: number | null;
}

/** Puntuación mínima con la que el autocompletado aplica un candidato sin preguntar. */
export const METADATA_AUTOFILL_MIN_SCORE = 0.8;

// ---------------------------------------------------------------------------
// Híbrido Mochy (v6, `docs/contracts/ipc.md` §2.17)
// ---------------------------------------------------------------------------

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
  words: RichLyricWord[];
}

export interface RichLyricsData {
  trackId: number;
  provider: string;
  wordSynced: boolean;
  lines: RichLyricLine[];
  plainText: string | null;
}

export interface AnimatedCoverResult {
  trackId: number;
  source: 'local' | 'online' | 'none';
  videoPath: string | null;
  mime: string | null;
}

export interface OnlineTrack {
  videoId: string;
  title: string;
  artist: string;
  album: string | null;
  durationMs: number | null;
  thumbnailUrl: string | null;
  url: string;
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
