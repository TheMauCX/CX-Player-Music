//! Comandos IPC invocables desde el frontend (`docs/contracts/ipc.md` §3).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::Manager;
use tauri_plugin_updater::UpdaterExt;

pub mod audio_v3;
pub mod discovery;
pub mod downloads;
pub mod integrations;
pub mod library_v3;
pub mod lyrics_visual;
pub mod metadata;
pub mod online;
pub mod subsonic;

use crate::audio::AudioCommand;
use crate::db::{repo_playlists, repo_tracks};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::events;
use crate::library::{catalog, covers, pack, scanner, tags};
use crate::queue::QueueManager;
use crate::state::{
    AbLoop, AlbumSummary, AppState, ArtistSummary, AudioDeviceInfo, BackupRestoreResult,
    CatalogCheckResult, CatalogSyncProgressEvent, FolderNode, LyricsData, LyricsSource,
    PackOperation, PackPhase, PackProgressEvent, PlayerErrorEvent, PlayerPositionEvent,
    PlayerStateEvent, PlayerStatus, Playlist, QueueAddMode, QueueState, RepeatMode, Root, RootKind,
    Settings, SmartPlaylistRules, TrackDetail, TrackLink, TrackPatch, TracksQueryParams,
    TracksQueryResult, UpdateInfo, UpdateProgressEvent, UpdateStage,
};

/// Decodificador base64 ligero sin dependencias externas.
pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let mut clean = s.trim();
    if let Some(idx) = clean.find("base64,") {
        clean = &clean[idx + 7..];
    }
    let bytes: Vec<u8> = clean.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0;
    for &b in &bytes {
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

/// Guarda el estado de la sesión en la base de datos (tabla `kv`, clave `'session'`).
pub fn save_session_snapshot(state: &AppState) {
    let queue_state = state.queue.lock().unwrap().state().clone();
    let position_ms = *state.last_position_ms.lock().unwrap();
    let volume = *state.volume.lock().unwrap();
    let snapshot = crate::queue::SessionSnapshot::new(queue_state, position_ms, volume);
    let _ = snapshot.save_to_db(&state.db);
}

/// Dispara el backup automático en segundo plano si está habilitado en configuración.
pub fn maybe_trigger_auto_backup(db: &crate::db::Db) {
    if let Ok(settings) = db.read(repo_tracks::get_settings) {
        if settings.auto_backup_drive {
            if let Some(ref bp) = settings.backup_path {
                if !bp.trim().is_empty() {
                    let _ =
                        db.read(|conn| crate::db::backup::export_backup_json(conn, Path::new(bp)));
                }
            }
        }
    }
}

/// Pre-lectura Drive (§3.1): si la siguiente pista en cola pertenece a `RootKind::Drive`,
/// lee en segundo plano sus primeros 64 KB para disparar la caché del sistema.
pub fn trigger_drive_preread(db: Arc<crate::db::Db>, queue: Arc<std::sync::Mutex<QueueManager>>) {
    let next_track_id = {
        let q = queue.lock().unwrap();
        if q.state.track_ids.is_empty() {
            None
        } else if let Some(curr) = q.state.current_index {
            if curr + 1 < q.state.track_ids.len() {
                Some(q.state.track_ids[curr + 1])
            } else if q.state.repeat == RepeatMode::All {
                Some(q.state.track_ids[0])
            } else {
                None
            }
        } else {
            None
        }
    };

    let Some(next_id) = next_track_id else {
        return;
    };

    std::thread::Builder::new()
        .name("cx-drive-preread".into())
        .spawn(move || {
            let track_info = db.read(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT t.path, ro.kind FROM track t JOIN root ro ON t.root_id = ro.id WHERE t.id = ?1;",
                )?;
                let res = stmt.query_row([next_id], |r| {
                    let path: String = r.get(0)?;
                    let kind_str: String = r.get(1)?;
                    Ok((path, kind_str))
                });
                match res {
                    Ok(val) => Ok(Some(val)),
                    Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                    Err(e) => Err(AppError::Db(e.to_string())),
                }
            });

            if let Ok(Some((path, kind))) = track_info {
                if kind == "drive" {
                    use std::io::Read;
                    if let Ok(mut f) = std::fs::File::open(&path) {
                        let mut buf = [0u8; 65536];
                        let _ = f.read(&mut buf);
                    }
                }
            }
        })
        .ok();
}

/// Recalcula y envía al motor la pista que debe precargarse tras la actual (gapless).
///
/// Debe llamarse tras cualquier cambio de cola, `repeat` o `shuffle` mientras hay una pista activa,
/// para que la precarga coincida siempre con lo que `advance_on_ended` elegirá al terminar.
pub fn refresh_next_preload(state: &AppState) {
    if state.current_track_id.lock().unwrap().is_none() {
        return;
    }
    let next_id = state.queue.lock().unwrap().peek_next_on_ended();
    let next_detail = next_id
        .and_then(|id| {
            state
                .db
                .read(|conn| repo_tracks::get_track_detail(conn, id))
                .ok()
        })
        .filter(|detail| PathBuf::from(&detail.path).exists());
    let next_path = next_detail.as_ref().map(|d| PathBuf::from(&d.path));
    let _ = state
        .audio_engine
        .lock()
        .unwrap()
        .send(AudioCommand::SetNext(next_path));
    // WP44: la forma de onda de la siguiente pista permite recortar sus silencios (gapless).
    if let Some(detail) = next_detail {
        let settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
        audio_v3::send_track_waveform(state, &settings, &detail);
    }
}

/// Inicia la reproducción de una pista por su identificador emitiendo el estado resultante.
pub fn play_track_internal<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    track_id: i64,
) -> AppResult<()> {
    let track = state
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, track_id))?;
    let path = PathBuf::from(&track.path);
    if !path.exists() {
        let err = PlayerErrorEvent {
            track_id: Some(track_id),
            code: ErrorCode::NotFound,
            message: format!("Archivo no encontrado: {}", track.path),
        };
        let _ = events::emit_player_error(app, &err);
        return Err(AppError::NotFound(err.message));
    }

    // WP44 (§2.11): cierra la escucha de la pista anterior antes de cambiar de pista.
    audio_v3::finish_listen(app, state);
    // Cancela cualquier stream online o descarga de completado antes de pasar a pista local.
    crate::online::resolver::cancel_active_online_stream();

    *state.current_track_id.lock().unwrap() = Some(track_id);
    *state.duration_ms.lock().unwrap() = track.duration_ms;
    *state.status.lock().unwrap() = PlayerStatus::Playing;
    *state.last_position_ms.lock().unwrap() = 0;

    let settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    let _ = state
        .audio_engine
        .lock()
        .unwrap()
        .send(AudioCommand::SetReplayGain {
            enabled: settings.replaygain_enabled,
            track_gain_db: track.replaygain_db.map(|v| v as f32),
            preamp_db: settings.replaygain_preamp_db,
        });
    audio_v3::apply_eq_for_track(state, &settings, Some(&track));
    audio_v3::send_track_waveform(state, &settings, &track);

    state
        .audio_engine
        .lock()
        .unwrap()
        .send(AudioCommand::Play(path))?;
    audio_v3::begin_listen(state, track_id, track.duration_ms);
    crate::hooks::on_now_playing(app, track_id);

    let start_pos_ms = if track.duration_ms.unwrap_or(0) >= 1_200_000
        && track.resume_pos_ms.unwrap_or(0) > 5_000
    {
        let resume_pos = track.resume_pos_ms.unwrap() as u64;
        *state.last_position_ms.lock().unwrap() = resume_pos;
        let _ = state
            .audio_engine
            .lock()
            .unwrap()
            .send(AudioCommand::Seek(Duration::from_millis(resume_pos)));
        resume_pos
    } else {
        0
    };

    refresh_next_preload(state);

    let state_event = PlayerStateEvent {
        status: PlayerStatus::Playing,
        track_id: Some(track_id),
        duration_ms: track.duration_ms,
        volume: *state.volume.lock().unwrap(),
    };
    let _ = events::emit_player_state(app, &state_event);
    let _ = events::emit_player_position(
        app,
        &PlayerPositionEvent {
            position_ms: start_pos_ms,
        },
    );

    trigger_drive_preread(Arc::clone(&state.db), Arc::clone(&state.queue));
    save_session_snapshot(state);

    Ok(())
}

// ---------------------------------------------------------------------------
// Biblioteca (library)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn library_add_root<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    path: String,
    kind: RootKind,
) -> AppResult<Root> {
    let root = state
        .db
        .write(|conn| repo_tracks::add_root(conn, &path, kind))?;
    let db = Arc::clone(&state.db);
    let cancel = Arc::clone(&state.scan_cancel);
    cancel.store(false, Ordering::Relaxed);
    let cache_dir = state.cache_dir.clone();
    let root_clone = root.clone();
    library_v3::restart_watcher_async(&app);
    std::thread::Builder::new()
        .name("cx-add-root-scan".into())
        .spawn(move || {
            let app_clone = app.clone();
            let _ = scanner::scan_root(&db, &root_clone, &cache_dir, cancel, move |evt| {
                let _ = events::emit_library_scan(&app_clone, &evt);
            });
        })
        .ok();
    Ok(root)
}

#[tauri::command]
pub fn library_remove_root<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    id: i64,
) -> AppResult<()> {
    state.db.write(|conn| repo_tracks::remove_root(conn, id))?;
    library_v3::restart_watcher_async(&app);
    Ok(())
}

#[tauri::command]
pub fn library_list_roots(state: tauri::State<'_, AppState>) -> AppResult<Vec<Root>> {
    state.db.read(repo_tracks::list_roots)
}

