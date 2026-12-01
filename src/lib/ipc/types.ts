/**
 * Tipos compartidos congelados de la frontera IPC (WP01 + Extensión Fase 2 WP16).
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
  | 'INTERNAL_ERROR';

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
  | 'ctime';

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
  notes?: string | null;
  customTags?: string[];
  waveform?: number[] | null;
  resumePosMs?: number | null;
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
  /** Campo de fecha a filtrar; por defecto `mtime` si hay `dateFrom`/`dateTo`. */
  dateField?: DateField;
  /** Límite inferior inclusivo (segundos Unix). */
  dateFrom?: number;
  /** Límite superior exclusivo (segundos Unix). */
  dateTo?: number;
}

export interface TracksQueryResult {
  total: number;
  items: TrackRow[];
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
  autoCheckUpdates?: boolean;
  catalogUrl?: string | null;
  catalogAutoSync?: boolean;
  catalogDestDir?: string | null;
}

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
  autoCheckUpdates: true,
  catalogUrl: null,
  catalogAutoSync: true,
  catalogDestDir: null,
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
} as const;
