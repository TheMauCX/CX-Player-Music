//! Comandos v5 de metadatos en línea (`docs/contracts/ipc.md` §2.16 y §3.3):
//! `track_metadata_search`, `track_metadata_apply` y `tracks_metadata_autofill`.
//!
//! La red es asíncrona; base de datos, etiquetas y portadas se procesan en el pool de bloqueo.
//! Ningún comando hace peticiones por su cuenta: solo al invocarlos el frontend o, tras una
//! descarga de yt-dlp, si `Settings.metadataAutoFetch` está activo.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::Emitter;

use crate::commands::{maybe_trigger_auto_backup, update_track_file_stats};
use crate::db::{repo_tracks, Db};
use crate::error::{AppError, AppResult};
use crate::library::covers::process_cover_image;
use crate::library::metadata_fetch::{
    self, MetadataApplyOptions, MetadataAutofillResult, MetadataCandidate, MetadataEndpoints,
    MetadataProgressEvent, MetadataQuery, SearchMode, AUTOFILL_MIN_SCORE,
};
use crate::library::tags;
use crate::state::{AppState, TrackDetail};

/// Busca candidatos para la pista (o para `query`, si el usuario escribió una búsqueda).
#[tauri::command]
pub async fn track_metadata_search(
    state: tauri::State<'_, AppState>,
    id: i64,
    query: Option<String>,
) -> AppResult<Vec<MetadataCandidate>> {
    let detail = state
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, id))?;
    let query = MetadataQuery::from_track(&detail, query.as_deref());
    metadata_fetch::search_candidates(
        &MetadataEndpoints::default(),
        &query,
        SearchMode::Interactive,
    )
    .await
}

/// Aplica el candidato elegido por el usuario.
#[tauri::command]
pub async fn track_metadata_apply(
    state: tauri::State<'_, AppState>,
    id: i64,
    candidate: MetadataCandidate,
    options: MetadataApplyOptions,
) -> AppResult<TrackDetail> {
    let db = Arc::clone(&state.db);
    let (detail, changed) = apply_candidate(
        Arc::clone(&db),
        state.cache_dir.clone(),
        &MetadataEndpoints::default(),
        id,
        &candidate,
        options,
    )
    .await?;
    if changed {
        maybe_trigger_auto_backup(&db);
    }
    Ok(detail)
}

/// Completa varias pistas con su mejor candidato si es una coincidencia segura.
#[tauri::command]
pub async fn tracks_metadata_autofill<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    ids: Vec<i64>,
    options: MetadataApplyOptions,
) -> AppResult<MetadataAutofillResult> {
    let db = Arc::clone(&state.db);
    let cache_dir = state.cache_dir.clone();
    let endpoints = MetadataEndpoints::default();
    let total = ids.len();
    let mut result = MetadataAutofillResult::default();

    for (i, id) in ids.into_iter().enumerate() {
        match autofill_track(Arc::clone(&db), cache_dir.clone(), &endpoints, id, options).await {
            Ok(AutofillOutcome::Updated) => result.updated += 1,
            Ok(AutofillOutcome::Unchanged) => result.unchanged += 1,
            Ok(AutofillOutcome::NotFound) => result.not_found += 1,
            Err(e) => {
                eprintln!("[metadata] pista {id}: {e}");
                result.failed += 1;
            }
        }
        let _ = app.emit(
            "metadata://progress",
            MetadataProgressEvent {
                done: i + 1,
                total,
                track_id: Some(id),
            },
        );
    }
    if result.updated > 0 {
        maybe_trigger_auto_backup(&db);
    }
    Ok(result)
}

/// Resultado de autocompletar una pista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutofillOutcome {
    Updated,
    Unchanged,
    NotFound,
}

/// Núcleo de [`tracks_metadata_autofill`] para una pista (también lo usa la cola de descargas).
pub async fn autofill_track(
    db: Arc<Db>,
    cache_dir: PathBuf,
    endpoints: &MetadataEndpoints,
    id: i64,
    options: MetadataApplyOptions,
) -> AppResult<AutofillOutcome> {
    let detail = db.read(|conn| repo_tracks::get_track_detail(conn, id))?;
    let query = MetadataQuery::from_track(&detail, None);
    let candidates =
        metadata_fetch::search_candidates(endpoints, &query, SearchMode::Autofill).await?;
    let Some(best) = candidates
        .into_iter()
        .next()
        .filter(|c| c.score >= AUTOFILL_MIN_SCORE)
    else {
        return Ok(AutofillOutcome::NotFound);
    };
    let (_, changed) = apply_candidate(db, cache_dir, endpoints, id, &best, options).await?;
    Ok(if changed {
        AutofillOutcome::Updated
    } else {
        AutofillOutcome::Unchanged
    })
}

/// Aplica el candidato: campos y portada de la pista y, con `includeCover`, la foto de sus
/// artistas que aún no tengan imagen. Devuelve la pista resultante y si cambió algo.
pub async fn apply_candidate(
    db: Arc<Db>,
    cache_dir: PathBuf,
    endpoints: &MetadataEndpoints,
    id: i64,
    candidate: &MetadataCandidate,
    options: MetadataApplyOptions,
) -> AppResult<(TrackDetail, bool)> {
    let (detail, changed) =
        apply_track_fields(Arc::clone(&db), cache_dir.clone(), id, candidate, options).await?;
    let artists_added = if options.include_cover {
        fill_artist_images(db, cache_dir, endpoints, &detail).await
    } else {
        0
    };
    Ok((detail, changed || artists_added > 0))
}