#[tauri::command]
pub fn library_rescan<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    root_id: Option<i64>,
) -> AppResult<()> {
    let db = Arc::clone(&state.db);
    let cancel = Arc::clone(&state.scan_cancel);
    cancel.store(false, Ordering::Relaxed);
    let cache_dir = state.cache_dir.clone();

    std::thread::Builder::new()
        .name("cx-rescan".into())
        .spawn(move || {
            let roots = match db.read(repo_tracks::list_roots) {
                Ok(r) => r,
                Err(_) => return,
            };

            for root in roots {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if let Some(target_id) = root_id {
                    if root.id != target_id {
                        continue;
                    }
                }
                let app_clone = app.clone();
                let _ =
                    scanner::scan_root(&db, &root, &cache_dir, Arc::clone(&cancel), move |evt| {
                        let _ = events::emit_library_scan(&app_clone, &evt);
                    });
            }
        })
        .map_err(|e| AppError::Internal(format!("Failed to spawn scan thread: {e}")))?;

    Ok(())
}

#[tauri::command]
pub fn library_list_albums(state: tauri::State<'_, AppState>) -> AppResult<Vec<AlbumSummary>> {
    state.db.read(repo_tracks::list_albums)
}

/// v3: `include_featured` también cuenta los artistas con rol `feat` (defecto `false`).
#[tauri::command]
pub fn library_list_artists(
    state: tauri::State<'_, AppState>,
    include_featured: Option<bool>,
) -> AppResult<Vec<ArtistSummary>> {
    let include_featured = include_featured.unwrap_or(false);
    state
        .db
        .read(|conn| repo_tracks::list_artists_v3(conn, include_featured))
}

#[tauri::command]
pub fn library_list_folders(state: tauri::State<'_, AppState>) -> AppResult<Vec<FolderNode>> {
    state.db.read(repo_tracks::list_folders)
}

// ---------------------------------------------------------------------------
// Pistas (tracks)
// ---------------------------------------------------------------------------

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn tracks_query(
    state: tauri::State<'_, AppState>,
    search: Option<String>,
    sort: Option<crate::state::SortKey>,
    dir: Option<crate::state::SortDir>,
    offset: Option<i64>,
    limit: Option<i64>,
    playlist_id: Option<i64>,
    favorites_only: Option<bool>,
    album: Option<String>,
    artist: Option<String>,
    folder_prefix: Option<String>,
    custom_tag: Option<String>,
    params: Option<TracksQueryParams>,
) -> AppResult<TracksQueryResult> {
    let p = if let Some(p) = params {
        p
    } else {
        TracksQueryParams {
            search,
            sort,
            dir,
            offset: offset.unwrap_or(0),
            limit: limit.unwrap_or(50),
            playlist_id,
            favorites_only,
            album,
            artist,
            folder_prefix,
            custom_tag,
            // Los filtros de fecha solo llegan por el objeto `params`.
            date_field: None,
            date_from: None,
            date_to: None,
            // Los filtros v3 (Fase 7) también llegan solo por `params`.
            ..Default::default()
        }
    };
    state.db.read(|conn| repo_tracks::tracks_query(conn, &p))
}

#[tauri::command]
pub fn track_get(state: tauri::State<'_, AppState>, id: i64) -> AppResult<TrackDetail> {
    state
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, id))
}

pub(crate) fn update_track_file_stats(
    db: &crate::db::Db,
    track_id: i64,
    path: &str,
) -> AppResult<()> {
    let meta = std::fs::metadata(path)
        .map_err(|e| AppError::Io(format!("Failed to read metadata for {path}: {e}")))?;
    let size = meta.len() as i64;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    db.write(|conn| {
        conn.execute(
            "UPDATE track SET size = ?1, mtime = ?2 WHERE id = ?3;",
            rusqlite::params![size, mtime, track_id],
        )?;
        Ok(())
    })
}

#[tauri::command]
pub fn track_update(
    state: tauri::State<'_, AppState>,
    id: i64,
    patch: TrackPatch,
    write_to_file: Option<bool>,
) -> AppResult<TrackDetail> {
    let updated = state
        .db
        .write(|conn| repo_tracks::update_track_metadata(conn, id, &patch))?;

    if write_to_file.unwrap_or(false) {
        let path = std::path::Path::new(&updated.path);
        tags::write_tags_to_file(path, &patch, None)?;
        update_track_file_stats(&state.db, id, &updated.path)?;
        let detail = state
            .db
            .read(|conn| repo_tracks::get_track_detail(conn, id))?;
        maybe_trigger_auto_backup(&state.db);
        return Ok(detail);
    }

    maybe_trigger_auto_backup(&state.db);
    Ok(updated)
}

#[tauri::command]
pub fn track_batch_update(
    state: tauri::State<'_, AppState>,
    ids: Vec<i64>,
    patch: TrackPatch,
    write_to_file: Option<bool>,
) -> AppResult<usize> {
    let count = state
        .db
        .write(|conn| repo_tracks::batch_update_tracks(conn, &ids, &patch))?;

    if write_to_file.unwrap_or(false) {
        for &id in &ids {
            if let Ok(detail) = state
                .db
                .read(|conn| repo_tracks::get_track_detail(conn, id))
            {
                let path = Path::new(&detail.path);
                let _ = tags::write_tags_to_file(path, &patch, None);
                let _ = update_track_file_stats(&state.db, id, &detail.path);
            }
        }
    }

    maybe_trigger_auto_backup(&state.db);

    Ok(count)
}

/// Decodifica la imagen de portada recibida (base64 o ruta), la procesa a miniatura y la registra en `artwork`.
fn ingest_cover_image(
    state: &AppState,
    image_path: Option<&str>,
    image_bytes_b64: Option<&str>,
) -> AppResult<i64> {
    let raw_bytes = if let Some(b64) = image_bytes_b64 {
        decode_base64(b64)
            .ok_or_else(|| AppError::InvalidInput("Invalid base64 image data".into()))?
    } else if let Some(p) = image_path {
        std::fs::read(p)?
    } else {
        return Err(AppError::InvalidInput(
            "Neither imagePath nor imageBytesB64 provided".into(),
        ));
    };
    let processed = covers::process_cover_image(&raw_bytes, &state.cache_dir)?;
    state.db.write(|conn| {
        repo_tracks::upsert_artwork(
            conn,
            &processed.hash,
            &processed.cache_path,
            processed.dominant_color.as_deref(),
        )
    })
}

/// Asigna una portada propia a un álbum. No modifica la portada de sus pistas.
#[tauri::command]
pub fn album_set_cover(
    state: tauri::State<'_, AppState>,
    album: String,
    image_path: Option<String>,
    image_bytes_b64: Option<String>,
) -> AppResult<()> {
    let artwork_id = ingest_cover_image(&state, image_path.as_deref(), image_bytes_b64.as_deref())?;
    state
        .db
        .write(|conn| repo_tracks::set_album_cover(conn, &album, artwork_id))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(())
}

/// Asigna una imagen propia a un artista. No modifica la portada de sus pistas.
#[tauri::command]
pub fn artist_set_cover(
    state: tauri::State<'_, AppState>,
    artist: String,
    image_path: Option<String>,
    image_bytes_b64: Option<String>,
) -> AppResult<()> {
    let artwork_id = ingest_cover_image(&state, image_path.as_deref(), image_bytes_b64.as_deref())?;
    state
        .db
        .write(|conn| repo_tracks::set_artist_cover(conn, &artist, artwork_id))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(())
}

#[tauri::command]
pub fn track_set_cover(
    state: tauri::State<'_, AppState>,
    id: i64,
    image_path: Option<String>,
    image_bytes_b64: Option<String>,
    write_to_file: Option<bool>,
) -> AppResult<TrackDetail> {
    let raw_bytes = if let Some(ref b64) = image_bytes_b64 {
        decode_base64(b64)
            .ok_or_else(|| AppError::InvalidInput("Invalid base64 image data".into()))?
    } else if let Some(ref p) = image_path {
        std::fs::read(p)?
    } else {
        return Err(AppError::InvalidInput(
            "Neither imagePath nor imageBytesB64 provided".into(),
        ));
    };

    let processed = covers::process_cover_image(&raw_bytes, &state.cache_dir)?;
    let artwork_id = state.db.write(|conn| {
        repo_tracks::upsert_artwork(
            conn,
            &processed.hash,
            &processed.cache_path,
            processed.dominant_color.as_deref(),
        )
    })?;

    let updated = state
        .db
        .write(|conn| repo_tracks::set_track_artwork(conn, id, Some(artwork_id)))?;

    if write_to_file.unwrap_or(false) {
        let path = std::path::Path::new(&updated.path);
        tags::write_cover_to_file(path, &raw_bytes)?;
        update_track_file_stats(&state.db, id, &updated.path)?;
        let detail = state
            .db
            .read(|conn| repo_tracks::get_track_detail(conn, id))?;
        maybe_trigger_auto_backup(&state.db);
        return Ok(detail);
    }

    maybe_trigger_auto_backup(&state.db);
    Ok(updated)
}

#[tauri::command]
pub fn track_set_links(
    state: tauri::State<'_, AppState>,
    id: i64,
    links: Vec<TrackLink>,
    write_to_file: Option<bool>,
) -> AppResult<TrackDetail> {
    let updated = state
        .db
        .write(|conn| repo_tracks::set_track_links(conn, id, &links))?;

    if write_to_file.unwrap_or(false) {
        let path = std::path::Path::new(&updated.path);
        tags::write_links_to_file(path, &links)?;
        update_track_file_stats(&state.db, id, &updated.path)?;
        let detail = state
            .db
            .read(|conn| repo_tracks::get_track_detail(conn, id))?;
        maybe_trigger_auto_backup(&state.db);
        return Ok(detail);
    }

    maybe_trigger_auto_backup(&state.db);
    Ok(updated)
}

#[tauri::command]
pub fn track_set_favorite(
    state: tauri::State<'_, AppState>,
    id: i64,
    value: bool,
) -> AppResult<()> {
    state
        .db
        .write(|conn| repo_tracks::set_track_favorite(conn, id, value))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(())
}

