//! Repositorio para la gestión de pistas, raíces de biblioteca y pares clave-valor en SQLite.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension};

use crate::error::{AppError, AppResult};
use crate::state::{
    AlbumSummary, ArtistSummary, DateField, FolderNode, Root, RootKind, Settings,
    SmartPlaylistRules, SmartRule, SmartRuleField, SmartRuleOp, SortDir, SortKey, TrackDetail,
    TrackLink, TrackPatch, TrackRow, TracksQueryParams, TracksQueryResult,
};

fn now_timestamp() -> AppResult<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|e| AppError::Internal(format!("System time before UNIX EPOCH: {e}")))
}

fn parse_root_kind(s: &str) -> AppResult<RootKind> {
    match s {
        "local" => Ok(RootKind::Local),
        "drive" => Ok(RootKind::Drive),
        other => Err(AppError::Db(format!(
            "Invalid root kind in database: {other}"
        ))),
    }
}

const fn root_kind_to_str(kind: RootKind) -> &'static str {
    match kind {
        RootKind::Local => "local",
        RootKind::Drive => "drive",
    }
}

// ---------------------------------------------------------------------------
// Raíces de biblioteca (roots)
// ---------------------------------------------------------------------------

/// Añade una nueva raíz de biblioteca.
pub fn add_root(conn: &Connection, path: &str, kind: RootKind) -> AppResult<Root> {
    let now = now_timestamp()?;
    let kind_str = root_kind_to_str(kind);

    let id: i64 = conn.query_row(
        "INSERT INTO root (path, kind, added_at) VALUES (?1, ?2, ?3) RETURNING id;",
        rusqlite::params![path, kind_str, now],
        |r| r.get(0),
    )?;

    Ok(Root {
        id,
        path: path.to_string(),
        kind,
        added_at: now,
    })
}

/// Elimina una raíz por su ID (las pistas asociadas se eliminan en cascada).
pub fn remove_root(conn: &Connection, id: i64) -> AppResult<()> {
    let rows = conn.execute("DELETE FROM root WHERE id = ?1;", [id])?;
    if rows == 0 {
        return Err(AppError::NotFound(format!("Root with id {id} not found")));
    }
    Ok(())
}

/// Lista todas las raíces configuradas.
pub fn list_roots(conn: &Connection) -> AppResult<Vec<Root>> {
    let mut stmt = conn.prepare("SELECT id, path, kind, added_at FROM root ORDER BY id ASC;")?;
    let rows = stmt.query_map([], |r| {
        let kind_str: String = r.get(2)?;
        Ok((r.get(0)?, r.get(1)?, kind_str, r.get(3)?))
    })?;

    let mut roots = Vec::new();
    for row in rows {
        let (id, path, kind_str, added_at) = row?;
        let kind = parse_root_kind(&kind_str)?;
        roots.push(Root {
            id,
            path,
            kind,
            added_at,
        });
    }
    Ok(roots)
}

/// Obtiene una raíz por su ID.
pub fn get_root(conn: &Connection, id: i64) -> AppResult<Root> {
    let res = conn.query_row(
        "SELECT id, path, kind, added_at FROM root WHERE id = ?1;",
        [id],
        |r| {
            let kind_str: String = r.get(2)?;
            Ok((r.get(0)?, r.get(1)?, kind_str, r.get(3)?))
        },
    );

    match res {
        Ok((id, path, kind_str, added_at)) => {
            let kind = parse_root_kind(&kind_str)?;
            Ok(Root {
                id,
                path,
                kind,
                added_at,
            })
        }
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            Err(AppError::NotFound(format!("Root with id {id} not found")))
        }
        Err(e) => Err(AppError::Db(e.to_string())),
    }
}

// ---------------------------------------------------------------------------
// Almacén Clave-Valor (kv) y Ajustes
// ---------------------------------------------------------------------------

/// Obtiene un valor de la tabla `kv`.
pub fn kv_get(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    let res = conn.query_row("SELECT value FROM kv WHERE key = ?1;", [key], |r| r.get(0));
    match res {
        Ok(val) => Ok(Some(val)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(AppError::Db(e.to_string())),
    }
}

/// Inserta o actualiza un valor en la tabla `kv`.
pub fn kv_set(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        r#"
        INSERT INTO kv (key, value)
        VALUES (?1, ?2)
        ON CONFLICT(key) DO UPDATE SET value = excluded.value;
        "#,
        rusqlite::params![key, value],
    )?;
    Ok(())
}

/// Elimina una clave de la tabla `kv`.
pub fn kv_delete(conn: &Connection, key: &str) -> AppResult<()> {
    conn.execute("DELETE FROM kv WHERE key = ?1;", [key])?;
    Ok(())
}

/// Obtiene la configuración deserializada desde `kv` (clave 'settings').
pub fn get_settings(conn: &Connection) -> AppResult<Settings> {
    match kv_get(conn, "settings")? {
        Some(json_str) => match serde_json::from_str(&json_str) {
            Ok(s) => Ok(s),
            Err(_) => Ok(Settings::default()),
        },
        None => Ok(Settings::default()),
    }
}

/// Guarda la configuración serializada en `kv`.
pub fn set_settings(conn: &Connection, settings: &Settings) -> AppResult<()> {
    let json_str = serde_json::to_string(settings)
        .map_err(|e| AppError::Internal(format!("Failed to serialize settings: {e}")))?;
    kv_set(conn, "settings", &json_str)
}

// ---------------------------------------------------------------------------
// Arte y portadas
// ---------------------------------------------------------------------------

/// Inserta o actualiza una entrada en la tabla `artwork` devolviendo su ID.
pub fn upsert_artwork(
    conn: &Connection,
    hash: &str,
    cache_path: &str,
    dominant_color: Option<&str>,
) -> AppResult<i64> {
    let id: i64 = conn.query_row(
        r#"
        INSERT INTO artwork (hash, cache_path, dominant_color)
        VALUES (?1, ?2, ?3)
        ON CONFLICT(hash) DO UPDATE SET
            cache_path = excluded.cache_path,
            dominant_color = COALESCE(excluded.dominant_color, artwork.dominant_color)
        RETURNING id;
        "#,
        rusqlite::params![hash, cache_path, dominant_color],
        |r| r.get(0),
    )?;
    Ok(id)
}

// ---------------------------------------------------------------------------
// Pistas (tracks)
// ---------------------------------------------------------------------------

