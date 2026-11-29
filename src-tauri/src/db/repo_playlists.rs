//! Repositorio para la gestión de listas de reproducción en SQLite.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension};

use crate::db::repo_tracks;
use crate::error::{AppError, AppResult};
use crate::state::{Playlist, SmartPlaylistRules};

fn now_timestamp() -> AppResult<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|e| AppError::Internal(format!("System time before UNIX EPOCH: {e}")))
}

fn compute_playlist_track_count(
    conn: &Connection,
    rules_json: Option<&str>,
    db_track_count: i64,
) -> i64 {
    if let Some(rj) = rules_json {
        if let Ok(rules) = serde_json::from_str::<SmartPlaylistRules>(rj) {
            return repo_tracks::count_smart_playlist_tracks(conn, &rules).unwrap_or(0);
        }
    }
    db_track_count
}

/// Lista todas las listas de reproducción ordenadas por `position ASC`.
pub fn list_playlists(conn: &Connection) -> AppResult<Vec<Playlist>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT
            p.id,
            p.name,
            p.rules_json,
            p.created_at,
            p.position,
            COUNT(pt.track_id) AS track_count,
            p.folder_name
        FROM playlist p
        LEFT JOIN playlist_track pt ON pt.playlist_id = p.id
        GROUP BY p.id
        ORDER BY p.position ASC, p.id ASC;
        "#,
    )?;

    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, Option<String>>(6)?,
        ))
    })?;

    let mut playlists = Vec::new();
    for row in rows {
        let (id, name, rules_json, created_at, position, raw_count, folder_name) = row?;
        let track_count = compute_playlist_track_count(conn, rules_json.as_deref(), raw_count);

        playlists.push(Playlist {
            id,
            name,
            rules_json,
            created_at,
            position,
            track_count,
            folder_name,
        });
    }
    Ok(playlists)
}

/// Obtiene el detalle de una lista de reproducción por su identificador.
pub fn get_playlist(conn: &Connection, id: i64) -> AppResult<Playlist> {
    let playlist = conn.query_row(
        r#"
        SELECT
            p.id,
            p.name,
            p.rules_json,
            p.created_at,
            p.position,
            COUNT(pt.track_id) AS track_count,
            p.folder_name
        FROM playlist p
        LEFT JOIN playlist_track pt ON pt.playlist_id = p.id
        WHERE p.id = ?1
        GROUP BY p.id;
        "#,
        [id],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        },
    );

    match playlist {
        Ok((id, name, rules_json, created_at, position, raw_count, folder_name)) => {
            let track_count = compute_playlist_track_count(conn, rules_json.as_deref(), raw_count);
            Ok(Playlist {
                id,
                name,
                rules_json,
                created_at,
                position,
                track_count,
                folder_name,
            })
        }
        Err(rusqlite::Error::QueryReturnedNoRows) => Err(AppError::NotFound(format!(
            "Playlist with id {id} not found"
        ))),
        Err(e) => Err(AppError::Db(e.to_string())),
    }
}

/// Crea una nueva lista de reproducción con posición calculada al final.
pub fn create_playlist(
    conn: &Connection,
    name: &str,
    rules_json: Option<&str>,
) -> AppResult<Playlist> {
    let max_pos: Option<f64> =
        conn.query_row("SELECT MAX(position) FROM playlist;", [], |r| r.get(0))?;
    let position = max_pos.map_or(1.0, |p| p + 1.0);
    let now = now_timestamp()?;

    let id: i64 = conn.query_row(
        r#"
        INSERT INTO playlist (name, rules_json, created_at, position)
        VALUES (?1, ?2, ?3, ?4)
        RETURNING id;
        "#,
        rusqlite::params![name, rules_json, now, position],
        |r| r.get(0),
    )?;

    Ok(Playlist {
        id,
        name: name.to_string(),
        rules_json: rules_json.map(String::from),
        created_at: now,
        position,
        track_count: 0,
        folder_name: None,
    })
}

