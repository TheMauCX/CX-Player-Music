//! Comandos v3 de biblioteca (WP44, `docs/contracts/ipc.md` §3.1): valoración, géneros, años,
//! duplicados, pistas ausentes, sonoridad, historial y estadísticas, además de la gestión de la
//! vigilancia de carpetas.
//!
//! Los argumentos de `history_query`, `stats_top_*` y `stats_summary` llegan "aplanados" (como
//! `HistoryQueryParams` / `StatsRangeParams & { limit }` en el contrato).

use std::sync::atomic::Ordering;
use std::sync::Arc;

use tauri::Manager;

use crate::commands::maybe_trigger_auto_backup;
use crate::db::{repo_stats, repo_tracks};
use crate::error::{AppError, AppResult};
use crate::events;
use crate::library::loudness;
use crate::library::watcher::LibraryWatcher;
use crate::state::{
    AppState, DailyActivityResult, DuplicateGroup, GenreSummary, HistoryQueryParams,
    HistoryQueryResult, LibraryCounts, LibraryStorageSummary, LoudnessPhase, Settings,
    StatsRangeParams, StatsSummary, TopArtist, TopTrack, TracksQueryParams, YearSummary,
};

// ---------------------------------------------------------------------------
// Vigilancia de carpetas
// ---------------------------------------------------------------------------

/// `true` si algún ajuste que afecta a la indexación cambió entre `previous` y `next`.
pub fn library_settings_changed(previous: &Settings, next: &Settings) -> bool {
    previous.watch_folders != next.watch_folders
        || previous.library_excluded_paths != next.library_excluded_paths
        || previous.min_track_duration_s != next.min_track_duration_s
        || previous.min_track_size_kb != next.min_track_size_kb
        || previous.artist_separators != next.artist_separators
        || previous.genre_separators != next.genre_separators
        || previous.use_folder_covers != next.use_folder_covers
}

/// Detiene la vigilancia actual y la arranca de nuevo según las raíces y los ajustes vigentes.
///
/// Con `watchFolders = false` solo detiene. Bloquea mientras termina el lote en curso del
/// vigilante anterior, así que desde un comando conviene usar [`restart_watcher_async`].
pub fn restart_watcher<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let state = app.state::<AppState>();
    let Ok(mut guard) = state.watcher.lock() else {
        return;
    };
    if let Some(mut previous) = guard.take() {
        previous.stop();
    }
    let settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    if !settings.watch_folders {
        return;
    }
    let Ok(roots) = state.db.read(repo_tracks::list_roots) else {
        return;
    };
    let emit_app = app.clone();
    match LibraryWatcher::start_with_cache_dir(
        Arc::clone(&state.db),
        roots,
        settings,
        state.cache_dir.clone(),
        move |evt| {
            let _ = events::emit_library_watch(&emit_app, &evt);
        },
    ) {
        Ok(watcher) => *guard = Some(watcher),
        Err(err) => eprintln!("No se pudo iniciar la vigilancia de carpetas: {err}"),
    }
}

/// Reinicia la vigilancia en un hilo propio para no bloquear el comando que la provoca.
pub fn restart_watcher_async<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("cx-watcher-restart".into())
        .spawn(move || restart_watcher(&app));
}

// ---------------------------------------------------------------------------
// Pistas, listados y mantenimiento
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn track_set_rating(
    state: tauri::State<'_, AppState>,
    id: i64,
    value: Option<i32>,
) -> AppResult<()> {
    state
        .db
        .write(|conn| repo_tracks::set_track_rating(conn, id, value))?;
    maybe_trigger_auto_backup(&state.db);
    Ok(())
}

#[tauri::command]
pub fn library_list_genres(state: tauri::State<'_, AppState>) -> AppResult<Vec<GenreSummary>> {
    state.db.read(repo_tracks::list_genres)
}

#[tauri::command]
pub fn library_list_years(state: tauri::State<'_, AppState>) -> AppResult<Vec<YearSummary>> {
    state.db.read(repo_tracks::list_years)
}

#[tauri::command]
pub fn library_counts(state: tauri::State<'_, AppState>) -> AppResult<LibraryCounts> {
    state.db.read(repo_tracks::library_counts)
}

