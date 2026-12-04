//! Comandos v3 de descubrimiento (WP50, `docs/contracts/ipc.md` §3.1): "CX Wrapped",
//! "En este día", similares por co-escucha, repetir N veces y marcadores.
//!
//! Todo corre en hilos de control (comandos de Tauri); nada toca el hilo de audio.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::commands::{refresh_next_preload, save_session_snapshot};
use crate::db::{repo_extras, repo_stats};
use crate::error::{AppError, AppResult};
use crate::events;
use crate::state::{AppState, Bookmark, OnThisDayGroup, QueueState, WrappedReport};

/// Máximo de repeticiones aceptado por `queue_set_repeat_n`.
pub const REPEAT_N_MAX: u32 = 99;

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Valida el argumento de `queue_set_repeat_n` (`1..=99` o `None`).
pub fn validate_repeat_n(count: Option<u32>) -> AppResult<Option<u32>> {
    match count {
        None => Ok(None),
        Some(n) if (1..=REPEAT_N_MAX).contains(&n) => Ok(Some(n)),
        Some(n) => Err(AppError::InvalidInput(format!(
            "Las repeticiones deben estar entre 1 y {REPEAT_N_MAX} (recibido {n})"
        ))),
    }
}

// ---------------------------------------------------------------------------
// Descubrimiento
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn wrapped_get(state: tauri::State<'_, AppState>, year: i32) -> AppResult<WrappedReport> {
    state.db.read(|conn| repo_stats::wrapped_get(conn, year))
}

/// "En este día": `date` en segundos Unix (defecto: ahora, hora local).
#[tauri::command]
pub fn discovery_on_this_day(
    state: tauri::State<'_, AppState>,
    date: Option<i64>,
) -> AppResult<Vec<OnThisDayGroup>> {
    let date = date.unwrap_or_else(now_secs);
    state.db.read(|conn| repo_stats::on_this_day(conn, date))
}

#[tauri::command]
pub fn discovery_similar(
    state: tauri::State<'_, AppState>,
    track_id: i64,
    limit: i64,
) -> AppResult<Vec<i64>> {
    state
        .db
        .read(|conn| repo_stats::similar_tracks(conn, track_id, limit))
}

// ---------------------------------------------------------------------------
// Cola: repetir N veces
// ---------------------------------------------------------------------------

/// Fija las repeticiones restantes de la pista actual (`null` desactiva; sin pista actual no
/// hay nada que repetir y el valor queda en `null`).
///
/// El contador lo decrementa `process_audio_events` (hilo de eventos) al terminar la pista.
#[tauri::command]
pub fn queue_set_repeat_n<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    count: Option<u32>,
) -> AppResult<QueueState> {
    let count = validate_repeat_n(count)?;
    state
        .queue
        .lock()
        .map_err(|e| AppError::Internal(format!("Queue lock poisoned: {e}")))?
        .set_repeat_n(count);
    // La precarga gapless depende de `repeat_n` (la siguiente es la misma pista).
    refresh_next_preload(&state);
    let q = state
        .queue
        .lock()
        .map_err(|e| AppError::Internal(format!("Queue lock poisoned: {e}")))?
        .state()
        .clone();
    let _ = events::emit_queue_changed(&app, &q);
    save_session_snapshot(&state);
    Ok(q)
}

// ---------------------------------------------------------------------------
// Marcadores
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn bookmark_list(state: tauri::State<'_, AppState>, track_id: i64) -> AppResult<Vec<Bookmark>> {
    state
        .db
        .read(|conn| repo_extras::list_bookmarks(conn, track_id))
}

#[tauri::command]
pub fn bookmark_add(
    state: tauri::State<'_, AppState>,
    track_id: i64,
    position_ms: i64,
    label: Option<String>,
) -> AppResult<Bookmark> {
    state
        .db
        .write(|conn| repo_extras::add_bookmark(conn, track_id, position_ms, label.as_deref()))
}

#[tauri::command]
pub fn bookmark_remove(state: tauri::State<'_, AppState>, id: i64) -> AppResult<()> {
    state
        .db
        .write(|conn| repo_extras::remove_bookmark(conn, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    #[test]
    fn repeat_n_validation_accepts_range_and_null() {
        assert_eq!(validate_repeat_n(None).unwrap(), None);
        assert_eq!(validate_repeat_n(Some(1)).unwrap(), Some(1));
        assert_eq!(validate_repeat_n(Some(99)).unwrap(), Some(99));
        for bad in [0, 100, 1_000] {
            let err = validate_repeat_n(Some(bad)).unwrap_err();
            assert_eq!(err.code(), ErrorCode::InvalidInput);
        }
    }

    #[test]
    fn bookmarks_roundtrip_through_repository() {
        use crate::db::repo_tracks;
        use crate::db::Db;
        use crate::state::RootKind;

        let db = Db::open_in_memory().unwrap();
        let root = db
            .write(|c| repo_tracks::add_root(c, "C:/Music", RootKind::Local))
            .unwrap();
        let track = db
            .write(|c| {
                repo_tracks::upsert_track(
                    c,
                    &repo_tracks::TrackUpsert {
                        root_id: root.id,
                        path: "C:/Music/a.mp3".to_string(),
                        size: 1,
                        mtime: 1,
                        ctime: None,
                        title: Some("a".to_string()),
                        artist: None,
                        album: None,
                        album_artist: None,
                        track_no: None,
                        disc_no: None,
                        year: None,
                        genre: None,
                        duration_ms: Some(100_000),
                        sample_rate: None,
                        bitrate: None,
                        codec: None,
                        artwork_id: None,
                        replaygain_db: None,
                        waveform: None,
                    },
                )
            })
            .unwrap();
        assert!(db
            .read(|c| repo_extras::list_bookmarks(c, track))
            .unwrap()
            .is_empty());
        let b = db
            .write(|c| repo_extras::add_bookmark(c, track, 42_000, Some("  Solo  ")))
            .unwrap();
        assert_eq!(b.label.as_deref(), Some("Solo"));
        assert_eq!(
            db.read(|c| repo_extras::list_bookmarks(c, track))
                .unwrap()
                .len(),
            1
        );
        db.write(|c| repo_extras::remove_bookmark(c, b.id)).unwrap();
        assert!(db
            .read(|c| repo_extras::list_bookmarks(c, track))
            .unwrap()
            .is_empty());
    }
}