/// Elimina permanentemente del disco una pista local y la quita de la biblioteca, playlists y cola.
#[tauri::command]
pub fn track_delete_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    id: i64,
) -> AppResult<bool> {
    let detail = state
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, id))?;
    if detail.root_kind != RootKind::Local {
        return Err(AppError::InvalidInput(
            "Solo se pueden borrar del PC archivos de carpetas locales.".into(),
        ));
    }

    let was_playing_this = state
        .current_track_id
        .lock()
        .ok()
        .and_then(|g| *g)
        .is_some_and(|cur| cur == id);
    if was_playing_this {
        audio_v3::finish_listen(&app, &state);
        if let Ok(audio) = state.audio_engine.lock() {
            let _ = audio.send(AudioCommand::SetNext(None));
            let _ = audio.send(AudioCommand::Stop);
        }
        if let Ok(mut cur) = state.current_track_id.lock() {
            *cur = None;
        }
        if let Ok(mut st) = state.status.lock() {
            *st = PlayerStatus::Stopped;
        }
        if let Ok(mut pos) = state.last_position_ms.lock() {
            *pos = 0;
        }
        let evt = PlayerStateEvent {
            status: PlayerStatus::Stopped,
            track_id: None,
            duration_ms: None,
            volume: state.volume.lock().map(|g| *g).unwrap_or(1.0),
        };
        let _ = events::emit_player_state(&app, &evt);
        let _ = events::emit_player_position(&app, &PlayerPositionEvent { position_ms: 0 });
        // Breve pausa para que el motor libere el descriptor del archivo en Windows antes de borrarlo.
        std::thread::sleep(Duration::from_millis(40));
    }

    let path = PathBuf::from(&detail.path);
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(AppError::Io(format!(
                "No se pudo eliminar el archivo del disco: {err}"
            )));
        }
    }

    state
        .db
        .write(|conn| repo_tracks::remove_tracks(conn, &[id]))?;

    if let Ok(mut q) = state.queue.lock() {
        let mut idx = q.state().track_ids.len();
        while idx > 0 {
            idx -= 1;
            if q.state().track_ids[idx] == id {
                q.remove(idx);
            }
        }
        let q_state = q.state().clone();
        drop(q);
        let _ = events::emit_queue_changed(&app, &q_state);
    }

    maybe_trigger_auto_backup(&state.db);
    save_session_snapshot(&state);
    Ok(true)
}

#[tauri::command]
pub async fn track_get_lyrics(
    state: tauri::State<'_, AppState>,
    id: i64,
    fetch_online: Option<bool>,
) -> AppResult<LyricsData> {
    // Pistas online en streaming (`id < 0`): comparten caché y cascada con el modo inmersivo.
    if id < 0 {
        let empty = LyricsData {
            track_id: id,
            synced_lrc: None,
            plain_text: None,
            source: LyricsSource::None,
        };
        let Some(meta) = crate::online::resolver::active_online_metadata() else {
            return Ok(empty);
        };
        if let Some(cached) = crate::online::resolver::get_cached_online_lyrics(&meta.video_id) {
            return Ok(crate::library::lyrics::lyrics_data_from_rich(&cached));
        }
        if fetch_online != Some(true) {
            return Ok(empty);
        }
        let duration_s = meta
            .duration_ms
            .filter(|ms| *ms > 0)
            .map(|ms| (ms as u64).div_ceil(1_000));
        let clean_album = meta.album.as_deref().filter(|a| {
            let l = a.to_ascii_lowercase();
            !l.contains("visualizaciones")
                && !l.contains("reproducciones")
                && !l.contains("views")
                && !l.contains("vistas")
        });
        for (idx, cand_title) in
            crate::library::lyrics::normalize_lyrics_title_variants(&meta.title)
                .iter()
                .enumerate()
        {
            let cand_album = if idx == 0 { clean_album } else { None };
            if let Some(found) = crate::library::lyrics::fetch_rich_lyrics_cascade(
                &meta.artist,
                cand_title,
                cand_album,
                duration_s,
            )
            .await
            {
                let rich = crate::library::lyrics::rich_lyrics_from_extended_lrc(
                    id,
                    &found.provider,
                    found.synced_lrc.as_deref(),
                    found.plain_text.as_deref(),
                );
                crate::online::resolver::put_cached_online_lyrics(meta.video_id, rich.clone());
                return Ok(crate::library::lyrics::lyrics_data_from_rich(&rich));
            }
        }
        return Ok(empty);
    }

    let detail = state
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, id))?;
    let (cached_lrc, cached_txt) = state
        .db
        .read(|conn| repo_tracks::get_track_lyrics_db(conn, id))?;

    let had_cached = cached_lrc.is_some() || cached_txt.is_some();
    let lyrics = crate::library::lyrics::resolve_track_lyrics(
        id,
        Path::new(&detail.path),
        cached_lrc,
        cached_txt,
    );

    if !had_cached
        && (lyrics.source == LyricsSource::Local || lyrics.source == LyricsSource::Embedded)
    {
        let _ = state.db.write(|conn| {
            repo_tracks::save_track_lyrics(
                conn,
                id,
                lyrics.synced_lrc.as_deref(),
                lyrics.plain_text.as_deref(),
            )
        });
    }

    // v3/v6: búsqueda online explícita: prioriza cascada palabra-por-palabra (Better Lyrics →
    // LyricsPlus → LRCLIB → lrc.red) con normalización de títulos y respaldo en LRCLIB.
    if fetch_online == Some(true) && lyrics.source == LyricsSource::None {
        let artist = detail
            .artist
            .as_deref()
            .or(detail.album_artist.as_deref())
            .unwrap_or_default();
        let title = detail.title.as_deref().unwrap_or_default();
        let duration_s = detail
            .duration_ms
            .filter(|ms| *ms > 0)
            .map(|ms| (ms as u64).div_ceil(1_000));
        for (idx, cand_title) in crate::library::lyrics::normalize_lyrics_title_variants(title)
            .iter()
            .enumerate()
        {
            let cand_album = if idx == 0 {
                detail.album.as_deref()
            } else {
                None
            };
            if let Some(found) = crate::library::lyrics::fetch_rich_lyrics_cascade(
                artist, cand_title, cand_album, duration_s,
            )
            .await
            {
                let _ = state.db.write(|conn| {
                    repo_tracks::save_track_lyrics(
                        conn,
                        id,
                        found.synced_lrc.as_deref(),
                        found.plain_text.as_deref(),
                    )
                });
                maybe_trigger_auto_backup(&state.db);
                return Ok(LyricsData {
                    track_id: id,
                    synced_lrc: found.synced_lrc,
                    plain_text: found.plain_text,
                    source: LyricsSource::Lrclib,
                });
            }
        }
        if let Some(found) = lyrics_visual::fetch_lrclib_for_track(&state.db, &detail).await? {
            return Ok(found);
        }
    }

    Ok(lyrics)
}

#[tauri::command]
pub fn track_save_lyrics(
    state: tauri::State<'_, AppState>,
    id: i64,
    synced_lrc: Option<String>,
    plain_text: Option<String>,
) -> AppResult<LyricsData> {
    state.db.write(|conn| {
        repo_tracks::save_track_lyrics(conn, id, synced_lrc.as_deref(), plain_text.as_deref())
    })?;

    Ok(LyricsData {
        track_id: id,
        synced_lrc,
        plain_text,
        source: LyricsSource::Local,
    })
}

#[tauri::command]
pub fn track_get_waveform(state: tauri::State<'_, AppState>, id: i64) -> AppResult<Vec<f32>> {
    if let Ok(Some(wf)) = state
        .db
        .read(|conn| repo_tracks::get_track_waveform(conn, id))
    {
        if !wf.is_empty() {
            return Ok(wf);
        }
    }

    let detail = state
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, id))?;
    let peaks = crate::library::waveform::compute_waveform_peaks(
        Path::new(&detail.path),
        crate::library::waveform::DEFAULT_WAVEFORM_BUCKETS,
    )?;
    state
        .db
        .write(|conn| repo_tracks::set_track_waveform(conn, id, &peaks))?;

    Ok(crate::library::waveform::waveform_bytes_to_f32(&peaks))
}

// ---------------------------------------------------------------------------
// Reproductor (player)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn player_play_tracks<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    track_ids: Vec<i64>,
    start_index: usize,
) -> AppResult<()> {
    if track_ids.is_empty() {
        return Ok(());
    }
    crate::online::resolver::cancel_active_online_stream();
    state
        .queue
        .lock()
        .unwrap()
        .set_queue(track_ids, start_index);
    let q_state = state.queue.lock().unwrap().state().clone();
    let _ = events::emit_queue_changed(&app, &q_state);

    let active_id = state.queue.lock().unwrap().current_track_id();
    if let Some(id) = active_id {
        play_track_internal(&app, &state, id)?;
    }
    Ok(())
}