#[tauri::command]
pub fn tracks_query_ids(
    state: tauri::State<'_, AppState>,
    params: TracksQueryParams,
) -> AppResult<Vec<i64>> {
    state
        .db
        .read(|conn| repo_tracks::tracks_query_ids(conn, &params))
}

#[tauri::command]
pub fn library_find_duplicates(
    state: tauri::State<'_, AppState>,
) -> AppResult<Vec<DuplicateGroup>> {
    state.db.read(repo_tracks::find_duplicates)
}

/// Borra pistas ausentes (`ids = null` borra todas las `missing`) y devuelve las filas borradas.
#[tauri::command]
pub fn library_purge_missing(
    state: tauri::State<'_, AppState>,
    ids: Option<Vec<i64>>,
) -> AppResult<usize> {
    let removed = state
        .db
        .write(|conn| repo_tracks::purge_missing(conn, ids.as_deref()))?;
    if removed > 0 {
        maybe_trigger_auto_backup(&state.db);
    }
    Ok(removed)
}

/// Quita pistas de la biblioteca aunque sigan en disco (nunca borra archivos) y devuelve las
/// filas borradas. También las quita de la cola, salvo la pista que está sonando.
#[tauri::command]
pub fn library_remove_tracks<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    ids: Vec<i64>,
) -> AppResult<usize> {
    let removed = state
        .db
        .write(|conn| repo_tracks::remove_tracks(conn, &ids))?;
    if removed == 0 {
        return Ok(0);
    }

    let queue_snapshot = {
        let mut queue = state
            .queue
            .lock()
            .map_err(|e| AppError::Internal(format!("Queue lock poisoned: {e}")))?;
        let current = queue.state().current_index;
        let doomed: Vec<usize> = queue
            .state()
            .track_ids
            .iter()
            .enumerate()
            .filter(|(i, id)| Some(*i) != current && ids.contains(id))
            .map(|(i, _)| i)
            .collect();
        for index in doomed.iter().rev() {
            queue.remove(*index);
        }
        (!doomed.is_empty()).then(|| queue.state().clone())
    };
    if let Some(q_state) = queue_snapshot {
        let _ = crate::events::emit_queue_changed(&app, &q_state);
        crate::commands::save_session_snapshot(&state);
    }

    maybe_trigger_auto_backup(&state.db);
    Ok(removed)
}

// ---------------------------------------------------------------------------
// Sonoridad EBU R128
// ---------------------------------------------------------------------------

/// Inicia el análisis de sonoridad en segundo plano (progreso por `loudness://progress`).
///
/// Con `trackIds = null` analiza todas las pistas disponibles. Si ya hay un análisis en curso,
/// la llamada no hace nada.
#[tauri::command]
pub fn library_analyze_loudness<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    track_ids: Option<Vec<i64>>,
    only_missing: bool,
) -> AppResult<()> {
    if state.loudness_running.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let ids = match track_ids {
        Some(ids) => ids,
        None => match state.db.read(|conn| {
            let mut stmt = conn.prepare("SELECT id FROM track WHERE missing = 0 ORDER BY id;")?;
            let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row?);
            }
            Ok(ids)
        }) {
            Ok(ids) => ids,
            Err(err) => {
                state.loudness_running.store(false, Ordering::Release);
                return Err(err);
            }
        },
    };

    state.loudness_cancel.store(false, Ordering::Relaxed);
    let running = Arc::clone(&state.loudness_running);
    let progress_app = app.clone();
    let started = loudness::analyze_tracks(
        Arc::clone(&state.db),
        ids,
        only_missing,
        Arc::clone(&state.loudness_cancel),
        move |evt| {
            let finished = evt.phase != LoudnessPhase::Working;
            let _ = events::emit_loudness_progress(&progress_app, &evt);
            if finished {
                running.store(false, Ordering::Release);
            }
        },
    );
    match started {
        // El hilo queda desacoplado: termina solo y libera `loudness_running`.
        Ok(_handle) => Ok(()),
        Err(err) => {
            state.loudness_running.store(false, Ordering::Release);
            Err(err)
        }
    }
}

#[tauri::command]
pub fn library_cancel_loudness(state: tauri::State<'_, AppState>) -> AppResult<()> {
    state.loudness_cancel.store(true, Ordering::Relaxed);
    Ok(())
}

