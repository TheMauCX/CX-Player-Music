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
    /// v3: valoración (NULL al final).
    Rating,
    /// v3: última escucha (NULL al final).
    LastPlayedAt,
    /// v3: número de saltos.
    SkipCount,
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
    /// v3: valoración 1..5 (`None` = sin valorar).
    #[serde(default)]
    pub rating: Option<i32>,
}

/// v3: rol de un artista dentro de una pista (`track_artist.role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArtistRole {
    Main,
    Feat,
    Album,
}

/// v3: artista normalizado de una pista.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackArtist {
    pub name: String,
    pub role: ArtistRole,
}

/// v3: origen del valor de ReplayGain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplayGainSource {
    Tag,
    Analyzed,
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
    /// v3: valoración 1..5.
    #[serde(default)]
    pub rating: Option<i32>,
    #[serde(default)]
    pub skip_count: i64,
    #[serde(default)]
    pub title_sort: Option<String>,
    #[serde(default)]
    pub artist_sort: Option<String>,
    #[serde(default)]
    pub album_sort: Option<String>,
    #[serde(default)]
    pub album_artist_sort: Option<String>,
    #[serde(default)]
    pub replaygain_source: Option<ReplayGainSource>,
    /// v3: sonoridad integrada EBU R128 (LUFS).
    #[serde(default)]
    pub loudness_lufs: Option<f64>,
    #[serde(default)]
    pub eq_preset_id: Option<i64>,
    #[serde(default)]
    pub artists: Vec<TrackArtist>,
    #[serde(default)]
    pub genres: Vec<String>,
}

/// Parche parcial de metadatos (`ipc.md` §2.2): campo ausente = sin cambio,
/// `null` = borrar el valor, valor = asignarlo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackPatch {
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub artist: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub album: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub album_artist: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub track_no: Option<Option<i32>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub disc_no: Option<Option<i32>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub year: Option<Option<i32>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub genre: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub notes: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_tags: Option<Option<Vec<String>>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub replaygain_db: Option<Option<f64>>,
    /// v3: valoración 1..5 o `null` para quitarla.
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub rating: Option<Option<i32>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub title_sort: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub artist_sort: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub album_sort: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub album_artist_sort: Option<Option<String>>,
}