#[tauri::command]
pub fn player_toggle<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
) -> AppResult<()> {
    let current_status = *state.status.lock().unwrap();
    match current_status {
        PlayerStatus::Playing => {
            state
                .audio_engine
                .lock()
                .unwrap()
                .send(AudioCommand::Pause)?;
            *state.status.lock().unwrap() = PlayerStatus::Paused;
            let evt = PlayerStateEvent {
                status: PlayerStatus::Paused,
                track_id: *state.current_track_id.lock().unwrap(),
                duration_ms: *state.duration_ms.lock().unwrap(),
                volume: *state.volume.lock().unwrap(),
            };
            let _ = events::emit_player_state(&app, &evt);
        }
        PlayerStatus::Paused => {
            state
                .audio_engine
                .lock()
                .unwrap()
                .send(AudioCommand::Resume)?;
            *state.status.lock().unwrap() = PlayerStatus::Playing;
            let evt = PlayerStateEvent {
                status: PlayerStatus::Playing,
                track_id: *state.current_track_id.lock().unwrap(),
                duration_ms: *state.duration_ms.lock().unwrap(),
                volume: *state.volume.lock().unwrap(),
            };
            let _ = events::emit_player_state(&app, &evt);
        }
        PlayerStatus::Stopped | PlayerStatus::Loading => {
            let current_id = *state.current_track_id.lock().unwrap();
            if current_id.is_none() && crate::online::resolver::has_active_online_stream() {
                if current_status == PlayerStatus::Stopped {
                    if let Some(path) = crate::online::resolver::last_completed_online_file() {
                        let audio = state.audio_engine.lock().unwrap();
                        let _ = audio.send(AudioCommand::SetNext(None));
                        audio.send(AudioCommand::Play(path))?;
                    }
                }
                return Ok(());
            }
            let active_id = {
                let q = state.queue.lock().unwrap();
                q.current_track_id()
                    .or_else(|| q.state.track_ids.first().copied())
            };
            if let Some(id) = active_id {
                play_track_internal(&app, &state, id)?;
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn player_next<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
) -> AppResult<()> {
    let next_id = state.queue.lock().unwrap().next_manual();
    let q_state = state.queue.lock().unwrap().state().clone();
    let _ = events::emit_queue_changed(&app, &q_state);
    if let Some(id) = next_id {
        play_track_internal(&app, &state, id)?;
    } else {
        audio_v3::finish_listen(&app, &state);
        state
            .audio_engine
            .lock()
            .unwrap()
            .send(AudioCommand::Stop)?;
        *state.status.lock().unwrap() = PlayerStatus::Stopped;
        let evt = PlayerStateEvent {
            status: PlayerStatus::Stopped,
            track_id: *state.current_track_id.lock().unwrap(),
            duration_ms: *state.duration_ms.lock().unwrap(),
            volume: *state.volume.lock().unwrap(),
        };
        let _ = events::emit_player_state(&app, &evt);
    }
    save_session_snapshot(&state);
    Ok(())
}

#[tauri::command]
pub fn player_prev<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
) -> AppResult<()> {
    let pos_ms = *state.last_position_ms.lock().unwrap();
    let is_online = state.current_track_id.lock().unwrap().is_none()
        && crate::online::resolver::has_active_online_stream();
    if is_online {
        match crate::online::resolver::handle_online_seek(0) {
            crate::online::resolver::OnlineSeekAction::PromoteAndSeek(full_path) => {
                *state.last_position_ms.lock().unwrap() = 0;
                let audio = state.audio_engine.lock().unwrap();
                let _ = audio.send(AudioCommand::SetNext(None));
                audio.send(AudioCommand::PlayAt(full_path, Duration::from_millis(0)))?;
            }
            crate::online::resolver::OnlineSeekAction::Deferred => {
                return Ok(());
            }
            crate::online::resolver::OnlineSeekAction::NormalSeek => {
                *state.last_position_ms.lock().unwrap() = 0;
                state
                    .audio_engine
                    .lock()
                    .unwrap()
                    .send(AudioCommand::Seek(Duration::from_millis(0)))?;
            }
        }
        let pos_evt = PlayerPositionEvent { position_ms: 0 };
        let _ = events::emit_player_position(&app, &pos_evt);
        return Ok(());
    }
    let action = state.queue.lock().unwrap().prev_manual(pos_ms);
    let q_state = state.queue.lock().unwrap().state().clone();
    let _ = events::emit_queue_changed(&app, &q_state);
    match action {
        crate::queue::PrevAction::Restart(_) => {
            state
                .audio_engine
                .lock()
                .unwrap()
                .send(AudioCommand::Seek(Duration::from_millis(0)))?;
            *state.last_position_ms.lock().unwrap() = 0;
            let pos_evt = PlayerPositionEvent { position_ms: 0 };
            let _ = events::emit_player_position(&app, &pos_evt);
        }
        crate::queue::PrevAction::Previous(id) => {
            play_track_internal(&app, &state, id)?;
        }
        crate::queue::PrevAction::None => {}
    }
    save_session_snapshot(&state);
    Ok(())
}

#[tauri::command]
pub fn player_stop<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
) -> AppResult<()> {
    audio_v3::finish_listen(&app, &state);
    crate::online::resolver::cancel_active_online_stream();
    state
        .audio_engine
        .lock()
        .unwrap()
        .send(AudioCommand::Stop)?;
    *state.status.lock().unwrap() = PlayerStatus::Stopped;
    *state.last_position_ms.lock().unwrap() = 0;
    let evt = PlayerStateEvent {
        status: PlayerStatus::Stopped,
        track_id: *state.current_track_id.lock().unwrap(),
        duration_ms: *state.duration_ms.lock().unwrap(),
        volume: *state.volume.lock().unwrap(),
    };
    let _ = events::emit_player_state(&app, &evt);
    let pos_evt = PlayerPositionEvent { position_ms: 0 };
    let _ = events::emit_player_position(&app, &pos_evt);
    save_session_snapshot(&state);
    Ok(())
}

#[tauri::command]
pub fn player_seek<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    position_ms: u64,
) -> AppResult<()> {
    let is_online = state.current_track_id.lock().unwrap().is_none()
        && crate::online::resolver::has_active_online_stream();
    if is_online {
        match crate::online::resolver::handle_online_seek(position_ms) {
            crate::online::resolver::OnlineSeekAction::PromoteAndSeek(full_path) => {
                *state.last_position_ms.lock().unwrap() = position_ms;
                let res = {
                    let audio = state.audio_engine.lock().unwrap();
                    let _ = audio.send(AudioCommand::SetNext(None));
                    audio.send(AudioCommand::PlayAt(
                        full_path,
                        Duration::from_millis(position_ms),
                    ))
                };
                if res.is_ok() {
                    crate::os::media_controls::sync_position(&app, position_ms);
                }
                return res;
            }
            crate::online::resolver::OnlineSeekAction::Deferred => {
                // La descarga en segundo plano aún está completándose; el salto se aplicará
                // automáticamente en cuanto termine sin congelar ni emitir error al `StreamPcmSource`.
                return Ok(());
            }
            crate::online::resolver::OnlineSeekAction::NormalSeek => {}
        }
    }
    *state.last_position_ms.lock().unwrap() = position_ms;
    let res = state
        .audio_engine
        .lock()
        .unwrap()
        .send(AudioCommand::Seek(Duration::from_millis(position_ms)));
    if res.is_ok() {
        crate::os::media_controls::sync_position(&app, position_ms);
    }
    res
}

#[tauri::command]
pub fn player_set_volume<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    volume: f32,
) -> AppResult<()> {
    let clamped = volume.clamp(0.0, 1.0);
    *state.volume.lock().unwrap() = clamped;
    state
        .audio_engine
        .lock()
        .unwrap()
        .send(AudioCommand::SetVolume(clamped))?;
    let evt = PlayerStateEvent {
        status: *state.status.lock().unwrap(),
        track_id: *state.current_track_id.lock().unwrap(),
        duration_ms: *state.duration_ms.lock().unwrap(),
        volume: clamped,
    };
    let _ = events::emit_player_state(&app, &evt);
    save_session_snapshot(&state);
    Ok(())
}

#[tauri::command]
pub fn player_set_ab_loop(
    state: tauri::State<'_, AppState>,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
    active: bool,
) -> AppResult<AbLoop> {
    let ab_loop = AbLoop {
        start_ms,
        end_ms,
        active,
    };
    *state.ab_loop.lock().unwrap() = ab_loop;
    state
        .audio_engine
        .lock()
        .unwrap()
        .send(AudioCommand::SetAbLoop(ab_loop))?;
    Ok(ab_loop)
}

#[tauri::command]
pub fn player_set_sleep_timer(
    state: tauri::State<'_, AppState>,
    minutes: Option<u64>,
) -> AppResult<Option<u64>> {
    match minutes {
        Some(m) if m > 0 => {
            let dur = Duration::from_secs(m * 60);
            *state.sleep_timer_deadline.lock().unwrap() = Some(std::time::Instant::now() + dur);
            state
                .audio_engine
                .lock()
                .unwrap()
                .send(AudioCommand::SetSleepTimer(Some(dur)))?;
            Ok(Some(m * 60))
        }
        _ => {
            *state.sleep_timer_deadline.lock().unwrap() = None;
            state
                .audio_engine
                .lock()
                .unwrap()
                .send(AudioCommand::SetSleepTimer(None))?;
            Ok(None)
        }
    }
}

#[tauri::command]
pub fn player_list_devices() -> AppResult<Vec<AudioDeviceInfo>> {
    Ok(crate::audio::list_audio_devices())
}

#[tauri::command]
pub fn player_set_device(state: tauri::State<'_, AppState>, name: Option<String>) -> AppResult<()> {
    state
        .audio_engine
        .lock()
        .unwrap()
        .send(AudioCommand::SetDevice(name.clone()))?;

    let mut settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    settings.audio_device = name;
    state
        .db
        .write(|conn| repo_tracks::set_settings(conn, &settings))?;
    Ok(())
}

#[tauri::command]
pub fn viz_set_enabled(state: tauri::State<'_, AppState>, enabled: bool) -> AppResult<()> {
    state.viz_enabled.store(enabled, Ordering::Relaxed);
    state.audio_engine.lock().unwrap().set_tap_enabled(enabled);
    if enabled {
        crate::audio::analyzer::wake_analyzer();
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Cola (queue)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn queue_get(state: tauri::State<'_, AppState>) -> AppResult<QueueState> {
    Ok(state.queue.lock().unwrap().state().clone())
}

#[tauri::command]
pub fn queue_add<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    track_ids: Vec<i64>,
    mode: QueueAddMode,
) -> AppResult<QueueState> {
    state.queue.lock().unwrap().add(track_ids, mode);
    refresh_next_preload(&state);
    let q = state.queue.lock().unwrap().state().clone();
    let _ = events::emit_queue_changed(&app, &q);
    save_session_snapshot(&state);
    Ok(q)
}

#[tauri::command]
pub fn queue_remove<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    index: usize,
) -> AppResult<QueueState> {
    state.queue.lock().unwrap().remove(index);
    refresh_next_preload(&state);
    let q = state.queue.lock().unwrap().state().clone();
    let _ = events::emit_queue_changed(&app, &q);
    save_session_snapshot(&state);
    Ok(q)
}

