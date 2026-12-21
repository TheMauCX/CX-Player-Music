//! Integración con el sistema operativo (bandeja, SMTC, instancia única, drag-and-drop).

pub mod light_tray;
pub mod media_controls;
pub mod taskbar;
pub mod tray;

use rusqlite::Connection;
use std::path::{Path, PathBuf};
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

/// Resuelve las rutas existentes pasadas por CLI (ignorando `argv[0]` y flags `-*`).
pub fn collect_cli_paths(argv: &[String], cwd: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for arg in argv.iter().skip(1) {
        if arg.is_empty() || arg.starts_with('-') {
            continue;
        }
        let p = Path::new(arg);
        let resolved = if p.is_absolute() || cwd.is_empty() {
            p.to_path_buf()
        } else {
            Path::new(cwd).join(p)
        };
        if resolved.exists() {
            out.push(std::fs::canonicalize(&resolved).unwrap_or(resolved));
        }
    }
    out
}

/// Indica si los argumentos CLI incluyen al menos un archivo de audio soportado.
pub fn has_cli_audio_files(argv: &[String], cwd: &str) -> bool {
    collect_cli_paths(argv, cwd)
        .iter()
        .any(|p| p.is_file() && crate::library::tags::is_supported_audio(p))
}

/// Busca una raíz existente igual o padre de `dir_norm`; devuelve la coincidencia más específica.
fn find_matching_root_id(conn: &Connection, dir_norm: &str) -> Option<i64> {
    let target = crate::library::scanner::fold_case(dir_norm);
    let target_trimmed = target.trim_end_matches('/');
    let mut stmt = conn.prepare("SELECT id, path FROM root;").ok()?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .ok()?;

    let mut best: Option<(usize, i64)> = None;
    for row in rows.flatten() {
        let (id, root_path) = row;
        let root_fold = crate::library::scanner::fold_case(&root_path);
        let root_trimmed = root_fold.trim_end_matches('/');
        let matches = target_trimmed == root_trimmed
            || target_trimmed
                .strip_prefix(root_trimmed)
                .is_some_and(|rest| rest.starts_with('/'));
        if matches && best.is_none_or(|(len, _)| root_trimmed.len() > len) {
            best = Some((root_trimmed.len(), id));
        }
    }
    best.map(|(_, id)| id)
}

/// Busca una pista existente por ruta normalizada (insensible a mayúsculas en Windows).
fn find_existing_track_id(conn: &Connection, norm_path: &str) -> Option<i64> {
    let exact: Option<i64> = conn
        .query_row("SELECT id FROM track WHERE path = ?1", [norm_path], |r| {
            r.get(0)
        })
        .ok();
    if exact.is_some() {
        return exact;
    }
    #[cfg(windows)]
    {
        conn.query_row(
            "SELECT id FROM track WHERE LOWER(path) = LOWER(?1)",
            [norm_path],
            |r| r.get(0),
        )
        .ok()
    }
    #[cfg(not(windows))]
    None
}