/// Deserializa un campo de doble opción: ausente → `None` (vía `default`),
/// `null` → `Some(None)` y un valor → `Some(Some(v))`.
fn double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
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
    /// v3: género exacto (`track_genre.name`, sin distinguir mayúsculas).
    #[serde(default)]
    pub genre: Option<String>,
    /// v3: año mínimo inclusivo.
    #[serde(default)]
    pub year_from: Option<i32>,
    /// v3: año máximo inclusivo.
    #[serde(default)]
    pub year_to: Option<i32>,
    /// v3: valoración mínima 1..5.
    #[serde(default)]
    pub min_rating: Option<i32>,
    /// v3: solo pistas con `missing = 1`.
    #[serde(default)]
    pub missing_only: Option<bool>,
    /// v3: búsqueda tolerante a erratas con `track_fts_tri`.
    #[serde(default)]
    pub fuzzy: Option<bool>,
    /// v3: orden natural (por defecto `Settings.natural_sort`).
    #[serde(default)]
    pub natural_sort: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TracksQueryResult {
    pub total: i64,
    pub items: Vec<TrackRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCounts {
    pub total: i64,
    pub favorites: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyActivityPoint {
    pub day: String,
    pub plays: i64,
    pub listened_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyActivityResult {
    pub days: Vec<DailyActivityPoint>,
    pub current_streak_days: i64,
    pub longest_streak_days: i64,
    pub active_days: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodecBreakdown {
    pub codec: String,
    pub count: i64,
    pub bytes: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStorageSummary {
    pub total_tracks: i64,
    pub total_duration_ms: i64,
    pub total_bytes: i64,
    pub lossless_tracks: i64,
    pub lossless_pct: f64,
    pub codecs: Vec<CodecBreakdown>,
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

/// v3: resumen de la vista Géneros.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenreSummary {
    pub genre: String,
    pub track_count: i64,
    pub duration_ms: i64,
    pub artwork_path: Option<String>,
}

/// v3: resumen de la vista Años/Décadas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearSummary {
    pub year: Option<i32>,
    pub decade: Option<i32>,
    pub track_count: i64,
    pub duration_ms: i64,
}

/// v3: criterio de agrupación de duplicados.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DuplicateReason {
    Metadata,
    FileSize,
}

/// v3: grupo de pistas duplicadas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub reason: DuplicateReason,
    pub track_ids: Vec<i64>,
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
    /// v3: encadena tras la última pista insertada con `Next`/`AfterLastInserted`.
    #[serde(rename = "afterLastInserted")]
    AfterLastInserted,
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
    /// v3: repeticiones restantes de la pista actual (`None` = desactivado).
    #[serde(default)]
    pub repeat_n: Option<u32>,
    /// v3: índice de la última pista insertada con `Next`/`AfterLastInserted`.
    #[serde(default)]
    pub last_inserted_index: Option<usize>,
}

impl Default for QueueState {
    fn default() -> Self {
        Self {
            track_ids: Vec::new(),
            original_track_ids: Vec::new(),
            current_index: None,
            repeat: RepeatMode::Off,
            shuffle: false,
            repeat_n: None,
            last_inserted_index: None,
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
    /// v3
    Rating,
    /// v3
    LastPlayedAt,
    /// v3
    AddedAt,
    /// v3
    DurationMs,
    /// v3
    Codec,
    /// v3
    SkipCount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmartRuleOp {
    Contains,
    Equals,
    Gte,
    Lte,
    /// v3
    #[serde(rename = "notContains")]
    NotContains,
    /// v3: `value = "min..max"`.
    Between,
    /// v3: `value` = días.
    #[serde(rename = "inLastDays")]
    InLastDays,
    /// v3: incluye fechas NULL.
    #[serde(rename = "notInLastDays")]
    NotInLastDays,
    /// v3: NULL o vacío.
    #[serde(rename = "isEmpty")]
    IsEmpty,
}

impl SmartRuleField {
    /// `true` para los campos añadidos en v3 (Fase 7).
    pub const fn is_v3(self) -> bool {
        matches!(
            self,
            Self::Rating
                | Self::LastPlayedAt
                | Self::AddedAt
                | Self::DurationMs
                | Self::Codec
                | Self::SkipCount
        )
    }
}

impl SmartRuleOp {
    /// `true` para los operadores añadidos en v3 (Fase 7).
    pub const fn is_v3(self) -> bool {
        matches!(
            self,
            Self::NotContains
                | Self::Between
                | Self::InLastDays
                | Self::NotInLastDays
                | Self::IsEmpty
        )
    }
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
    /// v3: orden aplicado antes de `limit`.
    #[serde(default)]
    pub sort_by: Option<SortKey>,
    /// v3
    #[serde(default)]
    pub sort_dir: Option<SortDir>,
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

fn default_artist_separators() -> Vec<String> {
    [";", " feat. ", " ft. ", " featuring "]
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

fn default_genre_separators() -> Vec<String> {
    [";", "/", ","].iter().map(|s| (*s).to_string()).collect()
}

fn default_play_count_threshold_pct() -> u32 {
    50
}

fn default_play_count_min_seconds() -> u32 {
    30
}

fn default_shortcuts() -> Vec<ShortcutBinding> {
    [
        (ShortcutAction::Toggle, "Ctrl+Alt+Space"),
        (ShortcutAction::Next, "Ctrl+Alt+Right"),
        (ShortcutAction::Prev, "Ctrl+Alt+Left"),
        (ShortcutAction::VolumeUp, "Ctrl+Alt+Up"),
        (ShortcutAction::VolumeDown, "Ctrl+Alt+Down"),
    ]
    .iter()
    .map(|(action, accelerator)| ShortcutBinding {
        action: *action,
        accelerator: (*accelerator).to_string(),
    })
    .collect()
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
    pub minimize_to_mini_player: bool,
    #[serde(default = "default_true")]
    pub open_file_focus_now_playing: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub catalog_url: Option<String>,
    #[serde(default = "default_true")]
    pub catalog_auto_sync: bool,
    #[serde(default)]
    pub catalog_dest_dir: Option<String>,
    // --- v3 (Fase 7): biblioteca ---
    #[serde(default)]
    pub library_excluded_paths: Vec<String>,
    #[serde(default)]
    pub min_track_duration_s: u32,
    #[serde(default)]
    pub min_track_size_kb: u32,
    #[serde(default = "default_artist_separators")]
    pub artist_separators: Vec<String>,
    #[serde(default = "default_genre_separators")]
    pub genre_separators: Vec<String>,
    #[serde(default = "default_true")]
    pub watch_folders: bool,
    #[serde(default = "default_true")]
    pub use_folder_covers: bool,
    #[serde(default = "default_true")]
    pub natural_sort: bool,
    // --- v3: audio ---
    #[serde(default)]
    pub eq: EqState,
    #[serde(default = "default_true")]
    pub per_track_eq: bool,
    #[serde(default)]
    pub dsp: DspConfig,
    #[serde(default = "default_true")]
    pub pause_on_headphone_disconnect: bool,
    #[serde(default = "default_true")]
    pub follow_default_device: bool,
    // --- v3: historial ---
    #[serde(default = "default_play_count_threshold_pct")]
    pub play_count_threshold_pct: u32,
    #[serde(default = "default_play_count_min_seconds")]
    pub play_count_min_seconds: u32,
    // --- v3: letras y visual ---
    #[serde(default)]
    pub lyrics_auto_fetch: bool,
    #[serde(default)]
    pub cover_auto_fetch: bool,
    /// v5: completa metadatos en línea (Deezer/iTunes) al terminar cada descarga de yt-dlp.
    #[serde(default)]
    pub metadata_auto_fetch: bool,
    #[serde(default)]
    pub dynamic_colors: bool,
    #[serde(default)]
    pub show_moodbar: bool,
    // --- v3: integraciones ---
    #[serde(default)]
    pub global_shortcuts_enabled: bool,
    #[serde(default = "default_shortcuts")]
    pub global_shortcuts: Vec<ShortcutBinding>,
    #[serde(default)]
    pub discord_rpc: bool,
    #[serde(default)]
    pub scrobble_listenbrainz: bool,
    #[serde(default)]
    pub scrobble_lastfm: bool,
    #[serde(default)]
    pub subsonic_server: SubsonicServerConfig,
    // --- v4 (Fase 8): descargas con yt-dlp (desactivado por defecto) ---
    #[serde(default)]
    pub downloads: DownloadSettings,
    // --- v6 (Híbrido Mochy): portadas animadas y Explorar Online ---
    #[serde(default = "default_true")]
    pub animated_covers: bool,
    #[serde(default = "default_true")]
    pub online_enabled: bool,
    #[serde(default)]
    pub online_stream_engine: OnlineStreamEngine,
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
            minimize_to_mini_player: true,
            open_file_focus_now_playing: true,
            auto_check_updates: true,
            catalog_url: None,
            catalog_auto_sync: true,
            catalog_dest_dir: None,
            library_excluded_paths: Vec::new(),
            min_track_duration_s: 0,
            min_track_size_kb: 0,
            artist_separators: default_artist_separators(),
            genre_separators: default_genre_separators(),
            watch_folders: true,
            use_folder_covers: true,
            natural_sort: true,
            eq: EqState::default(),
            per_track_eq: true,
            dsp: DspConfig::default(),
            pause_on_headphone_disconnect: true,
            follow_default_device: true,
            play_count_threshold_pct: default_play_count_threshold_pct(),
            play_count_min_seconds: default_play_count_min_seconds(),
            lyrics_auto_fetch: false,
            cover_auto_fetch: false,
            metadata_auto_fetch: false,
            dynamic_colors: false,
            show_moodbar: false,
            global_shortcuts_enabled: false,
            global_shortcuts: default_shortcuts(),
            discord_rpc: false,
            scrobble_listenbrainz: false,
            scrobble_lastfm: false,
            subsonic_server: SubsonicServerConfig::default(),
            downloads: DownloadSettings::default(),
            animated_covers: true,
            online_enabled: true,
            online_stream_engine: OnlineStreamEngine::default(),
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

// ---------------------------------------------------------------------------
// v3 (Fase 7, WP39): audio, historial, marcadores e integraciones (`ipc.md` §2.10–§2.14)
// ---------------------------------------------------------------------------

/// Tipo de filtro biquad de una banda de ecualizador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EqBandKind {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

/// Banda de ecualizador paramétrico.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqBand {
    pub kind: EqBandKind,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

/// Origen de un preset de ecualizador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EqPresetSource {
    Builtin,
    User,
    Autoeq,
}

/// Preset de ecualizador guardado (`eq_preset`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqPreset {
    pub id: i64,
    pub name: String,
    pub preamp_db: f32,
    pub bands: Vec<EqBand>,
    pub source: EqPresetSource,
    pub created_at: i64,
}

/// Datos para crear (`id = None`) o actualizar un preset de usuario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqPresetInput {
    #[serde(default)]
    pub id: Option<i64>,
    pub name: String,
    pub preamp_db: f32,
    pub bands: Vec<EqBand>,
}

/// Estado del ecualizador activo (persistido en `Settings.eq`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqState {
    pub enabled: bool,
    pub preset_id: Option<i64>,
    pub preamp_db: f32,
    pub bands: Vec<EqBand>,
}

/// Parámetros de procesado: crossfade, silencios, velocidad y mono (persistido en `Settings.dsp`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DspConfig {
    pub crossfade_ms: u32,
    pub crossfade_on_manual_skip: bool,
    pub skip_silence: bool,
    pub speed: f32,
    pub preserve_pitch: bool,
    pub mono: bool,
}

impl Default for DspConfig {
    fn default() -> Self {
        Self {
            crossfade_ms: 0,
            crossfade_on_manual_skip: false,
            skip_silence: false,
            speed: 1.0,
            preserve_pitch: true,
            mono: false,
        }
    }
}

/// Etapa de la ruta de audio (archivo → salida).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioPathStage {
    pub label: String,
    pub detail: String,
    pub active: bool,
}

/// Ruta de audio completa de la pista actual.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioPathInfo {
    pub track_id: Option<i64>,
    pub source_codec: Option<String>,
    pub source_sample_rate: Option<u32>,
    pub source_bit_depth: Option<u32>,
    pub source_channels: Option<u16>,
    pub output_device: Option<String>,
    pub output_sample_rate: Option<u32>,
    pub output_channels: Option<u16>,
    pub bit_perfect: bool,
    pub stages: Vec<AudioPathStage>,
}

/// Fase del análisis de sonoridad EBU R128.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoudnessPhase {
    Working,
    Done,
    Error,
}