/// Crea una nueva Smart Playlist con reglas serializadas y carpeta opcional.
pub fn create_smart_playlist(
    conn: &Connection,
    name: &str,
    rules: &SmartPlaylistRules,
    folder_name: Option<&str>,
) -> AppResult<Playlist> {
    let rules_json = serde_json::to_string(rules)
        .map_err(|e| AppError::Internal(format!("Failed to serialize rules: {e}")))?;

    let max_pos: Option<f64> =
        conn.query_row("SELECT MAX(position) FROM playlist;", [], |r| r.get(0))?;
    let position = max_pos.map_or(1.0, |p| p + 1.0);
    let now = now_timestamp()?;

    let id: i64 = conn.query_row(
        r#"
        INSERT INTO playlist (name, rules_json, created_at, position, folder_name)
        VALUES (?1, ?2, ?3, ?4, ?5)
        RETURNING id;
        "#,
        rusqlite::params![name, rules_json, now, position, folder_name],
        |r| r.get(0),
    )?;

    let track_count = repo_tracks::count_smart_playlist_tracks(conn, rules)?;

    Ok(Playlist {
        id,
        name: name.to_string(),
        rules_json: Some(rules_json),
        created_at: now,
        position,
        track_count,
        folder_name: folder_name.map(String::from),
    })
}

/// Actualiza el nombre, reglas y carpeta de una Smart Playlist existente.
pub fn update_smart_playlist(
    conn: &Connection,
    id: i64,
    name: &str,
    rules: &SmartPlaylistRules,
    folder_name: Option<&str>,
) -> AppResult<Playlist> {
    let rules_json = serde_json::to_string(rules)
        .map_err(|e| AppError::Internal(format!("Failed to serialize rules: {e}")))?;

    let rows = conn.execute(
        "UPDATE playlist SET name = ?1, rules_json = ?2, folder_name = ?3 WHERE id = ?4;",
        rusqlite::params![name, rules_json, folder_name, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Playlist with id {id} not found"
        )));
    }
    get_playlist(conn, id)
}

/// Asigna o elimina la carpeta asociada a una lista de reproducción.
pub fn set_playlist_folder(
    conn: &Connection,
    id: i64,
    folder_name: Option<&str>,
) -> AppResult<Playlist> {
    let rows = conn.execute(
        "UPDATE playlist SET folder_name = ?1 WHERE id = ?2;",
        rusqlite::params![folder_name, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Playlist with id {id} not found"
        )));
    }
    get_playlist(conn, id)
}

/// Renombra una lista de reproducción existente.
pub fn rename_playlist(conn: &Connection, id: i64, name: &str) -> AppResult<Playlist> {
    let rows = conn.execute(
        "UPDATE playlist SET name = ?1 WHERE id = ?2;",
        rusqlite::params![name, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Playlist with id {id} not found"
        )));
    }
    get_playlist(conn, id)
}

/// Elimina una lista de reproducción (la eliminación de tracks asociados se realiza por CASCADE).
pub fn delete_playlist(conn: &Connection, id: i64) -> AppResult<()> {
    let rows = conn.execute("DELETE FROM playlist WHERE id = ?1;", [id])?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Playlist with id {id} not found"
        )));
    }
    Ok(())
}

/// Modifica la posición relativa de una lista de reproducción en la lista global.
pub fn move_playlist(conn: &Connection, id: i64, new_position: f64) -> AppResult<()> {
    let rows = conn.execute(
        "UPDATE playlist SET position = ?1 WHERE id = ?2;",
        rusqlite::params![new_position, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Playlist with id {id} not found"
        )));
    }
    Ok(())
}