// ---------------------------------------------------------------------------
// Historial y estadísticas
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn history_query(
    state: tauri::State<'_, AppState>,
    offset: i64,
    limit: i64,
    from: Option<i64>,
    to: Option<i64>,
    track_id: Option<i64>,
    include_skipped: Option<bool>,
) -> AppResult<HistoryQueryResult> {
    if limit < 0 || offset < 0 {
        return Err(AppError::InvalidInput(
            "offset y limit no pueden ser negativos".into(),
        ));
    }
    let params = HistoryQueryParams {
        offset,
        limit,
        from,
        to,
        track_id,
        include_skipped,
    };
    state
        .db
        .read(|conn| repo_stats::history_query(conn, &params))
}

/// Borra eventos del historial y devuelve cuántos se borraron.
#[tauri::command]
pub fn history_delete(state: tauri::State<'_, AppState>, event_ids: Vec<i64>) -> AppResult<usize> {
    let deleted = state
        .db
        .write(|conn| repo_stats::history_delete(conn, &event_ids))?;
    if deleted > 0 {
        maybe_trigger_auto_backup(&state.db);
    }
    Ok(deleted)
}

#[tauri::command]
pub fn stats_top_tracks(
    state: tauri::State<'_, AppState>,
    from: Option<i64>,
    to: Option<i64>,
    limit: i64,
) -> AppResult<Vec<TopTrack>> {
    let range = StatsRangeParams { from, to };
    state
        .db
        .read(|conn| repo_stats::stats_top_tracks(conn, &range, limit))
}

#[tauri::command]
pub fn stats_top_artists(
    state: tauri::State<'_, AppState>,
    from: Option<i64>,
    to: Option<i64>,
    limit: i64,
) -> AppResult<Vec<TopArtist>> {
    let range = StatsRangeParams { from, to };
    state
        .db
        .read(|conn| repo_stats::stats_top_artists(conn, &range, limit))
}

#[tauri::command]
pub fn stats_summary(
    state: tauri::State<'_, AppState>,
    from: Option<i64>,
    to: Option<i64>,
) -> AppResult<StatsSummary> {
    let range = StatsRangeParams { from, to };
    state
        .db
        .read(|conn| repo_stats::stats_summary(conn, &range))
}

#[tauri::command]
pub fn stats_daily_activity(
    state: tauri::State<'_, AppState>,
    days: Option<i64>,
) -> AppResult<DailyActivityResult> {
    state
        .db
        .read(|conn| repo_stats::stats_daily_activity(conn, days.unwrap_or(365)))
}

#[tauri::command]
pub fn library_storage_summary(
    state: tauri::State<'_, AppState>,
) -> AppResult<LibraryStorageSummary> {
    state.db.read(repo_stats::library_storage_summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_settings_changed_detects_only_indexing_settings() {
        let base = Settings::default();
        assert!(!library_settings_changed(&base, &base.clone()));

        let mut other = base.clone();
        other.theme = crate::state::ThemeMode::Light;
        other.natural_sort = !base.natural_sort;
        assert!(!library_settings_changed(&base, &other));

        let mut watch = base.clone();
        watch.watch_folders = !base.watch_folders;
        assert!(library_settings_changed(&base, &watch));

        let mut excluded = base.clone();
        excluded.library_excluded_paths.push("C:/Skip".into());
        assert!(library_settings_changed(&base, &excluded));

        let mut min_dur = base.clone();
        min_dur.min_track_duration_s = 30;
        assert!(library_settings_changed(&base, &min_dur));

        let mut separators = base.clone();
        separators.artist_separators.push(" & ".into());
        assert!(library_settings_changed(&base, &separators));
    }

    #[test]
    fn stats_and_history_queries_work_on_empty_database() {
        let state = AppState::default();
        let range = StatsRangeParams::default();
        let summary = state
            .db
            .read(|conn| repo_stats::stats_summary(conn, &range))
            .expect("resumen");
        assert_eq!(summary.total_plays, 0);
        assert_eq!(summary.plays_by_hour.len(), 24);
        assert_eq!(summary.plays_by_weekday.len(), 7);
        let history = state
            .db
            .read(|conn| {
                repo_stats::history_query(
                    conn,
                    &HistoryQueryParams {
                        offset: 0,
                        limit: 50,
                        ..Default::default()
                    },
                )
            })
            .expect("historial");
        assert_eq!(history.total, 0);
    }
}