/// Progreso del análisis de sonoridad (`loudness://progress`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoudnessProgressEvent {
    pub phase: LoudnessPhase,
    pub done: usize,
    pub total: usize,
    pub current_track_id: Option<i64>,
    pub message: Option<String>,
}

/// Parámetros de `history_query`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryQueryParams {
    pub offset: i64,
    pub limit: i64,
    #[serde(default)]
    pub from: Option<i64>,
    #[serde(default)]
    pub to: Option<i64>,
    #[serde(default)]
    pub track_id: Option<i64>,
    #[serde(default)]
    pub include_skipped: Option<bool>,
}

/// Entrada del historial de escucha (`play_event`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub event_id: i64,
    pub track_id: i64,
    pub played_at: i64,
    pub listened_ms: i64,
    pub skipped: bool,
}

/// Resultado paginado de `history_query`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryQueryResult {
    pub total: i64,
    pub items: Vec<HistoryEntry>,
}

/// Rango temporal de estadísticas (segundos Unix).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsRangeParams {
    #[serde(default)]
    pub from: Option<i64>,
    #[serde(default)]
    pub to: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopTrack {
    pub track_id: i64,
    pub plays: i64,
    pub listened_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopArtist {
    pub artist: String,
    pub plays: i64,
    pub listened_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopGenre {
    pub genre: String,
    pub plays: i64,
    pub listened_ms: i64,
}

/// Resumen de estadísticas de un rango.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsSummary {
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub total_plays: i64,
    pub total_listened_ms: i64,
    pub unique_tracks: i64,
    pub unique_artists: i64,
    pub top_tracks: Vec<TopTrack>,
    pub top_artists: Vec<TopArtist>,
    pub top_genres: Vec<TopGenre>,
    /// Longitud exacta 24 (hora local).
    pub plays_by_hour: Vec<i64>,
    /// Longitud exacta 7 (0 = lunes).
    pub plays_by_weekday: Vec<i64>,
}

/// Resumen anual "CX Wrapped" (`WrappedReport extends StatsSummary`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WrappedReport {
    #[serde(flatten)]
    pub summary: StatsSummary,
    pub year: i32,
    pub top_month: Option<u32>,
    pub longest_streak_days: i64,
    pub new_discoveries: i64,
    pub first_track_id: Option<i64>,
}