/// Datos requeridos para el upsert de una pista desde el escáner de biblioteca.
#[derive(Debug, Clone)]
pub struct TrackUpsert {
    pub root_id: i64,
    pub path: String,
    pub size: i64,
    pub mtime: i64,
    /// Fecha de creación del archivo (segundos Unix), si el sistema de archivos la informa.
    pub ctime: Option<i64>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<i32>,
    pub disc_no: Option<i32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub duration_ms: Option<i64>,
    pub sample_rate: Option<i32>,
    pub bitrate: Option<i32>,
    pub codec: Option<String>,
    pub artwork_id: Option<i64>,
    pub replaygain_db: Option<f64>,
    pub waveform: Option<Vec<u8>>,
}

/// Inserta o actualiza una pista indexada por su ruta (`path`).
pub fn upsert_track(conn: &Connection, track: &TrackUpsert) -> AppResult<i64> {
    let now = now_timestamp()?;
    let id: i64 = conn.query_row(
        r#"
        INSERT INTO track (
            root_id, path, size, mtime, title, artist, album, album_artist,
            track_no, disc_no, year, genre, duration_ms, sample_rate, bitrate,
            codec, artwork_id, replaygain_db, waveform, added_at, missing, ctime
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
            ?9, ?10, ?11, ?12, ?13, ?14, ?15,
            ?16, ?17, ?18, ?19, ?20, 0, ?21
        )
        ON CONFLICT(path) DO UPDATE SET
            root_id = excluded.root_id,
            size = excluded.size,
            mtime = excluded.mtime,
            title = excluded.title,
            artist = excluded.artist,
            album = excluded.album,
            album_artist = excluded.album_artist,
            track_no = excluded.track_no,
            disc_no = excluded.disc_no,
            year = excluded.year,
            genre = excluded.genre,
            duration_ms = excluded.duration_ms,
            sample_rate = excluded.sample_rate,
            bitrate = excluded.bitrate,
            codec = excluded.codec,
            artwork_id = COALESCE(excluded.artwork_id, track.artwork_id),
            replaygain_db = excluded.replaygain_db,
            waveform = COALESCE(excluded.waveform, track.waveform),
            ctime = COALESCE(excluded.ctime, track.ctime),
            missing = 0
        RETURNING id;
        "#,
        rusqlite::params![
            track.root_id,
            track.path,
            track.size,
            track.mtime,
            track.title,
            track.artist,
            track.album,
            track.album_artist,
            track.track_no,
            track.disc_no,
            track.year,
            track.genre,
            track.duration_ms,
            track.sample_rate,
            track.bitrate,
            track.codec,
            track.artwork_id,
            track.replaygain_db,
            track.waveform,
            now,
            track.ctime
        ],
        |r| r.get(0),
    )?;
    Ok(id)
}

/// Inserta o actualiza un lote de pistas en una única transacción de alto rendimiento.
pub fn upsert_tracks_batch(conn: &mut Connection, tracks: &[TrackUpsert]) -> AppResult<Vec<i64>> {
    let now = now_timestamp()?;
    let tx = conn.transaction()?;
    let mut ids = Vec::with_capacity(tracks.len());

    {
        let mut stmt = tx.prepare(
            r#"
            INSERT INTO track (
                root_id, path, size, mtime, title, artist, album, album_artist,
                track_no, disc_no, year, genre, duration_ms, sample_rate, bitrate,
                codec, artwork_id, replaygain_db, waveform, added_at, missing, ctime
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                ?16, ?17, ?18, ?19, ?20, 0, ?21
            )
            ON CONFLICT(path) DO UPDATE SET
                root_id = excluded.root_id,
                size = excluded.size,
                mtime = excluded.mtime,
                title = excluded.title,
                artist = excluded.artist,
                album = excluded.album,
                album_artist = excluded.album_artist,
                track_no = excluded.track_no,
                disc_no = excluded.disc_no,
                year = excluded.year,
                genre = excluded.genre,
                duration_ms = excluded.duration_ms,
                sample_rate = excluded.sample_rate,
                bitrate = excluded.bitrate,
                codec = excluded.codec,
                artwork_id = COALESCE(excluded.artwork_id, track.artwork_id),
                replaygain_db = excluded.replaygain_db,
                waveform = COALESCE(excluded.waveform, track.waveform),
                ctime = COALESCE(excluded.ctime, track.ctime),
                missing = 0
            RETURNING id;
            "#,
        )?;

        for track in tracks {
            let id: i64 = stmt.query_row(
                rusqlite::params![
                    track.root_id,
                    track.path,
                    track.size,
                    track.mtime,
                    track.title,
                    track.artist,
                    track.album,
                    track.album_artist,
                    track.track_no,
                    track.disc_no,
                    track.year,
                    track.genre,
                    track.duration_ms,
                    track.sample_rate,
                    track.bitrate,
                    track.codec,
                    track.artwork_id,
                    track.replaygain_db,
                    track.waveform,
                    now,
                    track.ctime
                ],
                |r| r.get(0),
            )?;
            ids.push(id);
        }
    }

    tx.commit()?;
    Ok(ids)
}

/// Marca una pista específica como ausente (`missing = true/false`).
pub fn set_track_missing(conn: &Connection, track_id: i64, missing: bool) -> AppResult<()> {
    let missing_int = if missing { 1 } else { 0 };
    let rows = conn.execute(
        "UPDATE track SET missing = ?1 WHERE id = ?2;",
        rusqlite::params![missing_int, track_id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Track with id {track_id} not found"
        )));
    }
    Ok(())
}

/// Marca todas las pistas pertenecientes a una raíz como ausentes o disponibles.
pub fn set_all_missing_for_root(
    conn: &Connection,
    root_id: i64,
    missing: bool,
) -> AppResult<usize> {
    let missing_int = if missing { 1 } else { 0 };
    let rows = conn.execute(
        "UPDATE track SET missing = ?1 WHERE root_id = ?2;",
        rusqlite::params![missing_int, root_id],
    )?;
    Ok(rows)
}

/// Marca como ausentes (`missing = 1`) las pistas de una raíz que no figuren en la lista de rutas encontradas.
pub fn mark_missing_except_paths(
    conn: &Connection,
    root_id: i64,
    found_paths: &[&str],
) -> AppResult<usize> {
    if found_paths.is_empty() {
        return set_all_missing_for_root(conn, root_id, true);
    }

    conn.execute(
        "CREATE TEMP TABLE IF NOT EXISTS _active_paths (p TEXT PRIMARY KEY);",
        [],
    )?;
    conn.execute("DELETE FROM _active_paths;", [])?;
    {
        let mut stmt = conn.prepare("INSERT OR IGNORE INTO _active_paths (p) VALUES (?1);")?;
        for p in found_paths {
            stmt.execute([p])?;
        }
    }

    let updated = conn.execute(
        r#"
        UPDATE track
        SET missing = 1
        WHERE root_id = ?1
          AND missing = 0
          AND path NOT IN (SELECT p FROM _active_paths);
        "#,
        [root_id],
    )?;
    conn.execute("DELETE FROM _active_paths;", [])?;
    Ok(updated)
}

