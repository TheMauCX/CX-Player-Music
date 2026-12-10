//! Integración con el sistema operativo (bandeja, SMTC, instancia única, drag-and-drop).

pub mod light_tray;
pub mod media_controls;
pub mod taskbar;
pub mod tray;

use std::path::Path;
use tauri::{App, AppHandle, Emitter, Manager, Runtime};

use crate::error::AppError;

/// Inicializa todas las integraciones de sistema operativo (bandeja y SMTC).
pub fn init_os_integrations(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle();
    tray::setup_tray(handle)?;
    media_controls::setup_media_controls(handle)?;
    taskbar::setup(handle);
    Ok(())
}

/// Procesa las rutas pasadas a una segunda instancia o CLI arguments.
pub fn handle_cli_args<R: Runtime>(app: &AppHandle<R>, argv: &[String], cwd: &str) {
    if argv.len() <= 1 {
        return;
    }

    let _ = app.emit("os://cli-files", &argv[1..]);

    let state = app.state::<crate::state::AppState>();
    let mut audio_track_ids = Vec::new();

    for arg in &argv[1..] {
        if arg.starts_with('-') {
            continue;
        }

        let p = Path::new(arg);
        let resolved = if p.is_absolute() {
            p.to_path_buf()
        } else {
            Path::new(cwd).join(p)
        };

        if !resolved.exists() {
            continue;
        }

        if resolved.is_dir() {
            let norm = crate::library::scanner::normalize_path(&resolved);
            let existing_root_id: Option<i64> = state
                .db
                .read(|conn| {
                    conn.query_row("SELECT id FROM roots WHERE path = ?1", [&norm], |r| {
                        r.get(0)
                    })
                    .map_err(AppError::from)
                })
                .ok();

            if let Some(root_id) = existing_root_id {
                let _ = crate::commands::library_rescan(app.clone(), state.clone(), Some(root_id));
            } else {
                let _ = crate::commands::library_add_root(
                    app.clone(),
                    state.clone(),
                    norm,
                    crate::state::RootKind::Local,
                );
            }
        } else if resolved.is_file() && crate::library::tags::is_supported_audio(&resolved) {
            let norm = crate::library::scanner::normalize_path(&resolved);
            let existing_id: Option<i64> = state
                .db
                .read(|conn| {
                    conn.query_row("SELECT id FROM tracks WHERE path = ?1", [&norm], |r| {
                        r.get(0)
                    })
                    .map_err(AppError::from)
                })
                .ok();

            let track_id = if let Some(id) = existing_id {
                Some(id)
            } else {
                let parent = resolved.parent().unwrap_or(&resolved);
                let parent_norm = crate::library::scanner::normalize_path(parent);
                let root_id: Option<i64> = state
                    .db
                    .read(|conn| {
                        conn.query_row(
                            "SELECT id FROM roots WHERE path = ?1",
                            [&parent_norm],
                            |r| r.get(0),
                        )
                        .map_err(AppError::from)
                    })
                    .ok()
                    .or_else(|| {
                        state
                            .db
                            .write(|conn| {
                                crate::db::repo_tracks::add_root(
                                    conn,
                                    &parent_norm,
                                    crate::state::RootKind::Local,
                                )
                            })
                            .map(|r| r.id)
                            .ok()
                    });

                if let Some(root_id) = root_id {
                    let meta = std::fs::metadata(&resolved).ok();
                    let size = meta.as_ref().map(|m| m.len() as i64).unwrap_or(0);
                    let mtime = meta
                        .as_ref()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    let ctime = meta.as_ref().and_then(crate::library::scanner::file_ctime);
                    let parsed_tags = crate::library::tags::read_audio_metadata(&resolved).ok();

                    let (
                        title,
                        artist,
                        album,
                        album_artist,
                        track_no,
                        disc_no,
                        year,
                        genre,
                        duration_ms,
                        sample_rate,
                        bitrate,
                        codec,
                    ) = match parsed_tags {
                        Some(t) => (
                            t.title,
                            t.artist,
                            t.album,
                            t.album_artist,
                            t.track_no,
                            t.disc_no,
                            t.year,
                            t.genre,
                            t.duration_ms,
                            t.sample_rate,
                            t.bitrate,
                            t.codec,
                        ),
                        None => {
                            let file_stem = resolved
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .map(|s| s.to_string());
                            (
                                file_stem, None, None, None, None, None, None, None, None, None,
                                None, None,
                            )
                        }
                    };

                    let track_upsert = crate::db::repo_tracks::TrackUpsert {
                        root_id,
                        path: norm,
                        size,
                        mtime,
                        ctime,
                        title,
                        artist,
                        album,
                        album_artist,
                        track_no,
                        disc_no,
                        year,
                        genre,
                        duration_ms,
                        sample_rate,
                        bitrate,
                        codec,
                        artwork_id: None,
                        replaygain_db: None,
                        waveform: None,
                    };

                    state
                        .db
                        .write(|conn| crate::db::repo_tracks::upsert_track(conn, &track_upsert))
                        .ok()
                } else {
                    None
                }
            };

            if let Some(id) = track_id {
                audio_track_ids.push(id);
            }
        }
    }

    if !audio_track_ids.is_empty() {
        let is_playing = *state.status.lock().unwrap() == crate::state::PlayerStatus::Playing;
        if is_playing {
            let _ = crate::commands::queue_add(
                app.clone(),
                state.clone(),
                audio_track_ids,
                crate::state::QueueAddMode::End,
            );
        } else {
            let _ =
                crate::commands::player_play_tracks(app.clone(), state.clone(), audio_track_ids, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_audio_file() {
        assert!(crate::library::tags::is_supported_audio(Path::new(
            "song.mp3"
        )));
        assert!(crate::library::tags::is_supported_audio(Path::new(
            "song.flac"
        )));
        assert!(crate::library::tags::is_supported_audio(Path::new(
            "song.ogg"
        )));
        assert!(crate::library::tags::is_supported_audio(Path::new(
            "song.opus"
        )));
        assert!(crate::library::tags::is_supported_audio(Path::new(
            "SONG.OPUS"
        )));
        assert!(crate::library::tags::is_supported_audio(Path::new(
            "song.wav"
        )));
        assert!(crate::library::tags::is_supported_audio(Path::new(
            "song.m4a"
        )));
        assert!(!crate::library::tags::is_supported_audio(Path::new(
            "image.png"
        )));
        assert!(!crate::library::tags::is_supported_audio(Path::new(
            "doc.pdf"
        )));
        assert!(!crate::library::tags::is_supported_audio(Path::new(
            "no_ext"
        )));
    }
}