#[tauri::command]
pub fn queue_move<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    from: usize,
    to: usize,
) -> AppResult<QueueState> {
    state.queue.lock().unwrap().move_item(from, to);
    refresh_next_preload(&state);
    let q = state.queue.lock().unwrap().state().clone();
    let _ = events::emit_queue_changed(&app, &q);
    save_session_snapshot(&state);
    Ok(q)
}

#[tauri::command]
pub fn queue_set_repeat<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    mode: RepeatMode,
) -> AppResult<QueueState> {
    state.queue.lock().unwrap().set_repeat(mode);
    refresh_next_preload(&state);
    let q = state.queue.lock().unwrap().state().clone();
    let _ = events::emit_queue_changed(&app, &q);
    save_session_snapshot(&state);
    Ok(q)
}

#[tauri::command]
pub fn queue_set_shuffle<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    enabled: bool,
) -> AppResult<QueueState> {
    state.queue.lock().unwrap().set_shuffle(enabled);
    refresh_next_preload(&state);
    let q = state.queue.lock().unwrap().state().clone();
    let _ = events::emit_queue_changed(&app, &q);
    save_session_snapshot(&state);
    Ok(q)
}

// ---------------------------------------------------------------------------
// Listas de reproducción (playlists)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn playlist_list(state: tauri::State<'_, AppState>) -> AppResult<Vec<Playlist>> {
    state.db.read(repo_playlists::list_playlists)
}

#[tauri::command]
pub fn playlist_create(state: tauri::State<'_, AppState>, name: String) -> AppResult<Playlist> {
    let p = state
        .db
        .write(|conn| repo_playlists::create_playlist(conn, &name, None))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(p)
}

#[tauri::command]
pub fn playlist_create_smart(
    state: tauri::State<'_, AppState>,
    name: String,
    rules: SmartPlaylistRules,
    folder_name: Option<String>,
) -> AppResult<Playlist> {
    let p = state.db.write(|conn| {
        repo_playlists::create_smart_playlist(conn, &name, &rules, folder_name.as_deref())
    })?;
    maybe_trigger_auto_backup(&state.db);
    Ok(p)
}

#[tauri::command]
pub fn playlist_update_smart(
    state: tauri::State<'_, AppState>,
    id: i64,
    name: String,
    rules: SmartPlaylistRules,
    folder_name: Option<String>,
) -> AppResult<Playlist> {
    let p = state.db.write(|conn| {
        repo_playlists::update_smart_playlist(conn, id, &name, &rules, folder_name.as_deref())
    })?;
    maybe_trigger_auto_backup(&state.db);
    Ok(p)
}

#[tauri::command]
pub fn playlist_set_folder(
    state: tauri::State<'_, AppState>,
    id: i64,
    folder_name: Option<String>,
) -> AppResult<Playlist> {
    let p = state
        .db
        .write(|conn| repo_playlists::set_playlist_folder(conn, id, folder_name.as_deref()))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(p)
}

#[tauri::command]
pub fn playlist_rename(
    state: tauri::State<'_, AppState>,
    id: i64,
    name: String,
) -> AppResult<Playlist> {
    let p = state
        .db
        .write(|conn| repo_playlists::rename_playlist(conn, id, &name))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(p)
}

#[tauri::command]
pub fn playlist_delete(state: tauri::State<'_, AppState>, id: i64) -> AppResult<()> {
    state
        .db
        .write(|conn| repo_playlists::delete_playlist(conn, id))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(())
}

#[tauri::command]
pub fn playlist_add_tracks(
    state: tauri::State<'_, AppState>,
    playlist_id: i64,
    track_ids: Vec<i64>,
) -> AppResult<()> {
    state
        .db
        .write(|conn| repo_playlists::add_tracks_to_playlist(conn, playlist_id, &track_ids))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(())
}

#[tauri::command]
pub fn playlist_remove_tracks(
    state: tauri::State<'_, AppState>,
    playlist_id: i64,
    track_ids: Vec<i64>,
) -> AppResult<()> {
    state
        .db
        .write(|conn| repo_playlists::remove_tracks_from_playlist(conn, playlist_id, &track_ids))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(())
}

#[tauri::command]
pub fn playlist_move_track(
    state: tauri::State<'_, AppState>,
    playlist_id: i64,
    track_id: i64,
    new_position: f64,
) -> AppResult<()> {
    state.db.write(|conn| {
        repo_playlists::move_playlist_track(conn, playlist_id, track_id, new_position)
    })?;
    maybe_trigger_auto_backup(&state.db);
    Ok(())
}

#[tauri::command]
pub fn playlist_export_m3u8(
    state: tauri::State<'_, AppState>,
    id: i64,
    target_path: String,
) -> AppResult<String> {
    state
        .db
        .read(|conn| repo_playlists::export_playlist_m3u8(conn, id, Path::new(&target_path)))
}

#[tauri::command]
pub fn playlist_import_m3u8(
    state: tauri::State<'_, AppState>,
    source_path: String,
    name: Option<String>,
) -> AppResult<Playlist> {
    let p = state.db.write(|conn| {
        repo_playlists::import_playlist_m3u8(conn, Path::new(&source_path), name.as_deref())
    })?;
    maybe_trigger_auto_backup(&state.db);
    Ok(p)
}

// ---------------------------------------------------------------------------
// Backup y Ventana (Fase 2)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn backup_export_json(
    state: tauri::State<'_, AppState>,
    target_path: String,
) -> AppResult<String> {
    state
        .db
        .read(|conn| crate::db::backup::export_backup_json(conn, Path::new(&target_path)))
}

#[tauri::command]
pub fn backup_import_json(
    state: tauri::State<'_, AppState>,
    source_path: String,
) -> AppResult<BackupRestoreResult> {
    state
        .db
        .write(|conn| crate::db::backup::import_backup_json(conn, Path::new(&source_path)))
}

const MINI_WINDOW_WIDTH: f64 = 320.0;
const MINI_WINDOW_HEIGHT: f64 = 96.0;
const NORMAL_MIN_WIDTH: f64 = 960.0;
const NORMAL_MIN_HEIGHT: f64 = 600.0;
const DEFAULT_NORMAL_WIDTH: f64 = 1280.0;
const DEFAULT_NORMAL_HEIGHT: f64 = 800.0;
const MINI_EXIT_WIDTH_THRESHOLD: f64 = 500.0;
const MINI_EXIT_HEIGHT_THRESHOLD: f64 = 200.0;
/// Ventana temporal (ms) tras una transición programática para descartar eventos
/// `WindowEvent::Resized` rezagados autogenerados por Windows/winit.
const MINI_TRANSITION_COOLDOWN_MS: u64 = 350;

/// Indica si la ventana principal está actualmente en modo mini-player.
pub static MINI_MODE: AtomicBool = AtomicBool::new(false);

/// Flag atómico lock-free activo mientras se muta la ventana en `apply_mini_mode`.
/// Evita cualquier reentrada síncrona de `WM_SIZE` / `WindowEvent::Resized` en el mismo hilo.
static MINI_TRANSITION_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Tamaño lógico de la ventana normal guardado antes de entrar en mini-player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogicalWindowSize {
    pub width: f64,
    pub height: f64,
}

/// Acción idempotente a ejecutar al solicitar un cambio de modo mini-player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MiniModeAction {
    NoOp,
    Enter,
    Exit,
}

/// Estado interno de guarda de transición y geometría previa de la ventana normal.
#[derive(Debug)]
pub struct MiniWindowGuard {
    in_transition: bool,
    cooldown_until: Option<Instant>,
    saved_normal_size: Option<LogicalWindowSize>,
}

impl Default for MiniWindowGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl MiniWindowGuard {
    pub const fn new() -> Self {
        Self {
            in_transition: false,
            cooldown_until: None,
            saved_normal_size: None,
        }
    }

    /// Devuelve `true` si hay una transición en curso o dentro de la ventana de enfriamiento.
    pub fn should_ignore_resize(&self, now: Instant) -> bool {
        if self.in_transition {
            return true;
        }
        matches!(self.cooldown_until, Some(until) if now < until)
    }

    /// Marca el inicio de una transición programática de ventana.
    pub fn begin_transition(&mut self) {
        self.in_transition = true;
        self.cooldown_until = None;
    }

    /// Finaliza la transición programática y abre la ventana temporal de enfriamiento.
    pub fn end_transition(&mut self, now: Instant, cooldown: Duration) {
        self.in_transition = false;
        self.cooldown_until = Some(now + cooldown);
    }

    /// Guarda el tamaño lógico de la ventana normal cuando no está minimizada ni maximizada
    /// y sus dimensiones corresponden a una ventana normal válida.
    pub fn record_normal_size(
        &mut self,
        is_minimized: bool,
        is_maximized: bool,
        logical_width: f64,
        logical_height: f64,
    ) {
        if is_minimized || is_maximized || !logical_width.is_finite() || !logical_height.is_finite()
        {
            return;
        }
        if logical_width > MINI_EXIT_WIDTH_THRESHOLD && logical_height > MINI_EXIT_HEIGHT_THRESHOLD
        {
            self.saved_normal_size = Some(LogicalWindowSize {
                width: logical_width.max(NORMAL_MIN_WIDTH),
                height: logical_height.max(NORMAL_MIN_HEIGHT),
            });
        }
    }

