//! Escáner de archivos de audio e indexación incremental.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use rayon::prelude::*;
use walkdir::WalkDir;

use crate::db::repo_tracks::{self, TrackUpsert};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::library::covers::{self, ProcessedCover};
use crate::library::tags;
use crate::library::waveform::{self, DEFAULT_WAVEFORM_BUCKETS};
use crate::state::{LibraryScanEvent, Root, RootKind, ScanPhase};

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

/// Normaliza una ruta a formato consistente con separadores `/`.
pub fn normalize_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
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
}

/// Procesa un archivo individual: extrae metadatos técnicos y de etiquetas,
/// y procesa la portada embebida o externa si existe.
fn process_candidate(
    candidate: &Candidate,
    root_id: i64,
    root_kind: RootKind,
    cache_dir: &Path,
) -> AppResult<ExtractedTrack> {
    let metadata = tags::read_audio_metadata(&candidate.path_buf)?;

    let artwork = if let Some(ref pic_bytes) = metadata.embedded_picture {
        covers::process_cover_image(pic_bytes, cache_dir).ok()
    } else if let Some(parent) = candidate.path_buf.parent() {
        if let Some(ext_cover_path) = covers::find_external_cover(parent) {
            if let Ok(cover_bytes) = fs::read(&ext_cover_path) {
                covers::process_cover_image(&cover_bytes, cache_dir).ok()
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let waveform = if root_kind == RootKind::Local
        && candidate.size > 0
        && candidate.size < MAX_WAVEFORM_SCAN_BYTES
    {
        waveform::compute_waveform_peaks(&candidate.path_buf, DEFAULT_WAVEFORM_BUCKETS).ok()
    } else {
        None
    };

    Ok(ExtractedTrack {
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
    })
}

/// Persiste un lote de pistas y sus portadas en SQLite dentro de una sola transacción.
fn save_batch(db: &Db, batch: &[ExtractedTrack]) -> AppResult<()> {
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

        repo_tracks::upsert_tracks_batch(conn, &upserts)?;
        Ok(())
    })
}

/// Ejecuta el escaneo incremental y cancelable de una raíz de biblioteca.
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
    for entry in WalkDir::new(root_path).into_iter().flatten() {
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
    // Mapa: path -> (size, mtime, missing)
    let existing_map: HashMap<String, (i64, i64, bool)> = db.read(|conn| {
        let mut stmt =
            conn.prepare("SELECT path, size, mtime, missing FROM track WHERE root_id = ?1;")?;
        let rows = stmt.query_map([root.id], |r| {
            let path: String = r.get(0)?;
            let size: i64 = r.get(1)?;
            let mtime: i64 = r.get(2)?;
            let missing_int: i64 = r.get(3)?;
            Ok((path, (size, mtime, missing_int != 0)))
        })?;

        let mut map = HashMap::new();
        for row in rows {
            let (path, data) = row?;
            map.insert(path, data);
        }
        Ok(map)
    })?;

    let mut found_paths = Vec::with_capacity(total);
    let mut to_read = Vec::new();
    let mut to_unmark_missing = Vec::new();
    let mut unchanged_count = 0;

    for candidate in candidates {
        found_paths.push(candidate.path_str.clone());

        if let Some(&(db_size, db_mtime, db_missing)) = existing_map.get(&candidate.path_str) {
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

            let chunk_results: Vec<Option<ExtractedTrack>> = pool.install(|| {
                chunk
                    .par_iter()
                    .map(|candidate| {
                        if cancel.load(Ordering::Relaxed) {
                            return None;
                        }

                        let res = process_candidate(candidate, root.id, root.kind, cache_dir);
                        let cur_scanned = scanned_counter.fetch_add(1, Ordering::Relaxed) + 1;

                        emitter.emit(LibraryScanEvent {
                            root_id: root.id,
                            scanned: cur_scanned,
                            total,
                            phase: ScanPhase::Reading,
                            current_path: Some(candidate.path_str.clone()),
                        });

                        match res {
                            Ok(track) => {
                                processed_count.fetch_add(1, Ordering::Relaxed);
                                Some(track)
                            }
                            Err(err) => {
                                eprintln!("Error parsing audio file {}: {err}", candidate.path_str);
                                error_count.fetch_add(1, Ordering::Relaxed);
                                None
                            }
                        }
                    })
                    .collect()
            });

            let valid_tracks: Vec<ExtractedTrack> = chunk_results.into_iter().flatten().collect();
            if !valid_tracks.is_empty() {
                save_batch(db, &valid_tracks)?;
            }
        }
    }

    let is_cancelled = cancel.load(Ordering::Relaxed);

    // -----------------------------------------------------------------------
    // Marcar ausentes (missing = 1) si no fue cancelado
    // -----------------------------------------------------------------------
    let missing_marked = if !is_cancelled {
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