// ---------------------------------------------------------------------------
// Vistas de Biblioteca: Álbumes, Artistas y Carpetas (Fase 2)
// ---------------------------------------------------------------------------

/// Obtiene el resumen de todos los álbumes de la biblioteca agrupando pistas disponibles (`missing = 0`).
pub fn list_albums(conn: &Connection) -> AppResult<Vec<AlbumSummary>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT
            COALESCE(NULLIF(TRIM(t.album), ''), 'Álbum desconocido') AS album_name,
            COALESCE(MAX(t.album_artist), MAX(t.artist)) AS album_artist,
            MAX(t.year) AS year,
            COUNT(t.id) AS track_count,
            COALESCE(SUM(t.duration_ms), 0) AS duration_ms,
            COALESCE(MAX(ca.cache_path), MAX(a.cache_path)) AS artwork_path,
            COALESCE(MAX(ca.dominant_color), MAX(a.dominant_color)) AS dominant_color
        FROM track t
        LEFT JOIN artwork a ON t.artwork_id = a.id
        LEFT JOIN album_cover ac
            ON ac.album = COALESCE(NULLIF(TRIM(t.album), ''), 'Álbum desconocido')
        LEFT JOIN artwork ca ON ac.artwork_id = ca.id
        WHERE t.missing = 0
        GROUP BY album_name
        ORDER BY album_name COLLATE NOCASE ASC;
        "#,
    )?;

    let rows = stmt.query_map([], |r| {
        Ok(AlbumSummary {
            album: r.get(0)?,
            album_artist: r.get(1)?,
            year: r.get(2)?,
            track_count: r.get(3)?,
            duration_ms: r.get(4)?,
            artwork_path: r.get(5)?,
            dominant_color: r.get(6)?,
        })
    })?;

    let mut list = Vec::new();
    for row in rows {
        list.push(row?);
    }
    Ok(list)
}

/// Asigna una portada propia a un álbum (no altera la portada de sus pistas).
pub fn set_album_cover(conn: &Connection, album: &str, artwork_id: i64) -> AppResult<()> {
    conn.execute(
        r#"
        INSERT INTO album_cover (album, artwork_id) VALUES (?1, ?2)
        ON CONFLICT(album) DO UPDATE SET artwork_id = excluded.artwork_id;
        "#,
        rusqlite::params![album, artwork_id],
    )?;
    Ok(())
}

/// Asigna una imagen propia a un artista (no altera la portada de sus pistas).
pub fn set_artist_cover(conn: &Connection, artist: &str, artwork_id: i64) -> AppResult<()> {
    conn.execute(
        r#"
        INSERT INTO artist_cover (artist, artwork_id) VALUES (?1, ?2)
        ON CONFLICT(artist) DO UPDATE SET artwork_id = excluded.artwork_id;
        "#,
        rusqlite::params![artist, artwork_id],
    )?;
    Ok(())
}

/// Obtiene el resumen de todos los artistas de la biblioteca agrupando pistas disponibles (`missing = 0`).
pub fn list_artists(conn: &Connection) -> AppResult<Vec<ArtistSummary>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT
            COALESCE(NULLIF(TRIM(t.artist), ''), 'Artista desconocido') AS artist_name,
            COUNT(DISTINCT COALESCE(NULLIF(TRIM(t.album), ''), 'Álbum desconocido')) AS album_count,
            COUNT(t.id) AS track_count,
            COALESCE(SUM(t.duration_ms), 0) AS duration_ms,
            MAX(ra.cache_path) AS artwork_path
        FROM track t
        LEFT JOIN artist_cover rc
            ON rc.artist = COALESCE(NULLIF(TRIM(t.artist), ''), 'Artista desconocido')
        LEFT JOIN artwork ra ON rc.artwork_id = ra.id
        WHERE t.missing = 0
        GROUP BY artist_name
        ORDER BY artist_name COLLATE NOCASE ASC;
        "#,
    )?;

    let rows = stmt.query_map([], |r| {
        Ok(ArtistSummary {
            artist: r.get(0)?,
            album_count: r.get(1)?,
            track_count: r.get(2)?,
            duration_ms: r.get(3)?,
            artwork_path: r.get(4)?,
        })
    })?;

    let mut list = Vec::new();
    for row in rows {
        list.push(row?);
    }
    Ok(list)
}

/// Obtiene los nodos de carpetas directas agrupando pistas disponibles (`missing = 0`).
pub fn list_folders(conn: &Connection) -> AppResult<Vec<FolderNode>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT t.path, ro.kind
        FROM track t
        JOIN root ro ON t.root_id = ro.id
        WHERE t.missing = 0;
        "#,
    )?;

    let rows = stmt.query_map([], |r| {
        let path: String = r.get(0)?;
        let kind_str: String = r.get(1)?;
        Ok((path, kind_str))
    })?;

    let mut counts: HashMap<(String, String, &'static str), i64> = HashMap::new();

    for row in rows {
        let (raw_path, kind_str) = row?;
        let root_kind = parse_root_kind(&kind_str)?;
        let kind_static = root_kind_to_str(root_kind);
        let norm = raw_path.replace('\\', "/");
        let parent = match norm.rfind('/') {
            Some(0) => "/",
            Some(idx) => &norm[..idx],
            None => "",
        };
        let name = match parent.rfind('/') {
            Some(idx) if idx + 1 < parent.len() => &parent[idx + 1..],
            _ => parent,
        };

        let key = (parent.to_string(), name.to_string(), kind_static);
        *counts.entry(key).or_insert(0) += 1;
    }

    let mut folders: Vec<FolderNode> = counts
        .into_iter()
        .map(|((path, name, kind_str), track_count)| {
            let root_kind = if kind_str == "drive" {
                RootKind::Drive
            } else {
                RootKind::Local
            };
            FolderNode {
                path,
                name,
                root_kind,
                track_count,
            }
        })
        .collect();

    folders.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(folders)
}

// ---------------------------------------------------------------------------
// Reglas y evaluación de Smart Playlists
// ---------------------------------------------------------------------------