    /// Devuelve el tamaño lógico a restaurar al salir del mini-player:
    /// el último tamaño normal guardado o `1280×800` por defecto.
    pub fn restore_normal_size(&self) -> LogicalWindowSize {
        self.saved_normal_size.unwrap_or(LogicalWindowSize {
            width: DEFAULT_NORMAL_WIDTH,
            height: DEFAULT_NORMAL_HEIGHT,
        })
    }
}

static MINI_WINDOW_GUARD: Mutex<MiniWindowGuard> = Mutex::new(MiniWindowGuard::new());

/// Determina de forma idempotente si el cambio de modo requiere entrar, salir o no hacer nada.
pub fn plan_mini_mode_action(current_mini: bool, target_mini: bool) -> MiniModeAction {
    match (current_mini, target_mini) {
        (false, true) => MiniModeAction::Enter,
        (true, false) => MiniModeAction::Exit,
        _ => MiniModeAction::NoOp,
    }
}

/// Indica si los eventos `WindowEvent::Resized` deben ignorarse temporalmente por estar
/// aplicando una transición programática entre modo normal y mini-player.
pub fn is_mini_transition_active() -> bool {
    if MINI_TRANSITION_ACTIVE.load(Ordering::Acquire) {
        return true;
    }
    MINI_WINDOW_GUARD
        .lock()
        .map(|guard| guard.should_ignore_resize(Instant::now()))
        .unwrap_or(false)
}

/// Registra el tamaño lógico actual de la ventana normal para restaurarlo al salir de mini-player.
pub fn record_normal_window_size(
    is_minimized: bool,
    is_maximized: bool,
    logical_width: f64,
    logical_height: f64,
) {
    if let Ok(mut guard) = MINI_WINDOW_GUARD.lock() {
        guard.record_normal_size(is_minimized, is_maximized, logical_width, logical_height);
    }
}

fn saved_normal_size_for_restore() -> LogicalWindowSize {
    MINI_WINDOW_GUARD
        .lock()
        .map(|guard| guard.restore_normal_size())
        .unwrap_or(LogicalWindowSize {
            width: DEFAULT_NORMAL_WIDTH,
            height: DEFAULT_NORMAL_HEIGHT,
        })
}

struct MiniTransitionScope;

impl MiniTransitionScope {
    fn enter() -> Self {
        MINI_TRANSITION_ACTIVE.store(true, Ordering::Release);
        if let Ok(mut guard) = MINI_WINDOW_GUARD.lock() {
            guard.begin_transition();
        }
        Self
    }
}

impl Drop for MiniTransitionScope {
    fn drop(&mut self) {
        if let Ok(mut guard) = MINI_WINDOW_GUARD.lock() {
            guard.end_transition(
                Instant::now(),
                Duration::from_millis(MINI_TRANSITION_COOLDOWN_MS),
            );
        }
        MINI_TRANSITION_ACTIVE.store(false, Ordering::Release);
    }
}

/// Activa o desactiva el modo mini-player de la ventana principal (tamaño, mínimo y siempre visible).
///
/// Es idempotente: si el modo ya coincide con `enabled`, evita redimensionar/ocultar la ventana
/// y devuelve `false`. Si se produce una transición real, oculta la ventana antes de cambiar su
/// estado/tamaño para suprimir animaciones bruscas de zoom de Windows y devuelve `true`.
pub fn apply_mini_mode_with_notify<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    enabled: bool,
    always_on_top: Option<bool>,
    emit_event: bool,
) -> bool {
    let prev = MINI_MODE.swap(enabled, Ordering::AcqRel);
    let action = plan_mini_mode_action(prev, enabled);
    let Some(window) = app.get_webview_window("main") else {
        return action != MiniModeAction::NoOp;
    };

    match action {
        MiniModeAction::NoOp => {
            if enabled {
                if let Some(aot) = always_on_top {
                    let _ = window.set_always_on_top(aot);
                }
            }
            return false;
        }
        MiniModeAction::Enter => {
            let _guard = MiniTransitionScope::enter();
            let was_minimized = window.is_minimized().unwrap_or(false);
            let was_maximized = window.is_maximized().unwrap_or(false);

            // Guardamos el tamaño lógico normal previo solo cuando la ventana está en estado normal.
            if !was_minimized && !was_maximized {
                let scale = window.scale_factor().unwrap_or(1.0);
                if let Ok(size) = window.inner_size() {
                    let logical = size.to_logical::<f64>(scale);
                    record_normal_window_size(false, false, logical.width, logical.height);
                }
            }

            // Ocultamos antes de desminimizar/desmaximizar/redimensionar para evitar el zoom brusco
            // de Windows al restaurar a tamaño completo antes de encoger a 320×96.
            let _ = window.hide();
            if was_minimized {
                let _ = window.unminimize();
            }
            if was_maximized || window.is_maximized().unwrap_or(false) {
                let _ = window.unmaximize();
            }

            let mini_size = tauri::Size::Logical(tauri::LogicalSize {
                width: MINI_WINDOW_WIDTH,
                height: MINI_WINDOW_HEIGHT,
            });
            let _ = window.set_always_on_top(always_on_top.unwrap_or(true));
            let _ = window.set_min_size(Some(mini_size));
            let _ = window.set_size(mini_size);

            if emit_event {
                let _ = events::emit_enter_mini_mode(app);
            }
            let _ = window.show();
        }
        MiniModeAction::Exit => {
            let _guard = MiniTransitionScope::enter();
            let was_minimized = window.is_minimized().unwrap_or(false);
            let was_maximized = window.is_maximized().unwrap_or(false);
            let target_size = saved_normal_size_for_restore();

            // Ocultamos antes de desmaximizar/redimensionar para evitar el salto visual a pantalla
            // completa o de la tarjeta mini estirada antes de restaurar el tamaño normal guardado.
            let _ = window.hide();
            if was_minimized {
                let _ = window.unminimize();
            }
            if was_maximized || window.is_maximized().unwrap_or(false) {
                let _ = window.unmaximize();
            }

            let _ = window.set_always_on_top(false);
            let normal_min = tauri::Size::Logical(tauri::LogicalSize {
                width: NORMAL_MIN_WIDTH,
                height: NORMAL_MIN_HEIGHT,
            });
            let normal_size = tauri::Size::Logical(tauri::LogicalSize {
                width: target_size.width,
                height: target_size.height,
            });
            let _ = window.set_min_size(Some(normal_min));
            let _ = window.set_size(normal_size);

            if emit_event {
                let _ = events::emit_exit_mini_mode(app);
            }
            let _ = window.show();
            let _ = window.set_focus();
        }
    }

    true
}

/// Activa o desactiva el modo mini-player de la ventana principal sin emitir evento de vuelta.
pub fn apply_mini_mode<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    enabled: bool,
    always_on_top: Option<bool>,
) {
    let _ = apply_mini_mode_with_notify(app, enabled, always_on_top, false);
}

/// Evalúa si la ventana en modo mini-player debe salir de dicho modo según su estado
/// de maximización o sus dimensiones lógicas (manejando correctamente el escalado de pantalla DPI).
pub fn should_exit_mini_mode(is_maximized: bool, logical_width: f64, logical_height: f64) -> bool {
    is_maximized
        || logical_width > MINI_EXIT_WIDTH_THRESHOLD
        || logical_height > MINI_EXIT_HEIGHT_THRESHOLD
}

#[tauri::command]
pub fn window_set_mini_mode<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    _state: tauri::State<'_, AppState>,
    enabled: bool,
    always_on_top: Option<bool>,
) -> AppResult<()> {
    apply_mini_mode(&app, enabled, always_on_top);
    Ok(())
}

// ---------------------------------------------------------------------------
// Paquetes de biblioteca (exportar / importar música + metadatos + imágenes)
// ---------------------------------------------------------------------------

fn pack_event(
    operation: PackOperation,
    phase: PackPhase,
    done: u64,
    total: u64,
    message: Option<String>,
) -> PackProgressEvent {
    PackProgressEvent {
        operation,
        phase,
        done,
        total,
        message,
    }
}

/// Exporta la biblioteca `root_id` a un ZIP en `target_path`. El progreso llega por `pack://progress`.
#[tauri::command]
pub fn library_export_pack<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    root_id: i64,
    target_path: String,
) -> AppResult<()> {
    let db = Arc::clone(&state.db);
    std::thread::Builder::new()
        .name("cx-pack-export".into())
        .spawn(move || {
            let op = PackOperation::Export;
            let progress_app = app.clone();
            let result = pack::export_pack(
                &db,
                root_id,
                std::path::Path::new(&target_path),
                &move |done, total, current| {
                    let _ = events::emit_pack_progress(
                        &progress_app,
                        &pack_event(
                            op,
                            PackPhase::Working,
                            done,
                            total,
                            Some(current.to_string()),
                        ),
                    );
                },
            );
            let evt = match result {
                Ok(_) => pack_event(op, PackPhase::Done, 1, 1, Some(target_path)),
                Err(e) => pack_event(op, PackPhase::Error, 0, 1, Some(e.to_string())),
            };
            let _ = events::emit_pack_progress(&app, &evt);
        })
        .map_err(|e| AppError::Internal(format!("Failed to spawn export thread: {e}")))?;
    Ok(())
}