/// Escuchas de "En este día" agrupadas por años atrás.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnThisDayGroup {
    pub years_ago: i32,
    pub track_ids: Vec<i64>,
}

/// Marcador dentro de una pista.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub id: i64,
    pub track_id: i64,
    pub position_ms: i64,
    pub label: Option<String>,
    pub created_at: i64,
}

/// Acción asignable a un atajo global.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutAction {
    Toggle,
    Next,
    Prev,
    Stop,
    VolumeUp,
    VolumeDown,
    ToggleFavorite,
    ToggleMiniPlayer,
}

/// Atajo global configurado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutBinding {
    pub action: ShortcutAction,
    pub accelerator: String,
}

/// Estado de registro de un atajo global.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutStatus {
    pub action: ShortcutAction,
    pub accelerator: String,
    pub registered: bool,
    pub error: Option<String>,
}

/// Servicio de scrobbling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScrobbleService {
    Listenbrainz,
    Lastfm,
}

/// Inicio de autenticación de scrobbling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrobbleAuthStart {
    pub service: ScrobbleService,
    pub auth_url: Option<String>,
}

/// Estado de un servicio de scrobbling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrobbleStatus {
    pub service: ScrobbleService,
    pub enabled: bool,
    pub connected: bool,
    pub username: Option<String>,
    pub pending: i64,
    pub last_error: Option<String>,
}