/// Traduce una regla individual de Smart Playlist a fragmento SQL y parámetros.
pub fn build_smart_rule_sql(rule: &SmartRule) -> (String, Vec<Box<dyn rusqlite::types::ToSql>>) {
    let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    let val = rule.value.trim();

    let sql = match rule.field {
        SmartRuleField::Title => match rule.op {
            SmartRuleOp::Contains => {
                params.push(Box::new(format!("%{val}%")));
                "COALESCE(t.title, '') LIKE ?".to_string()
            }
            SmartRuleOp::Equals => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.title, '') = ? COLLATE NOCASE".to_string()
            }
            SmartRuleOp::Gte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.title, '') >= ? COLLATE NOCASE".to_string()
            }
            SmartRuleOp::Lte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.title, '') <= ? COLLATE NOCASE".to_string()
            }
        },
        SmartRuleField::Artist => match rule.op {
            SmartRuleOp::Contains => {
                params.push(Box::new(format!("%{val}%")));
                "COALESCE(t.artist, '') LIKE ?".to_string()
            }
            SmartRuleOp::Equals => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.artist, '') = ? COLLATE NOCASE".to_string()
            }
            SmartRuleOp::Gte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.artist, '') >= ? COLLATE NOCASE".to_string()
            }
            SmartRuleOp::Lte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.artist, '') <= ? COLLATE NOCASE".to_string()
            }
        },
        SmartRuleField::Album => match rule.op {
            SmartRuleOp::Contains => {
                params.push(Box::new(format!("%{val}%")));
                "COALESCE(t.album, '') LIKE ?".to_string()
            }
            SmartRuleOp::Equals => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.album, '') = ? COLLATE NOCASE".to_string()
            }
            SmartRuleOp::Gte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.album, '') >= ? COLLATE NOCASE".to_string()
            }
            SmartRuleOp::Lte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.album, '') <= ? COLLATE NOCASE".to_string()
            }
        },
        SmartRuleField::Genre => match rule.op {
            SmartRuleOp::Contains => {
                params.push(Box::new(format!("%{val}%")));
                "COALESCE(t.genre, '') LIKE ?".to_string()
            }
            SmartRuleOp::Equals => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.genre, '') = ? COLLATE NOCASE".to_string()
            }
            SmartRuleOp::Gte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.genre, '') >= ? COLLATE NOCASE".to_string()
            }
            SmartRuleOp::Lte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.genre, '') <= ? COLLATE NOCASE".to_string()
            }
        },
        SmartRuleField::Year => {
            let num = val.parse::<i64>().unwrap_or(0);
            match rule.op {
                SmartRuleOp::Contains => {
                    params.push(Box::new(format!("%{val}%")));
                    "CAST(COALESCE(t.year, 0) AS TEXT) LIKE ?".to_string()
                }
                SmartRuleOp::Equals => {
                    params.push(Box::new(num));
                    "t.year = ?".to_string()
                }
                SmartRuleOp::Gte => {
                    params.push(Box::new(num));
                    "t.year >= ?".to_string()
                }
                SmartRuleOp::Lte => {
                    params.push(Box::new(num));
                    "t.year <= ?".to_string()
                }
            }
        }
        SmartRuleField::PlayCount => {
            let num = val.parse::<i64>().unwrap_or(0);
            match rule.op {
                SmartRuleOp::Contains => {
                    params.push(Box::new(format!("%{val}%")));
                    "CAST(t.play_count AS TEXT) LIKE ?".to_string()
                }
                SmartRuleOp::Equals => {
                    params.push(Box::new(num));
                    "t.play_count = ?".to_string()
                }
                SmartRuleOp::Gte => {
                    params.push(Box::new(num));
                    "t.play_count >= ?".to_string()
                }
                SmartRuleOp::Lte => {
                    params.push(Box::new(num));
                    "t.play_count <= ?".to_string()
                }
            }
        }
        SmartRuleField::Favorite => {
            let is_fav = val.eq_ignore_ascii_case("true") || val == "1";
            let num: i64 = if is_fav { 1 } else { 0 };
            params.push(Box::new(num));
            "t.favorite = ?".to_string()
        }
        SmartRuleField::RootKind => {
            let kind = val.to_lowercase();
            match rule.op {
                SmartRuleOp::Contains => {
                    params.push(Box::new(format!("%{kind}%")));
                    "ro.kind LIKE ?".to_string()
                }
                SmartRuleOp::Equals => {
                    params.push(Box::new(kind));
                    "ro.kind = ?".to_string()
                }
                SmartRuleOp::Gte => {
                    params.push(Box::new(kind));
                    "ro.kind >= ?".to_string()
                }
                SmartRuleOp::Lte => {
                    params.push(Box::new(kind));
                    "ro.kind <= ?".to_string()
                }
            }
        }
        SmartRuleField::CustomTags => match rule.op {
            SmartRuleOp::Contains => {
                params.push(Box::new(format!("%{val}%")));
                "COALESCE(t.custom_tags, '') LIKE ?".to_string()
            }
            SmartRuleOp::Equals => {
                params.push(Box::new(format!("%\"{val}\"%")));
                params.push(Box::new(val.to_string()));
                "(COALESCE(t.custom_tags, '') LIKE ? OR COALESCE(t.custom_tags, '') = ?)"
                    .to_string()
            }
            SmartRuleOp::Gte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.custom_tags, '') >= ?".to_string()
            }
            SmartRuleOp::Lte => {
                params.push(Box::new(val.to_string()));
                "COALESCE(t.custom_tags, '') <= ?".to_string()
            }
        },
    };

    (sql, params)
}

/// Construye la cláusula WHERE combinada y lista de parámetros para un conjunto de reglas Smart Playlist.
pub fn build_smart_rules_where(
    rules: &SmartPlaylistRules,
) -> (String, Vec<Box<dyn rusqlite::types::ToSql>>) {
    if rules.rules.is_empty() {
        return ("(1 = 1)".to_string(), Vec::new());
    }

    let mut parts = Vec::new();
    let mut all_params = Vec::new();

    for rule in &rules.rules {
        let (sql, params) = build_smart_rule_sql(rule);
        parts.push(sql);
        all_params.extend(params);
    }

    let joiner = if rules.match_all { " AND " } else { " OR " };
    let combined = format!("({})", parts.join(joiner));
    (combined, all_params)
}

/// Evalúa dinámicamente las reglas de una Smart Playlist y devuelve las pistas coincidentes ordenadas por `added_at DESC`.
pub fn evaluate_smart_playlist_tracks(
    conn: &Connection,
    rules: &SmartPlaylistRules,
) -> AppResult<Vec<TrackRow>> {
    let (rules_where, params) = build_smart_rules_where(rules);
    let limit_clause = match rules.limit {
        Some(lim) if lim > 0 => format!("LIMIT {lim}"),
        _ => String::new(),
    };

    let sql = format!(
        r#"
        SELECT
            t.id,
            t.root_id,
            t.path,
            t.title,
            t.artist,
            t.album,
            t.album_artist,
            t.track_no,
            t.disc_no,
            t.year,
            t.genre,
            t.duration_ms,
            a.cache_path AS artwork_path,
            a.dominant_color AS dominant_color,
            t.favorite,
            t.play_count,
            t.last_played_at,
            t.added_at,
            t.missing,
            t.mtime,
            t.ctime
        FROM track t
        JOIN root ro ON t.root_id = ro.id
        LEFT JOIN artwork a ON t.artwork_id = a.id
        WHERE t.missing = 0 AND {rules_where}
        ORDER BY t.added_at DESC, t.id ASC
        {limit_clause};
        "#
    );

    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|b| b.as_ref()).collect();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(&param_refs), map_track_row)?;

    let mut tracks = Vec::new();
    for row in rows {
        tracks.push(row?);
    }
    Ok(tracks)
}