/// Añade pistas al final de la lista de reproducción respetando el orden secuencial.
pub fn add_tracks_to_playlist(
    conn: &Connection,
    playlist_id: i64,
    track_ids: &[i64],
) -> AppResult<()> {
    let _ = get_playlist(conn, playlist_id)?;

    let mut max_pos: f64 = conn.query_row(
        "SELECT COALESCE(MAX(position), 0.0) FROM playlist_track WHERE playlist_id = ?1;",
        [playlist_id],
        |r| r.get(0),
    )?;

    let mut stmt = conn.prepare(
        r#"
        INSERT INTO playlist_track (playlist_id, track_id, position)
        VALUES (?1, ?2, ?3)
        ON CONFLICT(playlist_id, track_id) DO UPDATE SET position = excluded.position;
        "#,
    )?;

    for &track_id in track_ids {
        max_pos += 1.0;
        stmt.execute(rusqlite::params![playlist_id, track_id, max_pos])?;
    }

    Ok(())
}

/// Elimina pistas de una lista de reproducción.
pub fn remove_tracks_from_playlist(
    conn: &Connection,
    playlist_id: i64,
    track_ids: &[i64],
) -> AppResult<()> {
    let _ = get_playlist(conn, playlist_id)?;

    let mut stmt =
        conn.prepare("DELETE FROM playlist_track WHERE playlist_id = ?1 AND track_id = ?2;")?;

    for &track_id in track_ids {
        stmt.execute(rusqlite::params![playlist_id, track_id])?;
    }

    Ok(())
}

/// Asigna una posición explícita a una pista dentro de una lista de reproducción.
pub fn move_playlist_track(
    conn: &Connection,
    playlist_id: i64,
    track_id: i64,
    new_position: f64,
) -> AppResult<()> {
    let rows = conn.execute(
        "UPDATE playlist_track SET position = ?1 WHERE playlist_id = ?2 AND track_id = ?3;",
        rusqlite::params![new_position, playlist_id, track_id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Track {track_id} not found in playlist {playlist_id}"
        )));
    }
    Ok(())
}

/// Inserta o reubica una pista entre dos posiciones conocidas usando indexación fraccionaria.
pub fn reorder_track_between(
    conn: &Connection,
    playlist_id: i64,
    track_id: i64,
    prev_pos: Option<f64>,
    next_pos: Option<f64>,
) -> AppResult<f64> {
    let new_pos = match (prev_pos, next_pos) {
        (Some(p), Some(n)) => (p + n) / 2.0,
        (Some(p), None) => p + 1.0,
        (None, Some(n)) => n / 2.0,
        (None, None) => 1.0,
    };
    move_playlist_track(conn, playlist_id, track_id, new_pos)?;
    Ok(new_pos)
}

/// Rebalancea todas las posiciones de las pistas en la playlist para restablecer valores enteros 1.0, 2.0, ...
pub fn rebalance_playlist_tracks(conn: &Connection, playlist_id: i64) -> AppResult<()> {
    let mut stmt = conn.prepare(
        "SELECT track_id FROM playlist_track WHERE playlist_id = ?1 ORDER BY position ASC, track_id ASC;",
    )?;
    let track_ids: Vec<i64> = stmt
        .query_map([playlist_id], |r| r.get(0))?
        .collect::<Result<Vec<_>, _>>()?;

    let mut update_stmt = conn.prepare(
        "UPDATE playlist_track SET position = ?1 WHERE playlist_id = ?2 AND track_id = ?3;",
    )?;

    for (idx, track_id) in track_ids.iter().enumerate() {
        let pos = (idx + 1) as f64;
        update_stmt.execute(rusqlite::params![pos, playlist_id, track_id])?;
    }

    Ok(())
}

struct M3u8Track {
    title: Option<String>,
    artist: Option<String>,
    duration_ms: Option<i64>,
    path: String,
}