/// Busca o indexa un único archivo de audio en SQLite sin escanear su carpeta completa.
fn upsert_single_audio_file(db: &crate::db::Db, cache_dir: &Path, resolved: &Path) -> Option<i64> {
    let norm = crate::library::scanner::normalize_path(resolved);
    let existing = db
        .read(|conn| {
            if let Some(id) = find_existing_track_id(conn, &norm) {
                let row: Option<(i64, i64, i32)> = conn
                    .query_row(
                        "SELECT size, mtime, missing FROM track WHERE id = ?1",
                        [id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .ok();
                return Ok(Some((id, row)));
            }
            Ok(None)
        })
        .ok()
        .flatten();

    let meta = std::fs::metadata(resolved).ok();
    let size = meta.as_ref().map(|m| m.len() as i64).unwrap_or(0);
    let mtime = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    // Vía rápida: si ya existe en la biblioteca sin cambios y no está marcada como perdida.
    if let Some((id, Some((prev_size, prev_mtime, missing)))) = existing {
        if missing == 0 && prev_size == size && prev_mtime == mtime {
            return Some(id);
        }
    }

    let parent = resolved.parent().unwrap_or(resolved);
    let parent_norm = crate::library::scanner::normalize_path(parent);
    let root_id: Option<i64> = db
        .read(|conn| Ok(find_matching_root_id(conn, &parent_norm)))
        .ok()
        .flatten()
        .or_else(|| {
            db.write(|conn| {
                crate::db::repo_tracks::add_root(conn, &parent_norm, crate::state::RootKind::Local)
            })
            .map(|r| r.id)
            .ok()
        });

    let root_id = root_id?;
    let ctime = meta.as_ref().and_then(crate::library::scanner::file_ctime);
    let parsed_tags = crate::library::tags::read_audio_metadata(resolved).ok();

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
        replaygain_db,
        artwork_id,
    ) = match parsed_tags {
        Some(t) => {
            let art_id = t.embedded_picture.as_deref().and_then(|bytes| {
                let processed =
                    crate::library::covers::process_cover_image(bytes, cache_dir).ok()?;
                db.write(|conn| {
                    crate::db::repo_tracks::upsert_artwork(
                        conn,
                        &processed.hash,
                        &processed.cache_path,
                        processed.dominant_color.as_deref(),
                    )
                })
                .ok()
            });
            (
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
                t.replaygain_db,
                art_id,
            )
        }
        None => {
            let file_stem = resolved
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string());
            (
                file_stem, None, None, None, None, None, None, None, None, None, None, None, None,
                None,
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
        artwork_id,
        replaygain_db,
        waveform: None,
    };

    db.write(|conn| crate::db::repo_tracks::upsert_track(conn, &track_upsert))
        .ok()
}

/// Procesa las rutas pasadas por CLI (arranque en frío o segunda instancia).
/// Devuelve `true` si inició la reproducción inmediata de al menos un archivo de audio.
pub fn handle_cli_args<R: Runtime>(app: &AppHandle<R>, argv: &[String], cwd: &str) -> bool {
    let paths = collect_cli_paths(argv, cwd);
    if paths.is_empty() {
        return false;
    }

    let state = app.state::<crate::state::AppState>();
    let mut audio_track_ids = Vec::new();
    let mut sibling_dirs: Vec<PathBuf> = Vec::new();

    for resolved in paths {
        if resolved.is_dir() {
            let norm = crate::library::scanner::normalize_path(&resolved);
            let existing_root_id: Option<i64> = state
                .db
                .read(|conn| {
                    conn.query_row("SELECT id FROM root WHERE path = ?1", [&norm], |r| r.get(0))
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
            if let Some(parent) = resolved.parent() {
                if !sibling_dirs.iter().any(|d| d == parent) {
                    sibling_dirs.push(parent.to_path_buf());
                }
            }
            if let Some(id) = upsert_single_audio_file(&state.db, &state.cache_dir, &resolved) {
                audio_track_ids.push(id);
            }
        }
    }

    let mut started_playback = false;
    if !audio_track_ids.is_empty() {
        started_playback =
            crate::commands::player_play_tracks(app.clone(), state.clone(), audio_track_ids, 0)
                .is_ok();
    }

    // Avisa al frontend para mostrar la carpeta del archivo abierto sin duplicar play.
    let _ = app.emit("os://cli-files", &argv[1..]);

    // Indexa en segundo plano los demás audios del mismo nivel de la carpeta (no recursivo)
    // para que la vista de carpeta muestre todos los archivos sin bloquear la reproducción.
    if !sibling_dirs.is_empty() {
        let app_bg = app.clone();
        let db = std::sync::Arc::clone(&state.db);
        let cache_dir = state.cache_dir.clone();
        let _ = std::thread::Builder::new()
            .name("cx-cli-siblings".into())
            .spawn(move || {
                const MAX_SIBLINGS_PER_DIR: usize = 500;
                let mut indexed_any = false;
                for dir in sibling_dirs {
                    let Ok(entries) = std::fs::read_dir(&dir) else {
                        continue;
                    };
                    let mut count = 0usize;
                    for entry in entries.flatten() {
                        if count >= MAX_SIBLINGS_PER_DIR {
                            break;
                        }
                        let path = entry.path();
                        if path.is_file() && crate::library::tags::is_supported_audio(&path) {
                            let canonical = std::fs::canonicalize(&path).unwrap_or(path);
                            if upsert_single_audio_file_if_new(&db, &cache_dir, &canonical) {
                                indexed_any = true;
                            }
                            count += 1;
                        }
                    }
                }
                if indexed_any {
                    let empty: &[String] = &[];
                    let _ = app_bg.emit("os://cli-files", empty);
                }
            });
    }
    started_playback
}

/// Indexa un archivo hermano solo si aún no está presente (o cambió) en SQLite.
/// Devuelve `true` si insertó o actualizó una fila.
fn upsert_single_audio_file_if_new(db: &crate::db::Db, cache_dir: &Path, resolved: &Path) -> bool {
    let norm = crate::library::scanner::normalize_path(resolved);
    let meta = std::fs::metadata(resolved).ok();
    let size = meta.as_ref().map(|m| m.len() as i64).unwrap_or(0);
    let mtime = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let unchanged = db
        .read(|conn| {
            if let Some(id) = find_existing_track_id(conn, &norm) {
                let row: Option<(i64, i64, i32)> = conn
                    .query_row(
                        "SELECT size, mtime, missing FROM track WHERE id = ?1",
                        [id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .ok();
                if let Some((prev_size, prev_mtime, missing)) = row {
                    return Ok(missing == 0 && prev_size == size && prev_mtime == mtime);
                }
            }
            Ok(false)
        })
        .unwrap_or(false);

    if unchanged {
        return false;
    }
    upsert_single_audio_file(db, cache_dir, resolved).is_some()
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

    #[test]
    fn test_collect_cli_paths_skips_flags_and_missing() {
        let dir = std::env::temp_dir().join(format!("cx_os_cli_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("track.mp3");
        std::fs::write(&file, b"fake").unwrap();

        let argv = vec![
            "cx-player.exe".to_string(),
            "--cx-toggle".to_string(),
            "nonexistent.mp3".to_string(),
            file.file_name().unwrap().to_string_lossy().into_owned(),
        ];
        let cwd = dir.to_string_lossy().into_owned();
        let paths = collect_cli_paths(&argv, &cwd);
        assert_eq!(paths.len(), 1);
        assert!(has_cli_audio_files(&argv, &cwd));

        let flags_only = vec!["cx-player.exe".to_string(), "--cx-toggle".to_string()];
        assert!(!has_cli_audio_files(&flags_only, &cwd));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_find_matching_root_id_prefers_longest_parent() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE root (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, added_at INTEGER NOT NULL);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO root (id, path, kind, added_at) VALUES (1, 'C:/Music', 'local', 0);",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO root (id, path, kind, added_at) VALUES (2, 'C:/Music/Rock', 'local', 0);",
            [],
        )
        .unwrap();

        assert_eq!(find_matching_root_id(&conn, "C:/Music/Rock/Album"), Some(2));
        assert_eq!(find_matching_root_id(&conn, "C:/Music/Jazz"), Some(1));
        assert_eq!(find_matching_root_id(&conn, "C:/MusicExtra/Song"), None);
        assert_eq!(find_matching_root_id(&conn, "D:/Downloads"), None);
    }

    #[test]
    fn test_find_existing_track_id_uses_singular_track_table() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE track (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO track (id, path) VALUES (42, 'C:/Music/song.mp3');",
            [],
        )
        .unwrap();

        assert_eq!(find_existing_track_id(&conn, "C:/Music/song.mp3"), Some(42));
        if cfg!(windows) {
            assert_eq!(find_existing_track_id(&conn, "c:/music/SONG.MP3"), Some(42));
        }
        assert_eq!(find_existing_track_id(&conn, "C:/Music/other.mp3"), None);
    }
}