/// Cuenta el total de pistas que cumplen las reglas de una Smart Playlist respetando su límite si existe.
pub fn count_smart_playlist_tracks(
    conn: &Connection,
    rules: &SmartPlaylistRules,
) -> AppResult<i64> {
    let (rules_where, params) = build_smart_rules_where(rules);
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|b| b.as_ref()).collect();

    let sql = format!(
        r#"
        SELECT COUNT(*)
        FROM track t
        JOIN root ro ON t.root_id = ro.id
        WHERE t.missing = 0 AND {rules_where};
        "#
    );

    let count: i64 = conn.query_row(&sql, rusqlite::params_from_iter(&param_refs), |r| r.get(0))?;
    if let Some(lim) = rules.limit {
        if lim >= 0 {
            return Ok(count.min(lim));
        }
    }
    Ok(count)
}

// ---------------------------------------------------------------------------
// Búsqueda FTS5 y consulta tracks_query
// ---------------------------------------------------------------------------

/// Escapa los términos de búsqueda para FTS5 asegurando prefijos `*` por token alfanumérico.
pub fn escape_fts5_query(query: &str) -> Option<String> {
    let tokens: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{t}\"*"))
        .collect();

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

fn map_track_row(r: &rusqlite::Row) -> rusqlite::Result<TrackRow> {
    let favorite_int: i64 = r.get(14)?;
    let missing_int: i64 = r.get(18)?;
    Ok(TrackRow {
        id: r.get(0)?,
        root_id: r.get(1)?,
        path: r.get(2)?,
        title: r.get(3)?,
        artist: r.get(4)?,
        album: r.get(5)?,
        album_artist: r.get(6)?,
        track_no: r.get(7)?,
        disc_no: r.get(8)?,
        year: r.get(9)?,
        genre: r.get(10)?,
        duration_ms: r.get(11)?,
        artwork_path: r.get(12)?,
        dominant_color: r.get(13)?,
        favorite: favorite_int != 0,
        play_count: r.get(15)?,
        last_played_at: r.get(16)?,
        added_at: r.get(17)?,
        mtime: r.get(19)?,
        ctime: r.get(20)?,
        missing: missing_int != 0,
    })
}

/// Ejecuta la consulta filtrada, ordenada y paginada de la biblioteca de pistas.
pub fn tracks_query(conn: &Connection, params: &TracksQueryParams) -> AppResult<TracksQueryResult> {
    let limit = params.limit.max(0);
    let offset = params.offset.max(0);
    let fts_query = params.search.as_deref().and_then(escape_fts5_query);

    let mut where_clauses = Vec::new();
    let mut filter_params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

    let mut is_smart_playlist = false;
    let mut playlist_join = "";

    if let Some(pid) = params.playlist_id {
        let rules_json: Option<Option<String>> = conn
            .query_row(
                "SELECT rules_json FROM playlist WHERE id = ?1;",
                [pid],
                |r| r.get(0),
            )
            .optional()?;

        if let Some(Some(ref rj)) = rules_json {
            if let Ok(rules) = serde_json::from_str::<SmartPlaylistRules>(rj) {
                is_smart_playlist = true;
                let (sw, sp) = build_smart_rules_where(&rules);
                if let Some(lim) = rules.limit {
                    if lim > 0 {
                        let subquery = format!(
                            "t.id IN (SELECT t_sub.id FROM track t_sub JOIN root ro ON t_sub.root_id = ro.id WHERE t_sub.missing = 0 AND {sw} ORDER BY t_sub.added_at DESC, t_sub.id ASC LIMIT {lim})"
                        );
                        where_clauses.push(subquery);
                        filter_params.extend(sp);
                    } else {
                        where_clauses.push("1 = 0".to_string());
                    }
                } else {
                    let subquery = format!(
                        "t.id IN (SELECT t_sub.id FROM track t_sub JOIN root ro ON t_sub.root_id = ro.id WHERE t_sub.missing = 0 AND {sw})"
                    );
                    where_clauses.push(subquery);
                    filter_params.extend(sp);
                }
            }
        }

        if !is_smart_playlist {
            where_clauses.push("pt.playlist_id = ?".to_string());
            filter_params.push(Box::new(pid));
            playlist_join = "JOIN playlist_track pt ON pt.track_id = t.id";
        }
    }

    let fts_join = if let Some(ref fts) = fts_query {
        where_clauses.push("fts.track_fts MATCH ?".to_string());
        filter_params.push(Box::new(fts.clone()));
        "JOIN track_fts fts ON fts.rowid = t.id"
    } else {
        ""
    };

    if params.favorites_only == Some(true) {
        where_clauses.push("t.favorite = 1".to_string());
    }

    if let Some(ref alb) = params.album {
        where_clauses
            .push("COALESCE(NULLIF(TRIM(t.album), ''), 'Álbum desconocido') = ?".to_string());
        filter_params.push(Box::new(alb.clone()));
    }

    if let Some(ref art) = params.artist {
        where_clauses.push(
            "COALESCE(NULLIF(TRIM(t.artist), ''), 'Artista desconocido') = ? COLLATE NOCASE"
                .to_string(),
        );
        filter_params.push(Box::new(art.clone()));
    }

    if let Some(ref prefix) = params.folder_prefix {
        let norm = prefix.replace('\\', "/");
        let trimmed = norm.trim_end_matches('/');
        where_clauses.push(
            "(REPLACE(t.path, '\\', '/') = ? OR REPLACE(t.path, '\\', '/') LIKE ?)".to_string(),
        );
        filter_params.push(Box::new(trimmed.to_string()));
        filter_params.push(Box::new(format!("{trimmed}/%")));
    }

    if let Some(ref tag) = params.custom_tag {
        where_clauses.push(
            "(COALESCE(t.custom_tags, '') LIKE ? OR COALESCE(t.custom_tags, '') LIKE ?)"
                .to_string(),
        );
        filter_params.push(Box::new(format!("%\"{tag}\"%")));
        filter_params.push(Box::new(format!("%{tag}%")));
    }

    // Filtro por rango de fechas (límite inferior inclusivo, superior exclusivo).
    if params.date_from.is_some() || params.date_to.is_some() {
        let column = match params.date_field.unwrap_or(DateField::Mtime) {
            DateField::Mtime => "t.mtime",
            DateField::Ctime => "COALESCE(t.ctime, t.mtime)",
            DateField::AddedAt => "t.added_at",
        };
        if let Some(from) = params.date_from {
            where_clauses.push(format!("{column} >= ?"));
            filter_params.push(Box::new(from));
        }
        if let Some(to) = params.date_to {
            where_clauses.push(format!("{column} < ?"));
            filter_params.push(Box::new(to));
        }
    }

    let where_sql = if where_clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", where_clauses.join(" AND "))
    };

    let count_sql = format!("SELECT COUNT(*) FROM track t {playlist_join} {fts_join} {where_sql};");

    let param_refs: Vec<&dyn rusqlite::types::ToSql> =
        filter_params.iter().map(|b| b.as_ref()).collect();

    let total: i64 = conn.query_row(&count_sql, rusqlite::params_from_iter(&param_refs), |r| {
        r.get(0)
    })?;

    if total == 0 || limit == 0 {
        return Ok(TracksQueryResult {
            total,
            items: Vec::new(),
        });
    }

    let order_by = if let Some(sort_key) = params.sort {
        let dir_str = match params.dir.unwrap_or(SortDir::Asc) {
            SortDir::Asc => "ASC",
            SortDir::Desc => "DESC",
        };
        let col = match sort_key {
            SortKey::Title => "t.title COLLATE NOCASE",
            SortKey::Artist => "t.artist COLLATE NOCASE",
            SortKey::Album => "t.album COLLATE NOCASE",
            SortKey::DurationMs => "t.duration_ms",
            SortKey::AddedAt => "t.added_at",
            SortKey::PlayCount => "t.play_count",
            SortKey::Year => "t.year",
            SortKey::Mtime => "t.mtime",
            SortKey::Ctime => "COALESCE(t.ctime, t.mtime)",
        };
        format!("{col} {dir_str}, t.id ASC")
    } else if params.playlist_id.is_some() && !is_smart_playlist {
        "pt.position ASC, t.id ASC".to_string()
    } else {
        "t.added_at DESC, t.id ASC".to_string()
    };

    let items_sql = format!(
        r#"
        SELECT
            t.id,
            t.root_id,
            t.path,
            t.title,
            t.artist,
            t.album,
            t.album_artist,
            t.track_no,
            t.disc_no,
            t.year,
            t.genre,
            t.duration_ms,
            a.cache_path AS artwork_path,
            a.dominant_color AS dominant_color,
            t.favorite,
            t.play_count,
            t.last_played_at,
            t.added_at,
            t.missing,
            t.mtime,
            t.ctime
        FROM track t
        LEFT JOIN artwork a ON t.artwork_id = a.id
        {playlist_join}
        {fts_join}
        {where_sql}
        ORDER BY {order_by}
        LIMIT ? OFFSET ?;
        "#
    );

    let mut item_param_refs = param_refs;
    item_param_refs.push(&limit);
    item_param_refs.push(&offset);

    let mut stmt = conn.prepare(&items_sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(&item_param_refs), map_track_row)?;

    let mut items = Vec::new();
    for row in rows {
        items.push(row?);
    }

    Ok(TracksQueryResult { total, items })
}