/// Artistas sin foto en Deezer en esta sesión: no se vuelven a buscar.
static ARTIST_PICTURE_MISSES: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn artist_miss_known(name: &str) -> bool {
    ARTIST_PICTURE_MISSES
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|set| set.contains(&name.to_lowercase())))
        .unwrap_or(false)
}

fn remember_artist_miss(name: &str) {
    if let Ok(mut g) = ARTIST_PICTURE_MISSES.lock() {
        g.get_or_insert_with(HashSet::new)
            .insert(name.to_lowercase());
    }
}

/// Pone foto (de Deezer) a los artistas de la pista que no tengan imagen propia (máx. 3).
/// Nunca reemplaza una imagen existente. Los fallos se ignoran. Devuelve cuántas añadió.
pub async fn fill_artist_images(
    db: Arc<Db>,
    cache_dir: PathBuf,
    endpoints: &MetadataEndpoints,
    detail: &TrackDetail,
) -> usize {
    let names = detail
        .artist
        .as_deref()
        .map(metadata_fetch::split_artists)
        .unwrap_or_default();
    let mut added = 0;
    for name in names.into_iter().take(3) {
        let has_image = db
            .read(|conn| {
                Ok(conn
                    .query_row(
                        "SELECT 1 FROM artist_cover WHERE lower(artist) = lower(?1) LIMIT 1;",
                        [&name],
                        |_| Ok(()),
                    )
                    .is_ok())
            })
            .unwrap_or(true);
        if has_image || artist_miss_known(&name) {
            continue;
        }
        let url = match metadata_fetch::artist_picture_url(endpoints, &name).await {
            Ok(Some(url)) => url,
            Ok(None) => {
                remember_artist_miss(&name);
                continue;
            }
            Err(_) => continue,
        };
        let Ok(bytes) = metadata_fetch::download_cover(&url).await else {
            continue;
        };
        let db_apply = Arc::clone(&db);
        let cache = cache_dir.clone();
        let applied = tauri::async_runtime::spawn_blocking(move || -> AppResult<()> {
            let processed = process_cover_image(&bytes, &cache)?;
            db_apply.write(|conn| {
                let artwork_id = repo_tracks::upsert_artwork(
                    conn,
                    &processed.hash,
                    &processed.cache_path,
                    processed.dominant_color.as_deref(),
                )?;
                repo_tracks::set_artist_cover(conn, &name, artwork_id)
            })
        })
        .await;
        if matches!(applied, Ok(Ok(()))) {
            added += 1;
        }
    }
    added
}

/// Aplica los campos del candidato (según `options`) y, si procede, su portada.
async fn apply_track_fields(
    db: Arc<Db>,
    cache_dir: PathBuf,
    id: i64,
    candidate: &MetadataCandidate,
    options: MetadataApplyOptions,
) -> AppResult<(TrackDetail, bool)> {
    let detail = db.read(|conn| repo_tracks::get_track_detail(conn, id))?;
    let patch = metadata_fetch::build_patch(&detail, candidate, options.overwrite);

    let wants_cover = options.include_cover && (options.overwrite || detail.artwork_path.is_none());
    let cover = match candidate.cover_url.as_deref().filter(|_| wants_cover) {
        Some(url) => match metadata_fetch::download_cover(url).await {
            Ok(bytes) => Some(bytes),
            // Sin portada pero con datos: se aplican los datos igualmente.
            Err(_) if patch.is_some() => None,
            Err(e) => return Err(e),
        },
        None => None,
    };
    if patch.is_none() && cover.is_none() {
        return Ok((detail, false));
    }

    let write_to_file = options.write_to_file;
    tauri::async_runtime::spawn_blocking(move || -> AppResult<(TrackDetail, bool)> {
        let path = detail.path.clone();
        if let Some(patch) = &patch {
            db.write(|conn| repo_tracks::update_track_metadata(conn, id, patch))?;
            if write_to_file {
                tags::write_tags_to_file(Path::new(&path), patch, None)?;
            }
        }
        if let Some(bytes) = &cover {
            let processed = process_cover_image(bytes, &cache_dir)?;
            db.write(|conn| {
                let artwork_id = repo_tracks::upsert_artwork(
                    conn,
                    &processed.hash,
                    &processed.cache_path,
                    processed.dominant_color.as_deref(),
                )?;
                repo_tracks::set_track_artwork(conn, id, Some(artwork_id))
            })?;
            if write_to_file {
                tags::write_cover_to_file(Path::new(&path), bytes)?;
            }
        }
        if write_to_file {
            update_track_file_stats(&db, id, &path)?;
        }
        let updated = db.read(|conn| repo_tracks::get_track_detail(conn, id))?;
        Ok((updated, true))
    })
    .await
    .map_err(|e| AppError::Internal(format!("Error aplicando metadatos: {e}")))?
}