fn default_subsonic_port() -> u16 {
    4533
}

fn default_subsonic_username() -> String {
    "cx".to_string()
}

/// Configuración del servidor Subsonic integrado (la contraseña vive en `keyring`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicServerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_subsonic_port")]
    pub port: u16,
    #[serde(default)]
    pub bind_lan: bool,
    #[serde(default = "default_subsonic_username")]
    pub username: String,
}

impl Default for SubsonicServerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: default_subsonic_port(),
            bind_lan: false,
            username: default_subsonic_username(),
        }
    }
}

/// Estado del servidor Subsonic integrado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicServerStatus {
    pub running: bool,
    pub address: Option<String>,
    pub port: u16,
    pub active_streams: u32,
    pub error: Option<String>,
}

/// Cambios aplicados por la vigilancia de carpetas (`library://watch`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryWatchEvent {
    pub root_id: i64,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
}

/// Moodbar: longitud exacta 3 × 200, energía `[graves, medios, agudos]` en `0..1` por segmento.
pub type MoodbarData = Vec<f32>;

// ---------------------------------------------------------------------------
// v4 (Fase 8, WP52): descargas con yt-dlp (`docs/contracts/ipc.md` §2.15)
// ---------------------------------------------------------------------------

/// Estado de una descarga en cola o historial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Probing,
    Downloading,
    Processing,
    Done,
    Error,
    Cancelled,
}

/// Motor JavaScript externo intercambiable requerido por yt-dlp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JsRuntimeKind {
    Deno,
    Quickjs,
}

/// Estado de instalación de una herramienta externa (`yt-dlp` o motor JS).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub installed: bool,
    pub version: Option<String>,
    pub path: Option<String>,
    /// Unix timestamp en segundos de la instalación (para aviso > 30 días).
    #[serde(default)]
    pub installed_at: Option<i64>,
}

/// Estado consolidado de las herramientas de descarga (`download_tools_status`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadToolsStatus {
    pub ytdlp: ToolInfo,
    pub js_runtime: ToolInfo,
    #[serde(default)]
    pub js_runtime_kind: Option<JsRuntimeKind>,
    pub update_available: bool,
    /// `true` si `yt-dlp` tiene más de 30 días desde su instalación.
    #[serde(default)]
    pub stale_warning: bool,
}

/// Herramienta reportada en `download://tools`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadToolTarget {
    Ytdlp,
    JsRuntime,
}

/// Fase de instalación o actualización de herramientas externas (`download://tools`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadToolsPhase {
    Checking,
    Downloading,
    Verifying,
    Extracting,
    Done,
    Error,
}

/// Evento de progreso de instalación/actualización emitido por `download://tools`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadToolsProgressEvent {
    pub tool: DownloadToolTarget,
    pub phase: DownloadToolsPhase,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u8>,
    pub message: Option<String>,
}

/// Entrada devuelta por el sondeo previo (`download_probe`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeEntry {
    pub url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_ms: Option<i64>,
    pub thumbnail_url: Option<String>,
}

/// Resultado de `download_probe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub is_playlist: bool,
    pub title: String,
    pub entries: Vec<ProbeEntry>,
    pub truncated: bool,
}

/// Petición para encolar una o varias descargas (`download_start`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    pub urls: Vec<String>,
    #[serde(default)]
    pub dest_dir: Option<String>,
    #[serde(default)]
    pub playlist_id: Option<i64>,
}