// ---------------------------------------------------------------------------
// Detalle, enlaces y mutación de pistas
// ---------------------------------------------------------------------------

/// Obtiene el detalle completo de una pista por su ID, incluyendo enlaces y metadatos técnicos.
pub fn get_track_detail(conn: &Connection, id: i64) -> AppResult<TrackDetail> {
    let detail_opt = conn.query_row(
        r#"
        SELECT
            t.id,
            t.root_id,
            t.path,
            t.title,
            t.artist,
            t.album,
            t.album_artist,
            t.track_no,
            t.disc_no,
            t.year,
            t.genre,
            t.duration_ms,
            a.cache_path AS artwork_path,
            a.dominant_color AS dominant_color,
            t.favorite,
            t.play_count,
            t.last_played_at,
            t.added_at,
            t.missing,
            t.size,
            t.mtime,
            t.sample_rate,
            t.bitrate,
            t.codec,
            t.replaygain_db,
            ro.kind AS root_kind,
            t.notes,
            t.custom_tags,
            t.waveform,
            t.resume_pos_ms,
            t.ctime
        FROM track t
        JOIN root ro ON t.root_id = ro.id
        LEFT JOIN artwork a ON t.artwork_id = a.id
        WHERE t.id = ?1;
        "#,
        [id],
        |r| {
            let favorite_int: i64 = r.get(14)?;
            let missing_int: i64 = r.get(18)?;
            let root_kind_str: String = r.get(25)?;
            Ok((
                TrackRow {
                    id: r.get(0)?,
                    root_id: r.get(1)?,
                    path: r.get(2)?,
                    title: r.get(3)?,
                    artist: r.get(4)?,
                    album: r.get(5)?,
                    album_artist: r.get(6)?,
                    track_no: r.get(7)?,
                    disc_no: r.get(8)?,
                    year: r.get(9)?,
                    genre: r.get(10)?,
                    duration_ms: r.get(11)?,
                    artwork_path: r.get(12)?,
                    dominant_color: r.get(13)?,
                    favorite: favorite_int != 0,
                    play_count: r.get(15)?,
                    last_played_at: r.get(16)?,
                    added_at: r.get(17)?,
                    mtime: r.get(20)?,
                    ctime: r.get(30)?,
                    missing: missing_int != 0,
                },
                r.get::<_, i64>(19)?,
                r.get::<_, i64>(20)?,
                r.get::<_, Option<i32>>(21)?,
                r.get::<_, Option<i32>>(22)?,
                r.get::<_, Option<String>>(23)?,
                r.get::<_, Option<f64>>(24)?,
                root_kind_str,
                r.get::<_, Option<String>>(26)?,
                r.get::<_, Option<String>>(27)?,
                r.get::<_, Option<Vec<u8>>>(28)?,
                r.get::<_, Option<i64>>(29)?,
            ))
        },
    );

    let (
        row,
        size,
        mtime,
        sample_rate,
        bitrate,
        codec,
        replaygain_db,
        root_kind_str,
        notes,
        custom_tags_raw,
        waveform_bytes,
        resume_pos_ms,
    ) = match detail_opt {
        Ok(val) => val,
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            return Err(AppError::NotFound(format!("Track with id {id} not found")));
        }
        Err(e) => return Err(AppError::Db(e.to_string())),
    };

    let root_kind = parse_root_kind(&root_kind_str)?;

    let mut link_stmt = conn
        .prepare("SELECT platform, url FROM track_link WHERE track_id = ?1 ORDER BY rowid ASC;")?;
    let link_rows = link_stmt.query_map([id], |r| {
        Ok(TrackLink {
            platform: r.get(0)?,
            url: r.get(1)?,
        })
    })?;

    let mut links = Vec::new();
    for l in link_rows {
        links.push(l?);
    }

    let custom_tags = match custom_tags_raw {
        Some(s) => {
            if let Ok(vec) = serde_json::from_str::<Vec<String>>(&s) {
                vec
            } else {
                s.split(',')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect()
            }
        }
        None => Vec::new(),
    };

    let waveform = waveform_bytes.map(|bytes| {
        bytes
            .into_iter()
            .map(|b| b as f32 / 255.0)
            .collect::<Vec<f32>>()
    });

    Ok(TrackDetail {
        id: row.id,
        root_id: row.root_id,
        path: row.path,
        title: row.title,
        artist: row.artist,
        album: row.album,
        album_artist: row.album_artist,
        track_no: row.track_no,
        disc_no: row.disc_no,
        year: row.year,
        genre: row.genre,
        duration_ms: row.duration_ms,
        artwork_path: row.artwork_path,
        dominant_color: row.dominant_color,
        favorite: row.favorite,
        play_count: row.play_count,
        last_played_at: row.last_played_at,
        added_at: row.added_at,
        missing: row.missing,
        size,
        mtime,
        ctime: row.ctime,
        sample_rate,
        bitrate,
        codec,
        replaygain_db,
        root_kind,
        links,
        notes,
        custom_tags,
        waveform,
        resume_pos_ms,
    })
}