/// Importa un paquete: lo extrae en `dest_dir`, añade `dest_dir/music` como biblioteca, la escanea y
/// restaura metadatos e imágenes. El progreso llega por `pack://progress` y `library://scan`.
#[tauri::command]
pub fn library_import_pack<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    pack_path: String,
    dest_dir: String,
) -> AppResult<()> {
    // Validación rápida y síncrona para informar al instante de un paquete inválido.
    pack::read_manifest(std::path::Path::new(&pack_path))?;

    let db = Arc::clone(&state.db);
    let cancel = Arc::clone(&state.scan_cancel);
    cancel.store(false, Ordering::Relaxed);
    let cache_dir = state.cache_dir.clone();
    std::thread::Builder::new()
        .name("cx-pack-import".into())
        .spawn(move || {
            let op = PackOperation::Import;
            let progress_app = app.clone();
            let scan_app = app.clone();
            let result = pack::import_pack(
                &db,
                std::path::Path::new(&pack_path),
                std::path::Path::new(&dest_dir),
                &cache_dir,
                cancel,
                &move |done, total, current| {
                    let _ = events::emit_pack_progress(
                        &progress_app,
                        &pack_event(
                            op,
                            PackPhase::Working,
                            done,
                            total,
                            Some(current.to_string()),
                        ),
                    );
                },
                move |evt| {
                    let _ = events::emit_library_scan(&scan_app, &evt);
                },
            );
            if result.is_ok() {
                // La importación añade una raíz nueva: la vigilancia debe incluirla.
                library_v3::restart_watcher(&app);
            }
            let evt = match result {
                Ok(summary) => pack_event(op, PackPhase::Done, 1, 1, Some(summary.root_path)),
                Err(e) => pack_event(op, PackPhase::Error, 0, 1, Some(e.to_string())),
            };
            let _ = events::emit_pack_progress(&app, &evt);
        })
        .map_err(|e| AppError::Internal(format!("Failed to spawn import thread: {e}")))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Ajustes (settings)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn settings_get(state: tauri::State<'_, AppState>) -> AppResult<Settings> {
    state.db.read(repo_tracks::get_settings)
}

#[tauri::command]
pub fn settings_set<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    settings: Settings,
) -> AppResult<Settings> {
    // El EQ y el DSP se validan antes de persistir nada (`INVALID_INPUT`).
    audio_v3::validate_audio_settings(&settings)?;
    let previous = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    state
        .db
        .write(|conn| repo_tracks::set_settings(conn, &settings))?;

    let current_track_gain = state
        .current_track_id
        .lock()
        .unwrap()
        .and_then(|id| {
            state
                .db
                .read(|conn| repo_tracks::get_track_detail(conn, id))
                .ok()
        })
        .and_then(|t| t.replaygain_db.map(|v| v as f32));

    let _ = state
        .audio_engine
        .lock()
        .unwrap()
        .send(AudioCommand::SetReplayGain {
            enabled: settings.replaygain_enabled,
            track_gain_db: current_track_gain,
            preamp_db: settings.replaygain_preamp_db,
        });

    // WP44: dispositivo por defecto, EQ y DSP; vigilancia de carpetas si cambió la indexación.
    audio_v3::apply_changed_audio_settings(&app, &state, &previous, &settings);
    if library_v3::library_settings_changed(&previous, &settings) {
        library_v3::restart_watcher_async(&app);
    }
    // WP49: arranca, reinicia o detiene el servidor Subsonic (en otro hilo).
    crate::integrations::subsonic::apply_settings_async(&app);

    if settings.auto_backup_drive {
        if let Some(ref bp) = settings.backup_path {
            if !bp.trim().is_empty() {
                let _ = state
                    .db
                    .read(|conn| crate::db::backup::export_backup_json(conn, Path::new(bp)));
            }
        }
    }

    Ok(settings)
}

// ---------------------------------------------------------------------------
// Actualizador automático (updater)
// ---------------------------------------------------------------------------

const UPDATE_PROGRESS_THROTTLE: Duration = Duration::from_millis(100);

/// Calcula el porcentaje entero (`0..=100`) de descarga de una actualización sin desbordamiento.
pub fn compute_update_percent(downloaded_bytes: u64, total_bytes: Option<u64>) -> Option<u8> {
    let total = total_bytes?;
    if total == 0 {
        return None;
    }
    if downloaded_bytes >= total {
        return Some(100);
    }
    let pct = ((downloaded_bytes as u128) * 100) / (total as u128);
    Some(pct.min(100) as u8)
}

/// Comprueba si existe una actualización firmada disponible en el endpoint configurado.
#[tauri::command]
pub async fn app_check_update<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> AppResult<UpdateInfo> {
    let current_version = app.package_info().version.to_string();
    let updater = app
        .updater()
        .map_err(|e| AppError::Internal(format!("No se pudo inicializar el actualizador: {e}")))?;

    let update = updater
        .check()
        .await
        .map_err(|e| AppError::Internal(format!("Error al buscar actualizaciones: {e}")))?;

    match update {
        Some(u) => Ok(UpdateInfo {
            available: true,
            current_version,
            version: Some(u.version),
            body: u.body,
            date: u.date.map(|d| d.to_string()),
        }),
        None => Ok(UpdateInfo {
            available: false,
            current_version,
            version: None,
            body: None,
            date: None,
        }),
    }
}

/// Descarga, verifica e instala la actualización disponible emitiendo `app://update-progress`,
/// y reinicia la aplicación al finalizar.
#[tauri::command]
pub async fn app_install_update<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> AppResult<()> {
    let updater = app
        .updater()
        .map_err(|e| AppError::Internal(format!("No se pudo inicializar el actualizador: {e}")))?;

    let maybe_update = updater.check().await.map_err(|e| {
        let msg = format!("Error al comprobar la actualización: {e}");
        let _ = events::emit_update_progress(
            &app,
            &UpdateProgressEvent {
                stage: UpdateStage::Error,
                downloaded_bytes: 0,
                total_bytes: None,
                percent: None,
                message: Some(msg.clone()),
            },
        );
        AppError::Internal(msg)
    })?;

    let Some(update) = maybe_update else {
        return Err(AppError::NotFound(
            "No hay actualizaciones disponibles para instalar".into(),
        ));
    };

    let _ = events::emit_update_progress(
        &app,
        &UpdateProgressEvent {
            stage: UpdateStage::Downloading,
            downloaded_bytes: 0,
            total_bytes: None,
            percent: Some(0),
            message: None,
        },
    );

    let progress_state = Arc::new(Mutex::new((0u64, None::<u64>, Instant::now())));
    let chunk_state = Arc::clone(&progress_state);
    let finish_state = Arc::clone(&progress_state);
    let chunk_app = app.clone();
    let finish_app = app.clone();

    let install_result = update
        .download_and_install(
            move |chunk_length, content_length| {
                if let Ok(mut guard) = chunk_state.lock() {
                    let (ref mut downloaded, ref mut total, ref mut last_emit) = *guard;
                    let is_first = *downloaded == 0;
                    *downloaded = downloaded.saturating_add(chunk_length as u64);
                    if let Some(len) = content_length {
                        *total = Some(len);
                    }
                    let pct = compute_update_percent(*downloaded, *total);
                    let now = Instant::now();
                    if is_first
                        || pct == Some(100)
                        || now.duration_since(*last_emit) >= UPDATE_PROGRESS_THROTTLE
                    {
                        *last_emit = now;
                        let _ = events::emit_update_progress(
                            &chunk_app,
                            &UpdateProgressEvent {
                                stage: UpdateStage::Downloading,
                                downloaded_bytes: *downloaded,
                                total_bytes: *total,
                                percent: pct,
                                message: None,
                            },
                        );
                    }
                }
            },
            move || {
                let (downloaded, total) =
                    finish_state.lock().map(|g| (g.0, g.1)).unwrap_or((0, None));
                let _ = events::emit_update_progress(
                    &finish_app,
                    &UpdateProgressEvent {
                        stage: UpdateStage::Installing,
                        downloaded_bytes: downloaded,
                        total_bytes: total,
                        percent: Some(100),
                        message: None,
                    },
                );
            },
        )
        .await;

    let (final_downloaded, final_total) = progress_state
        .lock()
        .map(|g| (g.0, g.1))
        .unwrap_or((0, None));

    if let Err(e) = install_result {
        let msg = format!("Error al descargar o instalar la actualización: {e}");
        let _ = events::emit_update_progress(
            &app,
            &UpdateProgressEvent {
                stage: UpdateStage::Error,
                downloaded_bytes: final_downloaded,
                total_bytes: final_total,
                percent: compute_update_percent(final_downloaded, final_total),
                message: Some(msg.clone()),
            },
        );
        return Err(AppError::Internal(msg));
    }

    let _ = events::emit_update_progress(
        &app,
        &UpdateProgressEvent {
            stage: UpdateStage::Restarting,
            downloaded_bytes: final_downloaded,
            total_bytes: final_total,
            percent: Some(100),
            message: None,
        },
    );

    app.restart()
}

// ---------------------------------------------------------------------------
// Catálogo remoto sincronizable (WP36)
// ---------------------------------------------------------------------------

/// Comprueba si existen pistas nuevas o actualizadas en el catálogo remoto sin mutar la biblioteca.
#[tauri::command]
pub async fn catalog_check<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    url: Option<String>,
) -> AppResult<CatalogCheckResult> {
    let settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    let app_data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("cx_player_data"));
    catalog::check_catalog(url.as_deref(), &settings, &app_data_dir).await
}

