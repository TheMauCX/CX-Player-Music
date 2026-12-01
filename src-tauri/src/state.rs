//! Tipos compartidos de dominio/IPC y estado global de CX Player (`docs/contracts/ipc.md`).

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::audio::AudioEngine;
use crate::db::Db;
use crate::error::ErrorCode;
use crate::queue::QueueManager;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RootKind {
    Local,
    Drive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Root {
    pub id: i64,
    pub path: String,
    pub kind: RootKind,
    pub added_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortKey {
    Title,
    Artist,
    Album,
    DurationMs,
    AddedAt,
    PlayCount,
    Year,
    /// Fecha de modificación del archivo.
    Mtime,
    /// Fecha de creación del archivo.
    Ctime,
}

/// Campo de fecha sobre el que se filtra en `TracksQueryParams`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DateField {
    Mtime,
    Ctime,
    AddedAt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortDir {
    Asc,
    Desc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackLink {
    pub platform: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackRow {
    pub id: i64,
    pub root_id: i64,
    pub path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<i32>,
    pub disc_no: Option<i32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub duration_ms: Option<i64>,
    pub artwork_path: Option<String>,
    pub dominant_color: Option<String>,
    pub favorite: bool,
    pub play_count: i64,
    pub last_played_at: Option<i64>,
    pub added_at: i64,
    /// Fecha de modificación del archivo (segundos Unix).
    pub mtime: i64,
    /// Fecha de creación del archivo (segundos Unix), si el sistema la informa.
    pub ctime: Option<i64>,
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackDetail {
    pub id: i64,
    pub root_id: i64,
    pub path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<i32>,
    pub disc_no: Option<i32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub duration_ms: Option<i64>,
    pub artwork_path: Option<String>,
    pub dominant_color: Option<String>,
    pub favorite: bool,
    pub play_count: i64,
    pub last_played_at: Option<i64>,
    pub added_at: i64,
    pub missing: bool,
    pub size: i64,
    pub mtime: i64,
    pub ctime: Option<i64>,
    pub sample_rate: Option<i32>,
    pub bitrate: Option<i32>,
    pub codec: Option<String>,
    pub replaygain_db: Option<f64>,
    pub root_kind: RootKind,
    pub links: Vec<TrackLink>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub custom_tags: Vec<String>,
    #[serde(default)]
    pub waveform: Option<Vec<f32>>,
    #[serde(default)]
    pub resume_pos_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackPatch {
    pub title: Option<Option<String>>,
    pub artist: Option<Option<String>>,
    pub album: Option<Option<String>>,
    pub album_artist: Option<Option<String>>,
    pub track_no: Option<Option<i32>>,
    pub disc_no: Option<Option<i32>>,
    pub year: Option<Option<i32>>,
    pub genre: Option<Option<String>>,
    #[serde(default)]
    pub notes: Option<Option<String>>,
    #[serde(default)]
    pub custom_tags: Option<Option<Vec<String>>>,
    #[serde(default)]
    pub replaygain_db: Option<Option<f64>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TracksQueryParams {
    pub search: Option<String>,
    pub sort: Option<SortKey>,
    pub dir: Option<SortDir>,
    pub offset: i64,
    pub limit: i64,
    pub playlist_id: Option<i64>,
    pub favorites_only: Option<bool>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub folder_prefix: Option<String>,
    #[serde(default)]
    pub custom_tag: Option<String>,
    /// Campo de fecha a filtrar (`mtime`, `ctime` o `addedAt`).
    #[serde(default)]
    pub date_field: Option<DateField>,
    /// Límite inferior inclusivo (segundos Unix).
    #[serde(default)]
    pub date_from: Option<i64>,
    /// Límite superior exclusivo (segundos Unix).
    #[serde(default)]
    pub date_to: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TracksQueryResult {
    pub total: i64,
    pub items: Vec<TrackRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumSummary {
    pub album: String,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub track_count: i64,
    pub duration_ms: i64,
    pub artwork_path: Option<String>,
    pub dominant_color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistSummary {
    pub artist: String,
    pub album_count: i64,
    pub track_count: i64,
    pub duration_ms: i64,
    pub artwork_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderNode {
    pub path: String,
    pub name: String,
    pub root_kind: RootKind,
    pub track_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    Off,
    One,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueAddMode {
    Next,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerStatus {
    Playing,
    Paused,
    Stopped,
    Loading,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueState {
    pub track_ids: Vec<i64>,
    pub original_track_ids: Vec<i64>,
    pub current_index: Option<usize>,
    pub repeat: RepeatMode,
    pub shuffle: bool,
}

impl Default for QueueState {
    fn default() -> Self {
        Self {
            track_ids: Vec::new(),
            original_track_ids: Vec::new(),
            current_index: None,
            repeat: RepeatMode::Off,
            shuffle: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AbLoop {
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmartRuleField {
    Title,
    Artist,
    Album,
    Genre,
    Year,
    PlayCount,
    Favorite,
    RootKind,
    CustomTags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmartRuleOp {
    Contains,
    Equals,
    Gte,
    Lte,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartRule {
    pub field: SmartRuleField,
    pub op: SmartRuleOp,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartPlaylistRules {
    pub match_all: bool,
    pub rules: Vec<SmartRule>,
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub rules_json: Option<String>,
    pub created_at: i64,
    pub position: f64,
    pub track_count: i64,
    #[serde(default)]
    pub folder_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricsSource {
    Local,
    Embedded,
    Lrclib,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsData {
    pub track_id: i64,
    pub synced_lrc: Option<String>,
    pub plain_text: Option<String>,
    pub source: LyricsSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreResult {
    pub imported_playlists: usize,
    pub updated_tracks: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UiStyle {
    #[default]
    Neumorphic,
    RetroJp,
    Bw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualizerMode {
    Bars,
    SmileCurve,
    Off,
}

fn default_true() -> bool {
    true
}

fn default_ui_scale() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub ui_style: UiStyle,
    pub theme: ThemeMode,
    pub high_contrast: bool,
    pub close_to_tray: bool,
    pub maucx_halo: bool,
    pub visualizer_mode: VisualizerMode,
    pub rescan_interval_minutes: u32,
    #[serde(default = "default_true")]
    pub replaygain_enabled: bool,
    #[serde(default)]
    pub replaygain_preamp_db: f32,
    #[serde(default)]
    pub audio_device: Option<String>,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default)]
    pub auto_backup_drive: bool,
    #[serde(default)]
    pub backup_path: Option<String>,
    #[serde(default = "default_true")]
    pub mini_player_always_on_top: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub catalog_url: Option<String>,
    #[serde(default = "default_true")]
    pub catalog_auto_sync: bool,
    #[serde(default)]
    pub catalog_dest_dir: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ui_style: UiStyle::Neumorphic,
            theme: ThemeMode::Dark,
            high_contrast: false,
            close_to_tray: true,
            maucx_halo: true,
            visualizer_mode: VisualizerMode::Bars,
            rescan_interval_minutes: 30,
            replaygain_enabled: true,
            replaygain_preamp_db: 0.0,
            audio_device: None,
            ui_scale: 1.0,
            auto_backup_drive: false,
            backup_path: None,
            mini_player_always_on_top: true,
            auto_check_updates: true,
            catalog_url: None,
            catalog_auto_sync: true,
            catalog_dest_dir: None,
        }
    }
}

/// Información de actualización disponible devuelta por `app_check_update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub available: bool,
    pub current_version: String,
    pub version: Option<String>,
    pub body: Option<String>,
    pub date: Option<String>,
}

/// Etapa del proceso de descarga e instalación de una actualización.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateStage {
    Downloading,
    Installing,
    Restarting,
    Error,
}

/// Progreso de una actualización emitido por `app://update-progress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub stage: UpdateStage,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u8>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerStateEvent {
    pub status: PlayerStatus,
    pub track_id: Option<i64>,
    pub duration_ms: Option<i64>,
    pub volume: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerPositionEvent {
    pub position_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerErrorEvent {
    pub track_id: Option<i64>,
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanPhase {
    Listing,
    Reading,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryScanEvent {
    pub root_id: i64,
    pub scanned: usize,
    pub total: usize,
    pub phase: ScanPhase,
    pub current_path: Option<String>,
}

/// Operación de paquete de biblioteca en curso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackOperation {
    Export,
    Import,
}

/// Fase de una operación de paquete de biblioteca.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackPhase {
    Working,
    Done,
    Error,
}

/// Progreso de exportación/importación de un paquete de biblioteca (`pack://progress`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackProgressEvent {
    pub operation: PackOperation,
    pub phase: PackPhase,
    pub done: u64,
    pub total: u64,
    /// Archivo actual, resultado final o mensaje de error según la fase.
    pub message: Option<String>,
}

/// Entrada de pista dentro del manifiesto de catálogo remoto (`CatalogManifest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogTrackEntry {
    pub key: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub links: Vec<TrackLink>,
    #[serde(default, alias = "lrcUrl")]
    pub lyrics_url: Option<String>,
    #[serde(default, alias = "lrcSha256")]
    pub lyrics_sha256: Option<String>,
}

/// Tipo de portada propia incluida en el catálogo remoto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CatalogCoverKind {
    Album,
    Artist,
}

/// Entrada de portada propia dentro del manifiesto de catálogo remoto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogCoverEntry {
    pub kind: CatalogCoverKind,
    pub name: String,
    pub file: String,
    pub url: String,
    pub sha256: String,
}

/// Manifiesto de catálogo remoto sincronizable (`docs/contracts/ipc.md` §2.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogManifest {
    pub format: String,
    pub version: u32,
    pub id: String,
    pub name: String,
    pub updated_at: i64,
    #[serde(default)]
    pub tracks: Vec<CatalogTrackEntry>,
    #[serde(default)]
    pub covers: Vec<CatalogCoverEntry>,
}

/// Resultado de comprobar el catálogo remoto respecto al estado local.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogCheckResult {
    pub manifest_name: String,
    pub updated_at: i64,
    pub total_tracks: usize,
    pub new_or_updated_tracks: usize,
    pub pending_bytes: u64,
    pub pending_keys: Vec<String>,
    pub up_to_date: bool,
}

/// Fase de sincronización del catálogo remoto (`docs/contracts/ipc.md` §2.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CatalogSyncPhase {
    Checking,
    Downloading,
    Applying,
    Done,
    Error,
}

/// Evento de progreso de sincronización de catálogo emitido por `catalog://sync`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSyncProgressEvent {
    pub phase: CatalogSyncPhase,
    pub done_files: usize,
    pub total_files: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub current_file: Option<String>,
    pub added_tracks: usize,
    pub message: Option<String>,
}

/// Estado global gestionado por Tauri (`app.manage(AppState)`), ampliado en WP08 y Fase 2 (WP16).
pub struct AppState {
    pub db: Arc<Db>,
    pub audio_engine: Arc<Mutex<AudioEngine>>,
    pub queue: Arc<Mutex<QueueManager>>,
    pub status: Mutex<PlayerStatus>,
    pub current_track_id: Mutex<Option<i64>>,
    pub duration_ms: Mutex<Option<i64>>,
    pub volume: Mutex<f32>,
    pub last_position_ms: Mutex<u64>,
    pub ab_loop: Mutex<AbLoop>,
    pub sleep_timer_deadline: Mutex<Option<std::time::Instant>>,
    pub scan_cancel: Arc<AtomicBool>,
    pub viz_enabled: Arc<AtomicBool>,
    pub cache_dir: PathBuf,
    pub catalog_sync_lock: Arc<tokio::sync::Mutex<()>>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("cache_dir", &self.cache_dir)
            .finish()
    }
}

impl AppState {
    pub fn new(
        db: Arc<Db>,
        audio_engine: Arc<Mutex<AudioEngine>>,
        queue: Arc<Mutex<QueueManager>>,
        cache_dir: PathBuf,
    ) -> Self {
        Self {
            db,
            audio_engine,
            queue,
            status: Mutex::new(PlayerStatus::Stopped),
            current_track_id: Mutex::new(None),
            duration_ms: Mutex::new(None),
            volume: Mutex::new(1.0),
            last_position_ms: Mutex::new(0),
            ab_loop: Mutex::new(AbLoop::default()),
            sleep_timer_deadline: Mutex::new(None),
            scan_cancel: Arc::new(AtomicBool::new(false)),
            viz_enabled: Arc::new(AtomicBool::new(true)),
            cache_dir,
            catalog_sync_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        let db = Arc::new(
            Db::open_in_memory().unwrap_or_else(|e| panic!("Failed to open in-memory db: {e}")),
        );
        let (audio_engine, _) = AudioEngine::spawn(|| Ok(crate::audio::HeadlessBackend::new(1.0)))
            .unwrap_or_else(|e| panic!("Failed to spawn headless engine: {e}"));
        let queue = Arc::new(Mutex::new(QueueManager::new()));
        let cache_dir = std::env::temp_dir().join("cx_default_cache");
        Self::new(db, Arc::new(Mutex::new(audio_engine)), queue, cache_dir)
    }
}