/// Actualiza metadatos editables de una pista usando un `TrackPatch`.
pub fn update_track_metadata(
    conn: &Connection,
    id: i64,
    patch: &TrackPatch,
) -> AppResult<TrackDetail> {
    let mut set_clauses = Vec::new();
    let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

    if let Some(ref title) = patch.title {
        set_clauses.push("title = ?");
        params.push(Box::new(title.clone()));
    }
    if let Some(ref artist) = patch.artist {
        set_clauses.push("artist = ?");
        params.push(Box::new(artist.clone()));
    }
    if let Some(ref album) = patch.album {
        set_clauses.push("album = ?");
        params.push(Box::new(album.clone()));
    }
    if let Some(ref album_artist) = patch.album_artist {
        set_clauses.push("album_artist = ?");
        params.push(Box::new(album_artist.clone()));
    }
    if let Some(ref track_no) = patch.track_no {
        set_clauses.push("track_no = ?");
        params.push(Box::new(*track_no));
    }
    if let Some(ref disc_no) = patch.disc_no {
        set_clauses.push("disc_no = ?");
        params.push(Box::new(*disc_no));
    }
    if let Some(ref year) = patch.year {
        set_clauses.push("year = ?");
        params.push(Box::new(*year));
    }
    if let Some(ref genre) = patch.genre {
        set_clauses.push("genre = ?");
        params.push(Box::new(genre.clone()));
    }
    if let Some(ref notes) = patch.notes {
        set_clauses.push("notes = ?");
        params.push(Box::new(notes.clone()));
    }
    if let Some(ref tags_opt) = patch.custom_tags {
        set_clauses.push("custom_tags = ?");
        match tags_opt {
            Some(tags) => {
                let tags_json = serde_json::to_string(tags).map_err(|e| {
                    AppError::Internal(format!("Failed to serialize custom_tags: {e}"))
                })?;
                params.push(Box::new(Some(tags_json)));
            }
            None => {
                params.push(Box::new(Option::<String>::None));
            }
        }
    }
    if let Some(ref rg) = patch.replaygain_db {
        set_clauses.push("replaygain_db = ?");
        params.push(Box::new(*rg));
    }

    if set_clauses.is_empty() {
        return get_track_detail(conn, id);
    }

    params.push(Box::new(id));
    let sql = format!("UPDATE track SET {} WHERE id = ?;", set_clauses.join(", "));
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|b| b.as_ref()).collect();

    let rows = conn.execute(&sql, rusqlite::params_from_iter(&param_refs))?;
    if rows == 0 {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    }

    get_track_detail(conn, id)
}

/// Actualiza en lote un conjunto de pistas dentro de una transacción única.
pub fn batch_update_tracks(
    conn: &mut Connection,
    ids: &[i64],
    patch: &TrackPatch,
) -> AppResult<usize> {
    if ids.is_empty() {
        return Ok(0);
    }

    let mut set_clauses = Vec::new();
    let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

    if let Some(ref title) = patch.title {
        set_clauses.push("title = ?");
        params.push(Box::new(title.clone()));
    }
    if let Some(ref artist) = patch.artist {
        set_clauses.push("artist = ?");
        params.push(Box::new(artist.clone()));
    }
    if let Some(ref album) = patch.album {
        set_clauses.push("album = ?");
        params.push(Box::new(album.clone()));
    }
    if let Some(ref album_artist) = patch.album_artist {
        set_clauses.push("album_artist = ?");
        params.push(Box::new(album_artist.clone()));
    }
    if let Some(ref track_no) = patch.track_no {
        set_clauses.push("track_no = ?");
        params.push(Box::new(*track_no));
    }
    if let Some(ref disc_no) = patch.disc_no {
        set_clauses.push("disc_no = ?");
        params.push(Box::new(*disc_no));
    }
    if let Some(ref year) = patch.year {
        set_clauses.push("year = ?");
        params.push(Box::new(*year));
    }
    if let Some(ref genre) = patch.genre {
        set_clauses.push("genre = ?");
        params.push(Box::new(genre.clone()));
    }
    if let Some(ref notes) = patch.notes {
        set_clauses.push("notes = ?");
        params.push(Box::new(notes.clone()));
    }
    if let Some(ref tags_opt) = patch.custom_tags {
        set_clauses.push("custom_tags = ?");
        match tags_opt {
            Some(tags) => {
                let tags_json = serde_json::to_string(tags).map_err(|e| {
                    AppError::Internal(format!("Failed to serialize custom_tags: {e}"))
                })?;
                params.push(Box::new(Some(tags_json)));
            }
            None => {
                params.push(Box::new(Option::<String>::None));
            }
        }
    }
    if let Some(ref rg) = patch.replaygain_db {
        set_clauses.push("replaygain_db = ?");
        params.push(Box::new(*rg));
    }

    if set_clauses.is_empty() {
        return Ok(0);
    }

    let tx = conn.transaction()?;
    let sql = format!("UPDATE track SET {} WHERE id = ?;", set_clauses.join(", "));
    let mut stmt = tx.prepare(&sql)?;

    let mut updated_count = 0;
    for &id in ids {
        let mut row_params: Vec<&dyn rusqlite::types::ToSql> =
            params.iter().map(|b| b.as_ref()).collect();
        row_params.push(&id);
        let count = stmt.execute(rusqlite::params_from_iter(&row_params))?;
        updated_count += count;
    }

    drop(stmt);
    tx.commit()?;
    Ok(updated_count)
}