/// Inicia en segundo plano la sincronización incremental del catálogo remoto, emitiendo
/// `catalog://sync` y `library://scan`. Evita ejecuciones concurrentes mediante `catalog_sync_lock`.
#[tauri::command]
pub fn catalog_sync<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    url: Option<String>,
    dest_dir: Option<String>,
) -> AppResult<()> {
    let Ok(lock_guard) = Arc::clone(&state.catalog_sync_lock).try_lock_owned() else {
        return Ok(());
    };

    let db = Arc::clone(&state.db);
    let cache_dir = state.cache_dir.clone();
    let cancel = Arc::clone(&state.scan_cancel);
    cancel.store(false, Ordering::Relaxed);
    let app_data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("cx_player_data"));

    tauri::async_runtime::spawn(async move {
        let _guard = lock_guard;
        let throttle = Arc::new(Mutex::new(events::CatalogSyncThrottle::new()));
        let progress_app = app.clone();
        let scan_app = app.clone();
        let watcher_app = app.clone();
        let throttle_cb = Arc::clone(&throttle);

        let _ = catalog::sync_catalog(
            db,
            &app_data_dir,
            &cache_dir,
            cancel,
            url.as_deref(),
            dest_dir.as_deref(),
            move |evt: CatalogSyncProgressEvent| {
                if let Ok(mut guard) = throttle_cb.lock() {
                    let _ = events::emit_catalog_sync_throttled(&progress_app, &mut guard, &evt);
                }
            },
            move |scan_evt| {
                let _ = events::emit_library_scan(&scan_app, &scan_evt);
            },
        )
        .await;
        // El catálogo puede haber registrado una raíz nueva: reinicia la vigilancia.
        library_v3::restart_watcher_async(&watcher_app);
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_base64_valid() {
        let text = "Hello, CX Player!";
        // "Hello, CX Player!" in base64 is "SGVsbG8sIENYIFBsYXllciE="
        let b64 = "SGVsbG8sIENYIFBsYXllciE=";
        let decoded = decode_base64(b64).expect("should decode base64");
        assert_eq!(String::from_utf8(decoded).unwrap(), text);
    }

    #[test]
    fn test_decode_base64_data_uri_prefix() {
        let b64 = "data:image/jpeg;base64,SGVsbG8=";
        let decoded = decode_base64(b64).expect("should decode data URI");
        assert_eq!(String::from_utf8(decoded).unwrap(), "Hello");
    }

    #[test]
    fn test_decode_base64_invalid() {
        let b64 = "!!!not_base64???";
        assert!(decode_base64(b64).is_none());
    }

    #[test]
    fn test_save_session_snapshot() {
        let state = AppState::default();
        *state.volume.lock().unwrap() = 0.85;
        *state.last_position_ms.lock().unwrap() = 45000;
        state
            .queue
            .lock()
            .unwrap()
            .add(vec![10, 20, 30], QueueAddMode::End);

        save_session_snapshot(&state);

        let loaded = crate::queue::SessionSnapshot::load_from_db(&state.db)
            .expect("should query db")
            .expect("should find snapshot");

        assert_eq!(loaded.volume, 0.85);
        assert_eq!(loaded.position_ms, 45000);
        assert_eq!(loaded.queue.track_ids, vec![10, 20, 30]);
    }

    #[test]
    fn test_devices_list() {
        let devices = player_list_devices().expect("devices query should succeed");
        assert!(devices.iter().filter(|d| d.is_default).count() <= 1);
        if std::env::var_os("CI").is_none() {
            assert!(!devices.is_empty());
        }
    }

    #[test]
    fn test_maybe_trigger_auto_backup_disabled() {
        let state = AppState::default();
        // Default settings has auto_backup_drive: false
        maybe_trigger_auto_backup(&state.db);
    }

    #[test]
    fn test_should_exit_mini_mode_when_maximized() {
        // Al maximizar, siempre debe salir de modo mini independientemente del tamaño
        assert!(should_exit_mini_mode(true, 320.0, 96.0));
        assert!(should_exit_mini_mode(true, 100.0, 50.0));
    }

    #[test]
    fn test_should_stay_in_mini_mode_with_high_dpi_scaling() {
        // En pantallas con escalado (100 %, 125 %, 150 %, 175 %, 200 %), el mini-player
        // tiene un tamaño lógico constante de 320×96.
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let physical_w = 320.0 * scale;
            let physical_h = 96.0 * scale;
            let logical_w = physical_w / scale;
            let logical_h = physical_h / scale;

            assert!(
                !should_exit_mini_mode(false, logical_w, logical_h),
                "No debe salir de modo mini a escala {scale:.2}"
            );
        }
    }

    #[test]
    fn test_should_exit_mini_mode_when_resized_to_normal() {
        // Ventana normal (1024×700 o 1280×800) debe provocar la salida
        assert!(should_exit_mini_mode(false, 1024.0, 700.0));
        assert!(should_exit_mini_mode(false, 1280.0, 800.0));
        assert!(should_exit_mini_mode(false, 501.0, 96.0));
        assert!(should_exit_mini_mode(false, 320.0, 201.0));
    }

    #[test]
    fn test_plan_mini_mode_action_is_idempotent() {
        assert_eq!(plan_mini_mode_action(false, true), MiniModeAction::Enter);
        assert_eq!(plan_mini_mode_action(true, false), MiniModeAction::Exit);
        assert_eq!(plan_mini_mode_action(true, true), MiniModeAction::NoOp);
        assert_eq!(plan_mini_mode_action(false, false), MiniModeAction::NoOp);
    }

    #[test]
    fn test_mini_window_guard_ignores_resize_during_transition_and_cooldown() {
        let mut guard = MiniWindowGuard::new();
        let t0 = Instant::now();
        let cooldown = Duration::from_millis(MINI_TRANSITION_COOLDOWN_MS);

        assert!(!guard.should_ignore_resize(t0));

        guard.begin_transition();
        assert!(guard.should_ignore_resize(t0));
        assert!(guard.should_ignore_resize(t0 + Duration::from_secs(5)));

        guard.end_transition(t0, cooldown);
        assert!(guard.should_ignore_resize(t0));
        assert!(guard.should_ignore_resize(t0 + Duration::from_millis(200)));
        assert!(
            guard.should_ignore_resize(t0 + Duration::from_millis(MINI_TRANSITION_COOLDOWN_MS - 1))
        );
        assert!(!guard.should_ignore_resize(t0 + cooldown));
        assert!(!guard.should_ignore_resize(t0 + cooldown + Duration::from_millis(50)));
    }

    #[test]
    fn test_mini_window_guard_saves_and_restores_previous_normal_size() {
        let mut guard = MiniWindowGuard::new();

        // Sin tamaño guardado previo, vuelve al tamaño por defecto 1280×800
        assert_eq!(
            guard.restore_normal_size(),
            LogicalWindowSize {
                width: DEFAULT_NORMAL_WIDTH,
                height: DEFAULT_NORMAL_HEIGHT,
            }
        );

        // Tamaño normal válido se conserva exactamente
        guard.record_normal_size(false, false, 1120.0, 740.0);
        assert_eq!(
            guard.restore_normal_size(),
            LogicalWindowSize {
                width: 1120.0,
                height: 740.0,
            }
        );

        // Tamaños por debajo del mínimo normal pero mayores que el umbral mini se acotan al mínimo
        guard.record_normal_size(false, false, 800.0, 500.0);
        assert_eq!(
            guard.restore_normal_size(),
            LogicalWindowSize {
                width: NORMAL_MIN_WIDTH,
                height: NORMAL_MIN_HEIGHT,
            }
        );
    }

    #[test]
    fn test_mini_window_guard_ignores_maximized_minimized_and_mini_dimensions() {
        let mut guard = MiniWindowGuard::new();
        guard.record_normal_size(false, false, 1150.0, 720.0);

        // Maximizada: no debe sobreescribir el tamaño normal previo
        guard.record_normal_size(false, true, 1920.0, 1080.0);
        // Minimizada: no debe sobreescribir con 0×0
        guard.record_normal_size(true, false, 0.0, 0.0);
        // Tamaño del mini-player: no debe sobreescribir
        guard.record_normal_size(false, false, MINI_WINDOW_WIDTH, MINI_WINDOW_HEIGHT);
        // Valores no finitos: ignorados
        guard.record_normal_size(false, false, f64::NAN, 700.0);
        guard.record_normal_size(false, false, 1024.0, f64::INFINITY);

        assert_eq!(
            guard.restore_normal_size(),
            LogicalWindowSize {
                width: 1150.0,
                height: 720.0,
            }
        );
    }

    #[test]
    fn test_compute_update_percent_cases() {
        assert_eq!(compute_update_percent(0, None), None);
        assert_eq!(compute_update_percent(500, None), None);
        assert_eq!(compute_update_percent(0, Some(0)), None);
        assert_eq!(compute_update_percent(100, Some(0)), None);
        assert_eq!(compute_update_percent(0, Some(1_000)), Some(0));
        assert_eq!(compute_update_percent(250, Some(1_000)), Some(25));
        assert_eq!(compute_update_percent(500, Some(1_000)), Some(50));
        assert_eq!(compute_update_percent(999, Some(1_000)), Some(99));
        assert_eq!(compute_update_percent(1_000, Some(1_000)), Some(100));
        assert_eq!(compute_update_percent(1_500, Some(1_000)), Some(100));
        // Sin desbordamiento con tamaños u64 grandes
        assert_eq!(
            compute_update_percent((u64::MAX - 1) / 2, Some(u64::MAX - 1)),
            Some(50)
        );
    }

    #[test]
    fn test_update_ipc_types_serialization() {
        let info = UpdateInfo {
            available: true,
            current_version: "1.0.0".to_string(),
            version: Some("1.1.0".to_string()),
            body: Some("Mejoras varias".to_string()),
            date: Some("2026-11-30T00:00:00Z".to_string()),
        };
        let info_json = serde_json::to_value(&info).unwrap();
        assert_eq!(info_json["available"], true);
        assert_eq!(info_json["currentVersion"], "1.0.0");
        assert_eq!(info_json["version"], "1.1.0");
        assert_eq!(info_json["body"], "Mejoras varias");
        assert_eq!(info_json["date"], "2026-11-30T00:00:00Z");

        let evt = UpdateProgressEvent {
            stage: UpdateStage::Downloading,
            downloaded_bytes: 512,
            total_bytes: Some(1024),
            percent: Some(50),
            message: None,
        };
        let evt_json = serde_json::to_value(&evt).unwrap();
        assert_eq!(evt_json["stage"], "downloading");
        assert_eq!(evt_json["downloadedBytes"], 512);
        assert_eq!(evt_json["totalBytes"], 1024);
        assert_eq!(evt_json["percent"], 50);
        assert!(evt_json["message"].is_null());
    }
}
