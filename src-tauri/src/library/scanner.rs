//! Escáner de archivos de audio e indexación incremental.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use rayon::prelude::*;
use walkdir::WalkDir;

use crate::db::normalize;
use crate::db::repo_tracks::{self, TrackUpsert};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::library::covers::{self, ProcessedCover};
use crate::library::tags;
use crate::library::waveform::{self, DEFAULT_WAVEFORM_BUCKETS};
use crate::state::{LibraryScanEvent, Root, RootKind, ScanPhase, Settings};

/// Tamaño del lote para inserciones agrupadas en SQLite.
const BATCH_SIZE: usize = 100;
/// Tamaño máximo de archivo local (50 MB) para precalcular waveform durante el escaneo.
const MAX_WAVEFORM_SCAN_BYTES: i64 = 50 * 1024 * 1024;

/// Fecha de creación del archivo en segundos Unix, si el sistema de archivos la informa.
pub fn file_ctime(meta: &std::fs::Metadata) -> Option<i64> {
    meta.created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
}

/// Rellena `ctime` de las pistas locales que aún no lo tienen (bases de datos anteriores a v4),
/// sin releer etiquetas. Devuelve cuántas pistas se actualizaron.
pub fn backfill_track_ctime(db: &Db) -> AppResult<usize> {
    let rows: Vec<(i64, String)> = db.read(|conn| {
        let mut stmt = conn.prepare(
            r#"
            SELECT t.id, t.path
            FROM track t
            JOIN root r ON r.id = t.root_id
            WHERE t.ctime IS NULL AND t.missing = 0 AND r.kind = 'local';
            "#,
        )?;
        let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(row?);
        }
        Ok(out)
    })?;

    let updates: Vec<(i64, i64)> = rows
        .into_iter()
        .filter_map(|(id, path)| {
            let ctime = std::fs::metadata(&path).ok().and_then(|m| file_ctime(&m))?;
            Some((id, ctime))
        })
        .collect();

    if updates.is_empty() {
        return Ok(0);
    }
    let count = updates.len();
    db.write(|conn| {
        let tx = conn.unchecked_transaction()?;
        for (id, ctime) in &updates {
            tx.execute(
                "UPDATE track SET ctime = ?1 WHERE id = ?2;",
                rusqlite::params![ctime, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    })?;
    Ok(count)
}

/// Normaliza una ruta a formato consistente con separadores `/`, sin el prefijo verbatim
/// de Windows (`\\?\`) que añade `canonicalize`: la misma pista debe tener siempre la
/// misma ruta, o el escáner la duplica y marca la original como perdida.
pub fn normalize_path(path: &Path) -> String {
    crate::db::repo_tracks::strip_verbatim_prefix(&path.to_string_lossy().replace('\\', "/"))
}

/// Pliega mayúsculas/minúsculas en Windows (sistema de archivos insensible) para comparar rutas.
pub(crate) fn fold_case(s: &str) -> String {
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

/// Filtros de escaneo derivados de `Settings`: exclusiones por carpeta y mínimos de tamaño/duración.
#[derive(Debug, Clone, Default)]
pub struct ScanFilter {
    /// Prefijos de carpeta excluidos (normalizados con `/`, sin barra final, plegados).
    excluded: Vec<String>,
    min_size_bytes: i64,
    min_duration_ms: i64,
}

impl ScanFilter {
    /// Construye el filtro a partir de `libraryExcludedPaths`, `minTrackSizeKb` y `minTrackDurationS`.
    pub fn from_settings(settings: &Settings) -> Self {
        let excluded = settings
            .library_excluded_paths
            .iter()
            .map(|p| p.replace('\\', "/"))
            .map(|p| p.trim_end_matches('/').to_string())
            .filter(|p| !p.is_empty())
            .map(|p| fold_case(&p))
            .collect();
        Self {
            excluded,
            min_size_bytes: i64::from(settings.min_track_size_kb) * 1024,
            min_duration_ms: i64::from(settings.min_track_duration_s) * 1000,
        }
    }

    /// `true` si la ruta es una carpeta excluida o está dentro de ella (prefijo de carpeta completo:
    /// `/music/rock` no excluye `/music/rock2`).
    pub fn is_excluded(&self, path: &str) -> bool {
        if self.excluded.is_empty() {
            return false;
        }
        let folded = fold_case(&path.replace('\\', "/"));
        self.excluded.iter().any(|ex| {
            folded == *ex
                || folded
                    .strip_prefix(ex.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }

    /// `true` si el tamaño alcanza el mínimo (0 = sin mínimo).
    pub fn size_ok(&self, size: i64) -> bool {
        size >= self.min_size_bytes
    }

    /// `true` si la duración alcanza el mínimo (0 = sin mínimo). Una duración desconocida no se filtra.
    pub fn duration_ok(&self, duration_ms: Option<i64>) -> bool {
        self.min_duration_ms <= 0 || duration_ms.is_none_or(|d| d >= self.min_duration_ms)
    }
}

/// Emisor de eventos de progreso con limitación de frecuencia (máx. 10 Hz)
/// garantizando siempre la emisión del evento final de la fase `Done`.
pub struct ScanProgressEmitter<F>
where
    F: Fn(LibraryScanEvent) + Send + Sync,
{
    callback: F,
    last_emit: Mutex<Instant>,
    min_interval: Duration,
}

impl<F> ScanProgressEmitter<F>
where
    F: Fn(LibraryScanEvent) + Send + Sync,
{
    pub fn new(callback: F) -> Self {
        let past = Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or_else(Instant::now);
        Self {
            callback,
            last_emit: Mutex::new(past),
            min_interval: Duration::from_millis(100),
        }
    }

    pub fn emit(&self, event: LibraryScanEvent) {
        if event.phase == ScanPhase::Done {
            let mut last = self.last_emit.lock().unwrap();
            *last = Instant::now();
            (self.callback)(event);
            return;
        }

        let mut last = self.last_emit.lock().unwrap();
        let now = Instant::now();
        if now.duration_since(*last) >= self.min_interval {
            *last = now;
            drop(last);
            (self.callback)(event);
        }
    }

    pub fn emit_force(&self, event: LibraryScanEvent) {
        let mut last = self.last_emit.lock().unwrap();
        *last = Instant::now();
        drop(last);
        (self.callback)(event);
    }
}

/// Resumen estadístico del resultado de un escaneo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanSummary {
    pub root_id: i64,
    pub total_found: usize,
    pub processed: usize,
    pub skipped_unchanged: usize,
    pub missing_marked: usize,
    pub errors: usize,
    pub cancelled: bool,
}

/// Información de un archivo de audio candidato a ser indexado.
struct Candidate {
    path_buf: PathBuf,
    path_str: String,
    size: i64,
    mtime: i64,
    ctime: Option<i64>,
}

/// Resultado del procesamiento de un candidato dentro de un lote.
enum ChunkItem {
    Track(Box<ExtractedTrack>),
    /// Descartado por el filtro de duración mínima.
    Filtered(String),
    /// Cancelado o con error de lectura.
    Skipped,
}

/// Metadatos procesados listos para insertar en la base de datos.
struct ExtractedTrack {
    root_id: i64,
    path: String,
    size: i64,
    mtime: i64,
    ctime: Option<i64>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
    track_no: Option<i32>,
    disc_no: Option<i32>,
    year: Option<i32>,
    genre: Option<String>,
    duration_ms: Option<i64>,
    sample_rate: Option<i32>,
    bitrate: Option<i32>,
    codec: Option<String>,
    replaygain_db: Option<f64>,
    waveform: Option<Vec<u8>>,
    artwork: Option<ProcessedCover>,
    title_sort: Option<String>,
    artist_sort: Option<String>,
    album_sort: Option<String>,
    album_artist_sort: Option<String>,
}

/// Procesa un archivo individual: extrae metadatos técnicos y de etiquetas,
/// y procesa la portada embebida o de carpeta (si `useFolderCovers`) cuando hay `cache_dir`.
///
/// Devuelve `Ok(None)` si el archivo queda por debajo de `minTrackDurationS`.
fn process_candidate(
    candidate: &Candidate,
    root_id: i64,
    root_kind: RootKind,
    cache_dir: Option<&Path>,
    filter: &ScanFilter,
    settings: &Settings,
) -> AppResult<Option<ExtractedTrack>> {
    let metadata = tags::read_audio_metadata(&candidate.path_buf)?;
    if !filter.duration_ok(metadata.duration_ms) {
        return Ok(None);
    }

    let artwork = cache_dir.and_then(|cache_dir| {
        if let Some(ref pic_bytes) = metadata.embedded_picture {
            covers::process_cover_image(pic_bytes, cache_dir).ok()
        } else if settings.use_folder_covers {
            let ext_cover_path = covers::find_external_cover(candidate.path_buf.parent()?)?;
            let cover_bytes = fs::read(ext_cover_path).ok()?;
            covers::process_cover_image(&cover_bytes, cache_dir).ok()
        } else {
            None
        }
    });

    let waveform = if root_kind == RootKind::Local
        && candidate.size > 0
        && candidate.size < MAX_WAVEFORM_SCAN_BYTES
    {
        waveform::compute_waveform_peaks(&candidate.path_buf, DEFAULT_WAVEFORM_BUCKETS).ok()
    } else {
        None
    };

    Ok(Some(ExtractedTrack {
        root_id,
        path: candidate.path_str.clone(),
        size: candidate.size,
        mtime: candidate.mtime,
        ctime: candidate.ctime,
        // Sin etiqueta `title`, se usa el nombre del archivo (sin extensión) como título.
        title: metadata.title.or_else(|| {
            candidate
                .path_buf
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        }),
        artist: metadata.artist,
        album: metadata.album,
        album_artist: metadata.album_artist,
        track_no: metadata.track_no,
        disc_no: metadata.disc_no,
        year: metadata.year,
        genre: metadata.genre,
        duration_ms: metadata.duration_ms,
        sample_rate: metadata.sample_rate,
        bitrate: metadata.bitrate,
        codec: metadata.codec,
        replaygain_db: metadata.replaygain_db,
        waveform,
        artwork,
        title_sort: metadata.title_sort,
        artist_sort: metadata.artist_sort,
        album_sort: metadata.album_sort,
        album_artist_sort: metadata.album_artist_sort,
    }))
}

/// Persiste un lote de pistas y sus portadas en SQLite dentro de una sola transacción.
///
/// Tras el `upsert` guarda las etiquetas de ordenación (`*_sort`) y recalcula artistas y géneros
/// normalizados con los separadores de `settings`.
fn save_batch(db: &Db, batch: &[ExtractedTrack], settings: &Settings) -> AppResult<()> {
    if batch.is_empty() {
        return Ok(());
    }

    db.write(|conn| {
        let mut upserts = Vec::with_capacity(batch.len());
        for track in batch {
            let mut artwork_id = None;
            if let Some(ref art) = track.artwork {
                let aid = repo_tracks::upsert_artwork(
                    conn,
                    &art.hash,
                    &art.cache_path,
                    art.dominant_color.as_deref(),
                )?;
                artwork_id = Some(aid);
            }

            upserts.push(TrackUpsert {
                root_id: track.root_id,
                path: track.path.clone(),
                size: track.size,
                mtime: track.mtime,
                ctime: track.ctime,
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                album_artist: track.album_artist.clone(),
                track_no: track.track_no,
                disc_no: track.disc_no,
                year: track.year,
                genre: track.genre.clone(),
                duration_ms: track.duration_ms,
                sample_rate: track.sample_rate,
                bitrate: track.bitrate,
                codec: track.codec.clone(),
                artwork_id,
                replaygain_db: track.replaygain_db,
                waveform: track.waveform.clone(),
            });
        }

        let ids = repo_tracks::upsert_tracks_batch(conn, &upserts)?;

        let tx = conn.transaction()?;
        {
            let mut sort_stmt = tx.prepare_cached(
                "UPDATE track SET title_sort = ?1, artist_sort = ?2, album_sort = ?3, \
                 album_artist_sort = ?4 WHERE id = ?5;",
            )?;
            for (track, id) in batch.iter().zip(ids.iter()) {
                sort_stmt.execute(rusqlite::params![
                    track.title_sort,
                    track.artist_sort,
                    track.album_sort,
                    track.album_artist_sort,
                    id
                ])?;
                normalize::replace_track_artists_genres(
                    &tx,
                    *id,
                    track.artist.as_deref(),
                    track.album_artist.as_deref(),
                    track.genre.as_deref(),
                    &settings.artist_separators,
                    &settings.genre_separators,
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    })
}

/// Ejecuta el escaneo incremental y cancelable de una raíz de biblioteca con los `Settings`
/// guardados en la base de datos.
pub fn scan_root<F>(
    db: &Db,
    root: &Root,
    cache_dir: &Path,
    cancel: Arc<AtomicBool>,
    progress: F,
) -> AppResult<ScanSummary>
where
    F: Fn(LibraryScanEvent) + Send + Sync + 'static,
{
    let settings = db.read(repo_tracks::get_settings)?;
    scan_root_with_settings(db, root, cache_dir, cancel, progress, &settings)
}

/// Como [`scan_root`], pero con unos `Settings` explícitos (exclusiones, mínimos, separadores y
/// portadas de carpeta).
pub fn scan_root_with_settings<F>(
    db: &Db,
    root: &Root,
    cache_dir: &Path,
    cancel: Arc<AtomicBool>,
    progress: F,
    settings: &Settings,
) -> AppResult<ScanSummary>
where
    F: Fn(LibraryScanEvent) + Send + Sync + 'static,
{
    let filter = ScanFilter::from_settings(settings);
    let emitter = ScanProgressEmitter::new(progress);
    let root_path = Path::new(&root.path);

    // Si la raíz no existe o no es accesible en el sistema de archivos:
    if !root_path.is_dir() {
        let missing_marked =
            db.write(|conn| repo_tracks::set_all_missing_for_root(conn, root.id, true))?;
        emitter.emit(LibraryScanEvent {
            root_id: root.id,
            scanned: 0,
            total: 0,
            phase: ScanPhase::Done,
            current_path: None,
        });
        return Ok(ScanSummary {
            root_id: root.id,
            total_found: 0,
            processed: 0,
            skipped_unchanged: 0,
            missing_marked,
            errors: 0,
            cancelled: false,
        });
    }

    // -----------------------------------------------------------------------
    // Fase 1: Listing (recorrido de carpetas y detección de candidatos)
    // -----------------------------------------------------------------------
    emitter.emit_force(LibraryScanEvent {
        root_id: root.id,
        scanned: 0,
        total: 0,
        phase: ScanPhase::Listing,
        current_path: Some(root.path.clone()),
    });

    let mut candidates = Vec::new();
    let walker = WalkDir::new(root_path)
        .into_iter()
        .filter_entry(|e| !filter.is_excluded(&normalize_path(e.path())));
    for entry in walker.flatten() {
        if cancel.load(Ordering::Relaxed) {
            emitter.emit(LibraryScanEvent {
                root_id: root.id,
                scanned: candidates.len(),
                total: candidates.len(),
                phase: ScanPhase::Done,
                current_path: None,
            });
            return Ok(ScanSummary {
                root_id: root.id,
                total_found: candidates.len(),
                processed: 0,
                skipped_unchanged: 0,
                missing_marked: 0,
                errors: 0,
                cancelled: true,
            });
        }

        if !entry.file_type().is_file() {
            continue;
        }

        let p = entry.path();
        if !tags::is_supported_audio(p) {
            continue;
        }

        if let Ok(meta) = entry.metadata() {
            let size = meta.len() as i64;
            if !filter.size_ok(size) {
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);

            let ctime = file_ctime(&meta);

            let path_str = normalize_path(p);
            candidates.push(Candidate {
                path_buf: p.to_path_buf(),
                path_str: path_str.clone(),
                size,
                mtime,
                ctime,
            });

            emitter.emit(LibraryScanEvent {
                root_id: root.id,
                scanned: candidates.len(),
                total: 0,
                phase: ScanPhase::Listing,
                current_path: Some(path_str),
            });
        }
    }

    let total = candidates.len();

    // -----------------------------------------------------------------------
    // Comparación incremental frente a SQLite
    // -----------------------------------------------------------------------
    // Mapa: path -> (size, mtime, missing, duration_ms)
    type ExistingRow = (i64, i64, bool, Option<i64>);
    let existing_map: HashMap<String, ExistingRow> = db.read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT path, size, mtime, missing, duration_ms FROM track WHERE root_id = ?1;",
        )?;
        let rows = stmt.query_map([root.id], |r| {
            let path: String = r.get(0)?;
            let size: i64 = r.get(1)?;
            let mtime: i64 = r.get(2)?;
            let missing_int: i64 = r.get(3)?;
            let duration_ms: Option<i64> = r.get(4)?;
            Ok((path, (size, mtime, missing_int != 0, duration_ms)))
        })?;

        let mut map = HashMap::new();
        for row in rows {
            let (path, data) = row?;
            map.insert(path, data);
        }
        Ok(map)
    })?;

    let mut found_paths: Vec<String> = Vec::with_capacity(total);
    let mut to_read = Vec::new();
    let mut to_unmark_missing = Vec::new();
    let mut unchanged_count = 0;

    for candidate in candidates {
        let known = existing_map.get(&candidate.path_str);
        if let Some(&(db_size, db_mtime, _, db_duration)) = known {
            // Pista ya indexada que ahora queda por debajo de `minTrackDurationS`: no cuenta
            // como encontrada (se marcará ausente) y no hace falta releerla.
            if db_size == candidate.size
                && db_mtime == candidate.mtime
                && !filter.duration_ok(db_duration)
            {
                unchanged_count += 1;
                continue;
            }
        }
        found_paths.push(candidate.path_str.clone());

        if let Some(&(db_size, db_mtime, db_missing, _)) = known {
            if db_size == candidate.size && db_mtime == candidate.mtime {
                unchanged_count += 1;
                if db_missing {
                    to_unmark_missing.push(candidate.path_str.clone());
                }
                continue;
            }
        }

        to_read.push(candidate);
    }

    // Si había pistas intactas marcadas como ausentes (missing = 1), restaurarlas a missing = 0
    if !to_unmark_missing.is_empty() {
        db.write(|conn| {
            let mut stmt =
                conn.prepare("UPDATE track SET missing = 0 WHERE root_id = ?1 AND path = ?2;")?;
            for path in &to_unmark_missing {
                stmt.execute(rusqlite::params![root.id, path])?;
            }
            Ok(())
        })?;
    }

    // -----------------------------------------------------------------------
    // Fase 2: Reading (procesamiento con hilos limitados)
    // -----------------------------------------------------------------------
    emitter.emit_force(LibraryScanEvent {
        root_id: root.id,
        scanned: unchanged_count,
        total,
        phase: ScanPhase::Reading,
        current_path: None,
    });

    let processed_count = AtomicUsize::new(0);
    let error_count = AtomicUsize::new(0);
    let scanned_counter = AtomicUsize::new(unchanged_count);
    // Archivos descartados por `minTrackDurationS`: no cuentan como encontrados (se marcan ausentes).
    let mut filtered_paths: HashSet<String> = HashSet::new();

    if !to_read.is_empty() {
        let num_threads = match root.kind {
            RootKind::Local => 4,
            RootKind::Drive => 2,
        };

        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(num_threads)
            .build()
            .map_err(|e| AppError::Internal(format!("Failed to build thread pool: {e}")))?;

        for chunk in to_read.chunks(BATCH_SIZE) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }

            let chunk_results: Vec<ChunkItem> = pool.install(|| {
                chunk
                    .par_iter()
                    .map(|candidate| {
                        if cancel.load(Ordering::Relaxed) {
                            return ChunkItem::Skipped;
                        }

                        let res = process_candidate(
                            candidate,
                            root.id,
                            root.kind,
                            Some(cache_dir),
                            &filter,
                            settings,
                        );
                        let cur_scanned = scanned_counter.fetch_add(1, Ordering::Relaxed) + 1;

                        emitter.emit(LibraryScanEvent {
                            root_id: root.id,
                            scanned: cur_scanned,
                            total,
                            phase: ScanPhase::Reading,
                            current_path: Some(candidate.path_str.clone()),
                        });

                        match res {
                            Ok(Some(track)) => {
                                processed_count.fetch_add(1, Ordering::Relaxed);
                                ChunkItem::Track(Box::new(track))
                            }
                            Ok(None) => ChunkItem::Filtered(candidate.path_str.clone()),
                            Err(err) => {
                                eprintln!("Error parsing audio file {}: {err}", candidate.path_str);
                                error_count.fetch_add(1, Ordering::Relaxed);
                                ChunkItem::Skipped
                            }
                        }
                    })
                    .collect()
            });

            let mut valid_tracks: Vec<ExtractedTrack> = Vec::new();
            for item in chunk_results {
                match item {
                    ChunkItem::Track(track) => valid_tracks.push(*track),
                    ChunkItem::Filtered(path) => {
                        filtered_paths.insert(path);
                    }
                    ChunkItem::Skipped => {}
                }
            }
            if !valid_tracks.is_empty() {
                save_batch(db, &valid_tracks, settings)?;
            }
        }
    }

    let is_cancelled = cancel.load(Ordering::Relaxed);

    // -----------------------------------------------------------------------
    // Marcar ausentes (missing = 1) si no fue cancelado
    // -----------------------------------------------------------------------
    let missing_marked = if !is_cancelled {
        found_paths.retain(|p| !filtered_paths.contains(p));
        let found_refs: Vec<&str> = found_paths.iter().map(|s| s.as_str()).collect();
        db.write(|conn| repo_tracks::mark_missing_except_paths(conn, root.id, &found_refs))?
    } else {
        0
    };

    // -----------------------------------------------------------------------
    // Fase 3: Done
    // -----------------------------------------------------------------------
    let final_scanned = if is_cancelled {
        scanned_counter.load(Ordering::Relaxed)
    } else {
        total
    };

    emitter.emit(LibraryScanEvent {
        root_id: root.id,
        scanned: final_scanned,
        total,
        phase: ScanPhase::Done,
        current_path: None,
    });

    Ok(ScanSummary {
        root_id: root.id,
        total_found: total,
        processed: processed_count.load(Ordering::Relaxed),
        skipped_unchanged: unchanged_count,
        missing_marked,
        errors: error_count.load(Ordering::Relaxed),
        cancelled: is_cancelled,
    })
}

/// Escanea todas las raíces registradas en la biblioteca.
pub fn scan_all_roots<F>(
    db: &Db,
    cache_dir: &Path,
    cancel: Arc<AtomicBool>,
    progress: F,
) -> AppResult<Vec<ScanSummary>>
where
    F: Fn(LibraryScanEvent) + Send + Sync + Clone + 'static,
{
    let roots = db.read(repo_tracks::list_roots)?;
    let mut summaries = Vec::new();

    for root in roots {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let summary = scan_root(db, &root, cache_dir, Arc::clone(&cancel), progress.clone())?;
        summaries.push(summary);
    }

    Ok(summaries)
}

/// Resultado de reconciliar un conjunto de rutas concretas con la base de datos
/// (vigilancia de carpetas).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileOutcome {
    /// Pistas nuevas indexadas.
    pub added: usize,
    /// Pistas existentes releídas (cambio de `mtime`/`size`) o recuperadas tras estar ausentes.
    pub updated: usize,
    /// Pistas marcadas como ausentes (`missing = 1`); nunca se borran filas.
    pub removed: usize,
    /// Archivos que no se pudieron leer.
    pub errors: usize,
}

impl ReconcileOutcome {
    /// `true` si no hubo ningún cambio en la biblioteca.
    pub fn is_empty(&self) -> bool {
        self.added == 0 && self.updated == 0 && self.removed == 0
    }
}

/// Construye el candidato de un archivo de audio existente que pasa los filtros de ruta y tamaño.
fn candidate_for_file(path: &Path, filter: &ScanFilter) -> Option<Candidate> {
    if !tags::is_supported_audio(path) {
        return None;
    }
    let path_str = normalize_path(path);
    if filter.is_excluded(&path_str) {
        return None;
    }
    let meta = fs::metadata(path).ok().filter(|m| m.is_file())?;
    let size = meta.len() as i64;
    if !filter.size_ok(size) {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Some(Candidate {
        path_buf: path.to_path_buf(),
        path_str,
        size,
        mtime,
        ctime: file_ctime(&meta),
    })
}

/// Reconcilia con SQLite una lista de rutas (archivos o carpetas) de una raíz, por la ruta
/// incremental del escáner:
///
/// - archivo de audio existente: alta (si no estaba) o actualización (si cambió `mtime`/`size`);
/// - carpeta existente: se recorre y se aplica lo anterior a sus archivos;
/// - ruta inexistente: se marcan como ausentes la pista con esa ruta y las que cuelgan de ella
///   (si era una carpeta). Nunca se borran filas.
///
/// `cache_dir` es opcional: sin él no se extraen portadas (las existentes se conservan).
pub fn reconcile_paths(
    db: &Db,
    root: &Root,
    paths: &[PathBuf],
    cache_dir: Option<&Path>,
    settings: &Settings,
) -> AppResult<ReconcileOutcome> {
    let filter = ScanFilter::from_settings(settings);
    let mut outcome = ReconcileOutcome::default();

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut gone: Vec<String> = Vec::new();
    for path in paths {
        if path.is_dir() {
            let walker = WalkDir::new(path)
                .into_iter()
                .filter_entry(|e| !filter.is_excluded(&normalize_path(e.path())));
            for entry in walker.flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                if let Some(c) = candidate_for_file(entry.path(), &filter) {
                    if seen.insert(c.path_str.clone()) {
                        candidates.push(c);
                    }
                }
            }
        } else if path.is_file() {
            if let Some(c) = candidate_for_file(path, &filter) {
                if seen.insert(c.path_str.clone()) {
                    candidates.push(c);
                }
            }
        } else {
            gone.push(normalize_path(path));
        }
    }

    // Comparación incremental contra las filas existentes (path -> size, mtime, missing).
    let existing: HashMap<String, (i64, i64, bool)> = db.read(|conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT size, mtime, missing FROM track WHERE root_id = ?1 AND path = ?2;",
        )?;
        let mut map = HashMap::new();
        for c in &candidates {
            let row = stmt.query_row(rusqlite::params![root.id, c.path_str], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)? != 0,
                ))
            });
            match row {
                Ok(v) => {
                    map.insert(c.path_str.clone(), v);
                }
                Err(rusqlite::Error::QueryReturnedNoRows) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(map)
    })?;

    let mut to_read: Vec<Candidate> = Vec::new();
    let mut to_revive: Vec<String> = Vec::new();
    for c in candidates {
        match existing.get(&c.path_str) {
            Some(&(size, mtime, missing)) if size == c.size && mtime == c.mtime => {
                if missing {
                    to_revive.push(c.path_str);
                }
            }
            _ => to_read.push(c),
        }
    }

    if !to_revive.is_empty() {
        db.write(|conn| {
            let mut stmt =
                conn.prepare("UPDATE track SET missing = 0 WHERE root_id = ?1 AND path = ?2;")?;
            for path in &to_revive {
                stmt.execute(rusqlite::params![root.id, path])?;
            }
            Ok(())
        })?;
        outcome.updated += to_revive.len();
    }

    if !to_read.is_empty() {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .map_err(|e| AppError::Internal(format!("Failed to build thread pool: {e}")))?;
        for chunk in to_read.chunks(BATCH_SIZE) {
            let results: Vec<(String, AppResult<Option<ExtractedTrack>>)> = pool.install(|| {
                chunk
                    .par_iter()
                    .map(|c| {
                        let res =
                            process_candidate(c, root.id, root.kind, cache_dir, &filter, settings);
                        (c.path_str.clone(), res)
                    })
                    .collect()
            });
            let mut tracks = Vec::new();
            for (path, res) in results {
                match res {
                    Ok(Some(track)) => {
                        if existing.contains_key(&path) {
                            outcome.updated += 1;
                        } else {
                            outcome.added += 1;
                        }
                        tracks.push(track);
                    }
                    // Por debajo de la duración mínima: si ya estaba indexada, pasa a ausente.
                    Ok(None) => gone.push(path),
                    Err(err) => {
                        eprintln!("Error parsing audio file {path}: {err}");
                        outcome.errors += 1;
                    }
                }
            }
            if !tracks.is_empty() {
                save_batch(db, &tracks, settings)?;
            }
        }
    }

    if !gone.is_empty() {
        outcome.removed += db.write(|conn| {
            let tx = conn.transaction()?;
            let mut removed = 0;
            {
                let mut stmt = tx.prepare(
                    "UPDATE track SET missing = 1 \
                     WHERE root_id = ?1 AND missing = 0 \
                     AND (path = ?2 OR substr(path, 1, length(?2) + 1) = ?2 || '/');",
                )?;
                for path in &gone {
                    let prefix = path.trim_end_matches('/');
                    removed += stmt.execute(rusqlite::params![root.id, prefix])?;
                }
            }
            tx.commit()?;
            Ok(removed)
        })?;
    }

    Ok(outcome)
}