/// Guarda o limpia la posición de reanudación (ms) de una pista larga.
pub fn set_track_resume_pos(conn: &Connection, id: i64, pos_ms: Option<i64>) -> AppResult<()> {
    let rows = conn.execute(
        "UPDATE track SET resume_pos_ms = ?1 WHERE id = ?2;",
        rusqlite::params![pos_ms, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    }
    Ok(())
}

/// Obtiene el vector normalizado (0.0..=1.0) de la forma de onda de la pista.
pub fn get_track_waveform(conn: &Connection, id: i64) -> AppResult<Option<Vec<f32>>> {
    let blob_opt: Option<Option<Vec<u8>>> = conn
        .query_row("SELECT waveform FROM track WHERE id = ?1;", [id], |r| {
            r.get(0)
        })
        .optional()?;

    match blob_opt {
        Some(Some(bytes)) => Ok(Some(bytes.into_iter().map(|b| b as f32 / 255.0).collect())),
        Some(None) => Ok(None),
        None => Err(AppError::NotFound(format!("Track with id {id} not found"))),
    }
}

/// Almacena los bytes crudos (u8) del waveform de una pista.
pub fn set_track_waveform(conn: &Connection, id: i64, peaks_u8: &[u8]) -> AppResult<()> {
    let rows = conn.execute(
        "UPDATE track SET waveform = ?1 WHERE id = ?2;",
        rusqlite::params![peaks_u8, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    }
    Ok(())
}

/// Obtiene las letras sincronizadas (.lrc) y en texto plano almacenadas en base de datos.
pub fn get_track_lyrics_db(
    conn: &Connection,
    id: i64,
) -> AppResult<(Option<String>, Option<String>)> {
    let row_opt = conn
        .query_row(
            "SELECT lyrics_lrc, lyrics_txt FROM track WHERE id = ?1;",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    match row_opt {
        Some((lrc, txt)) => Ok((lrc, txt)),
        None => Err(AppError::NotFound(format!("Track with id {id} not found"))),
    }
}

/// Guarda las letras sincronizadas y/o texto plano en la pista.
pub fn save_track_lyrics(
    conn: &Connection,
    id: i64,
    synced_lrc: Option<&str>,
    plain_text: Option<&str>,
) -> AppResult<()> {
    let rows = conn.execute(
        "UPDATE track SET lyrics_lrc = ?1, lyrics_txt = ?2 WHERE id = ?3;",
        rusqlite::params![synced_lrc, plain_text, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    }
    Ok(())
}

/// Establece el estado de favorito de una pista.
pub fn set_track_favorite(conn: &Connection, id: i64, favorite: bool) -> AppResult<()> {
    let fav_int = if favorite { 1 } else { 0 };
    let rows = conn.execute(
        "UPDATE track SET favorite = ?1 WHERE id = ?2;",
        rusqlite::params![fav_int, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    }
    Ok(())
}

/// Asigna o reemplaza la lista completa de enlaces externos asociados a una pista.
pub fn set_track_links(conn: &Connection, id: i64, links: &[TrackLink]) -> AppResult<TrackDetail> {
    let exists: bool = conn
        .query_row("SELECT 1 FROM track WHERE id = ?1;", [id], |_| Ok(true))
        .unwrap_or(false);

    if !exists {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    }

    conn.execute("DELETE FROM track_link WHERE track_id = ?1;", [id])?;
    {
        let mut stmt =
            conn.prepare("INSERT INTO track_link (track_id, platform, url) VALUES (?1, ?2, ?3);")?;
        for link in links {
            stmt.execute(rusqlite::params![id, link.platform, link.url])?;
        }
    }

    get_track_detail(conn, id)
}

/// Asocia una portada (`artwork_id`) a una pista.
pub fn set_track_artwork(
    conn: &Connection,
    track_id: i64,
    artwork_id: Option<i64>,
) -> AppResult<TrackDetail> {
    let rows = conn.execute(
        "UPDATE track SET artwork_id = ?1 WHERE id = ?2;",
        rusqlite::params![artwork_id, track_id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Track with id {track_id} not found"
        )));
    }
    get_track_detail(conn, track_id)
}

/// Registra un evento de reproducción y actualiza el contador y última fecha en la pista.
pub fn record_play_event(
    conn: &Connection,
    track_id: i64,
    played_at: i64,
    listened_ms: i64,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO play_event (track_id, played_at, listened_ms) VALUES (?1, ?2, ?3);",
        rusqlite::params![track_id, played_at, listened_ms],
    )?;
    let rows = conn.execute(
        "UPDATE track SET play_count = play_count + 1, last_played_at = ?1 WHERE id = ?2;",
        rusqlite::params![played_at, track_id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Track with id {track_id} not found"
        )));
    }
    Ok(())
}

/// Portadas propias de álbumes con al menos una pista en la raíz indicada: `(álbum, cache_path)`.
pub fn list_album_covers_for_root(
    conn: &Connection,
    root_id: i64,
) -> AppResult<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT ac.album, a.cache_path
        FROM album_cover ac
        JOIN artwork a ON a.id = ac.artwork_id
        WHERE EXISTS (
            SELECT 1 FROM track t
            WHERE t.root_id = ?1
              AND COALESCE(NULLIF(TRIM(t.album), ''), 'Álbum desconocido') = ac.album
        )
        ORDER BY ac.album;
        "#,
    )?;
    let rows = stmt.query_map([root_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Imágenes propias de artistas con al menos una pista en la raíz indicada: `(artista, cache_path)`.
pub fn list_artist_covers_for_root(
    conn: &Connection,
    root_id: i64,
) -> AppResult<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT rc.artist, a.cache_path
        FROM artist_cover rc
        JOIN artwork a ON a.id = rc.artwork_id
        WHERE EXISTS (
            SELECT 1 FROM track t
            WHERE t.root_id = ?1
              AND COALESCE(NULLIF(TRIM(t.artist), ''), 'Artista desconocido') = rc.artist
        )
        ORDER BY rc.artist;
        "#,
    )?;
    let rows = stmt.query_map([root_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}