/// Exporta una playlist (manual o smart) en formato UTF-8 M3U8 extendido (#EXTM3U).
pub fn export_playlist_m3u8(conn: &Connection, id: i64, target_path: &Path) -> AppResult<String> {
    let playlist = get_playlist(conn, id)?;

    if let Some(parent) = target_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let tracks: Vec<M3u8Track> = if let Some(ref rj) = playlist.rules_json {
        let rules: SmartPlaylistRules = serde_json::from_str(rj)
            .map_err(|e| AppError::Internal(format!("Invalid smart playlist rules: {e}")))?;
        let sp_tracks = repo_tracks::evaluate_smart_playlist_tracks(conn, &rules)?;
        sp_tracks
            .into_iter()
            .map(|t| M3u8Track {
                title: t.title,
                artist: t.artist,
                duration_ms: t.duration_ms,
                path: t.path,
            })
            .collect()
    } else {
        let mut stmt = conn.prepare(
            r#"
            SELECT t.title, t.artist, t.duration_ms, t.path
            FROM playlist_track pt
            JOIN track t ON pt.track_id = t.id
            WHERE pt.playlist_id = ?1
            ORDER BY pt.position ASC, t.id ASC;
            "#,
        )?;
        let rows = stmt.query_map([id], |r| {
            Ok(M3u8Track {
                title: r.get(0)?,
                artist: r.get(1)?,
                duration_ms: r.get(2)?,
                path: r.get(3)?,
            })
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        items
    };

    let mut content = format!("#EXTM3U\n#PLAYLIST:{}\n", playlist.name);
    for t in tracks {
        let secs = t.duration_ms.unwrap_or(0) / 1000;
        let artist_str = t.artist.as_deref().unwrap_or("Unknown Artist");
        let title_str = t.title.as_deref().unwrap_or("Unknown Title");
        content.push_str(&format!("#EXTINF:{secs},{artist_str} - {title_str}\n"));
        content.push_str(&format!("{}\n", t.path));
    }

    std::fs::write(target_path, content)?;
    Ok(target_path.to_string_lossy().to_string())
}

/// Importa una lista de reproducción desde un archivo .m3u / .m3u8 emparejando rutas existentes.
pub fn import_playlist_m3u8(
    conn: &Connection,
    source_path: &Path,
    custom_name: Option<&str>,
) -> AppResult<Playlist> {
    let content = std::fs::read_to_string(source_path)?;
    let mut extracted_name = None;
    let mut candidate_paths = Vec::new();

    let parent_dir = source_path.parent().unwrap_or_else(|| Path::new(""));

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            if custom_name.is_none() && trimmed.starts_with("#PLAYLIST:") {
                let name = trimmed["#PLAYLIST:".len()..].trim();
                if !name.is_empty() {
                    extracted_name = Some(name.to_string());
                }
            }
            continue;
        }

        let p = Path::new(trimmed);
        let resolved = if p.is_absolute() {
            p.to_path_buf()
        } else {
            parent_dir.join(p)
        };
        candidate_paths.push(resolved.to_string_lossy().to_string());
    }

    let mut find_stmt = conn.prepare(
        "SELECT id FROM track WHERE path = ?1 OR path = ?2 OR REPLACE(path, '\\', '/') = ?3 LIMIT 1;",
    )?;

    let mut matched_ids = Vec::new();
    for cpath in candidate_paths {
        let norm = cpath.replace('\\', "/");
        let win = cpath.replace('/', "\\");
        let tid_opt: Option<i64> = find_stmt
            .query_row(rusqlite::params![cpath, win, norm], |r| r.get(0))
            .optional()?;
        if let Some(tid) = tid_opt {
            matched_ids.push(tid);
        }
    }

    let name = if let Some(n) = custom_name {
        n.to_string()
    } else if let Some(n) = extracted_name {
        n
    } else {
        source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported Playlist")
            .to_string()
    };

    let pl = create_playlist(conn, &name, None)?;
    if !matched_ids.is_empty() {
        add_tracks_to_playlist(conn, pl.id, &matched_ids)?;
    }
    get_playlist(conn, pl.id)
}