/// Elemento de la cola o historial de descargas (y payload de `download://progress`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadItem {
    pub id: i64,
    pub url: String,
    pub title: Option<String>,
    pub status: DownloadStatus,
    pub percent: Option<f32>,
    pub speed_bps: Option<u64>,
    pub eta_s: Option<u64>,
    pub track_id: Option<i64>,
    pub error_message: Option<String>,
    pub created_at: i64,
}

fn default_download_max_concurrent() -> u32 {
    2
}

fn default_download_max_file_size_mb() -> u32 {
    100
}

/// Ajustes de la función Descargas con yt-dlp (`Settings.downloads`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub disclaimer_accepted: bool,
    #[serde(default)]
    pub dest_dir: Option<String>,
    #[serde(default = "default_download_max_concurrent")]
    pub max_concurrent: u32,
    #[serde(default = "default_download_max_file_size_mb")]
    pub max_file_size_mb: u32,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            disclaimer_accepted: false,
            dest_dir: None,
            max_concurrent: default_download_max_concurrent(),
            max_file_size_mb: default_download_max_file_size_mb(),
        }
    }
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
    /// WP44: vigilancia de carpetas activa (se reinicia al cambiar raíces o ajustes de biblioteca).
    pub watcher: Mutex<Option<crate::library::watcher::LibraryWatcher>>,
    /// WP44: cancelación y estado del análisis de sonoridad EBU R128.
    pub loudness_cancel: Arc<AtomicBool>,
    pub loudness_running: Arc<AtomicBool>,
    /// WP44: seguimiento del tiempo escuchado de la pista actual (umbral de escucha §2.11).
    pub listen: Mutex<crate::commands::audio_v3::ListenTracker>,
    /// WP53: gestor de herramientas, sondeo y cola de descargas con yt-dlp.
    pub download_manager: Arc<crate::downloads::DownloadManager>,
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
        let tools_dir = std::env::temp_dir().join("cx_player_tools");
        let default_dest_dir = std::env::temp_dir().join("cx_player_downloads");
        let download_manager = crate::downloads::DownloadManager::new(
            Arc::clone(&db),
            cache_dir.clone(),
            tools_dir,
            default_dest_dir,
        );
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
            // Apagado hasta que un visualizador del frontend lo pida con `vizAcquire`: así no se
            // calcula ni se envía `viz://bands` mientras ninguna vista lo dibuja.
            viz_enabled: Arc::new(AtomicBool::new(false)),
            cache_dir,
            catalog_sync_lock: Arc::new(tokio::sync::Mutex::new(())),
            watcher: Mutex::new(None),
            loudness_cancel: Arc::new(AtomicBool::new(false)),
            loudness_running: Arc::new(AtomicBool::new(false)),
            listen: Mutex::new(crate::commands::audio_v3::ListenTracker::default()),
            download_manager,
        }
    }

    /// Reconfigura las carpetas de herramientas y destino por defecto del gestor de descargas.
    pub fn with_download_dirs(mut self, tools_dir: PathBuf, default_dest_dir: PathBuf) -> Self {
        self.download_manager = crate::downloads::DownloadManager::new(
            Arc::clone(&self.db),
            self.cache_dir.clone(),
            tools_dir,
            default_dest_dir,
        );
        self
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

// ---------------------------------------------------------------------------
// Híbrido Mochy (v6, `docs/contracts/ipc.md` §2.17)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnlineStreamEngine {
    Ytdlp,
    #[default]
    Innertube,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricWord {
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichLyricLine {
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub text: String,
    pub words: Vec<LyricWord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichLyricsData {
    pub track_id: i64,
    pub provider: String,
    pub word_synced: bool,
    pub lines: Vec<RichLyricLine>,
    pub plain_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimatedCoverResult {
    pub track_id: i64,
    pub source: String,
    pub video_path: Option<String>,
    pub mime: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineTrack {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub thumbnail_url: Option<String>,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineAlbum {
    pub browse_id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<i32>,
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineArtist {
    pub browse_id: String,
    pub name: String,
    pub subscribers: Option<String>,
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineSearchResult {
    pub query: String,
    pub songs: Vec<OnlineTrack>,
    pub albums: Vec<OnlineAlbum>,
    pub artists: Vec<OnlineArtist>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineStreamPlayResult {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub thumbnail_url: Option<String>,
    pub engine: OnlineStreamEngine,
}
