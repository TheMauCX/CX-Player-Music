//! Repositorio para la gestión de pistas, raíces de biblioteca y pares clave-valor en SQLite.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension};

use crate::db::{normalize, repo_stats};
use crate::error::{AppError, AppResult};
use crate::state::{
    AlbumSummary, ArtistSummary, DateField, DuplicateGroup, DuplicateReason, FolderNode,
    GenreSummary, LibraryCounts, ReplayGainSource, Root, RootKind, Settings, SmartPlaylistRules,
    SmartRule, SmartRuleField, SmartRuleOp, SortDir, SortKey, TrackArtist, TrackDetail, TrackLink,
    TrackPatch, TrackRow, TracksQueryParams, TracksQueryResult, YearSummary,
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
            codec, artwork_id, replaygain_db, waveform, added_at, missing, ctime,
            replaygain_source
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
            ?9, ?10, ?11, ?12, ?13, ?14, ?15,
            ?16, ?17, ?18, ?19, ?20, 0, ?21,
            CASE WHEN ?18 IS NULL THEN NULL ELSE 'tag' END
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
            replaygain_db = CASE
                WHEN excluded.replaygain_db IS NOT NULL THEN excluded.replaygain_db
                WHEN track.replaygain_source = 'analyzed' THEN track.replaygain_db
                ELSE NULL
            END,
            replaygain_source = CASE
                WHEN excluded.replaygain_db IS NOT NULL THEN 'tag'
                WHEN track.replaygain_source = 'analyzed' THEN 'analyzed'
                ELSE NULL
            END,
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
    let settings = get_settings(conn)?;
    normalize::replace_track_artists_genres(
        conn,
        id,
        track.artist.as_deref(),
        track.album_artist.as_deref(),
        track.genre.as_deref(),
        &settings.artist_separators,
        &settings.genre_separators,
    )?;
    Ok(id)
}

/// Inserta o actualiza un lote de pistas en una única transacción de alto rendimiento.
pub fn upsert_tracks_batch(conn: &mut Connection, tracks: &[TrackUpsert]) -> AppResult<Vec<i64>> {
    let now = now_timestamp()?;
    let tx = conn.transaction()?;
    let settings = get_settings(&tx)?;
    let mut ids = Vec::with_capacity(tracks.len());

    {
        let mut stmt = tx.prepare(
            r#"
            INSERT INTO track (
                root_id, path, size, mtime, title, artist, album, album_artist,
                track_no, disc_no, year, genre, duration_ms, sample_rate, bitrate,
                codec, artwork_id, replaygain_db, waveform, added_at, missing, ctime,
            replaygain_source
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                ?16, ?17, ?18, ?19, ?20, 0, ?21,
            CASE WHEN ?18 IS NULL THEN NULL ELSE 'tag' END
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
                replaygain_db = CASE
                WHEN excluded.replaygain_db IS NOT NULL THEN excluded.replaygain_db
                WHEN track.replaygain_source = 'analyzed' THEN track.replaygain_db
                ELSE NULL
            END,
            replaygain_source = CASE
                WHEN excluded.replaygain_db IS NOT NULL THEN 'tag'
                WHEN track.replaygain_source = 'analyzed' THEN 'analyzed'
                ELSE NULL
            END,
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
            normalize::replace_track_artists_genres(
                &tx,
                id,
                track.artist.as_deref(),
                track.album_artist.as_deref(),
                track.genre.as_deref(),
                &settings.artist_separators,
                &settings.genre_separators,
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
// Rutas con prefijo verbatim de Windows (`\\?\`)
// ---------------------------------------------------------------------------

/// Quita el prefijo verbatim de Windows de una ruta ya normalizada con `/`
/// (`//?/C:/x` → `C:/x`, `//?/UNC/srv/x` → `//srv/x`). Otras rutas se devuelven tal cual.
pub fn strip_verbatim_prefix(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("//?/UNC/") {
        return format!("//{rest}");
    }
    path.strip_prefix("//?/").unwrap_or(path).to_string()
}

/// Tablas (aparte de `track`) con columna `track_id`, descubiertas del esquema vivo.
fn tables_with_track_id(conn: &Connection) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT m.name FROM sqlite_master m
         WHERE m.type = 'table' AND m.name <> 'track'
           AND EXISTS (SELECT 1 FROM pragma_table_info(m.name) p WHERE p.name = 'track_id');",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Repara pistas guardadas con ruta verbatim (`//?/C:/…`), que producían las descargas de
/// yt-dlp: el escáner volvía a importar el mismo archivo con la ruta normal y marcaba la
/// original como perdida. Si existe ese duplicado, sus referencias (reproducciones, listas,
/// enlaces…) pasan a la pista original y el duplicado se borra; después la original recupera
/// la ruta normal. Idempotente: sin rutas verbatim no hace nada. Devuelve las pistas reparadas.
pub fn repair_verbatim_paths(conn: &Connection) -> AppResult<usize> {
    let verbatim: Vec<(i64, String)> = {
        let mut stmt = conn.prepare("SELECT id, path FROM track WHERE path LIKE '//?/%';")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut v = Vec::new();
        for row in rows {
            v.push(row?);
        }
        v
    };
    if verbatim.is_empty() {
        return Ok(0);
    }

    let tables = tables_with_track_id(conn)?;
    let tx = conn.unchecked_transaction()?;
    let mut repaired = 0;
    for (orig_id, verbatim_path) in verbatim {
        let plain = strip_verbatim_prefix(&verbatim_path);
        let dup: Option<(i64, i64)> = tx
            .query_row(
                "SELECT id, missing FROM track
                 WHERE id <> ?1 AND (path = ?2 OR (?3 AND lower(path) = lower(?2)))
                 ORDER BY path = ?2 DESC LIMIT 1;",
                rusqlite::params![orig_id, plain, cfg!(windows)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        let missing = match dup {
            Some((dup_id, dup_missing)) => {
                for table in &tables {
                    tx.execute(
                        &format!(
                            "UPDATE OR IGNORE \"{table}\" SET track_id = ?1 WHERE track_id = ?2;"
                        ),
                        [orig_id, dup_id],
                    )?;
                    tx.execute(
                        &format!("DELETE FROM \"{table}\" WHERE track_id = ?1;"),
                        [dup_id],
                    )?;
                }
                // Contadores y marcas acumulados por el duplicado se suman a la original.
                tx.execute(
                    "UPDATE track SET
                       play_count = track.play_count + d.play_count,
                       skip_count = track.skip_count + d.skip_count,
                       last_played_at = MAX(COALESCE(track.last_played_at, 0), COALESCE(d.last_played_at, 0)),
                       favorite = MAX(track.favorite, d.favorite),
                       rating = COALESCE(track.rating, d.rating),
                       size = d.size,
                       mtime = d.mtime
                     FROM (SELECT * FROM track WHERE id = ?2) AS d
                     WHERE track.id = ?1;",
                    [orig_id, dup_id],
                )?;
                tx.execute(
                    "UPDATE track SET last_played_at = NULL WHERE id = ?1 AND last_played_at = 0;",
                    [orig_id],
                )?;
                tx.execute("DELETE FROM track WHERE id = ?1;", [dup_id])?;
                dup_missing
            }
            None => i64::from(!std::path::Path::new(&plain).exists()),
        };

        tx.execute(
            "UPDATE track SET path = ?1, missing = ?2 WHERE id = ?3;",
            rusqlite::params![plain, missing, orig_id],
        )?;
        repaired += 1;
    }
    tx.execute(
        "UPDATE download SET file_path = CASE
           WHEN file_path LIKE '//?/UNC/%' THEN '//' || substr(file_path, 9)
           ELSE substr(file_path, 5) END
         WHERE file_path LIKE '//?/%';",
        [],
    )?;
    tx.commit()?;
    Ok(repaired)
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

/// Obtiene el resumen de artistas (v3: equivale a `list_artists_v3(conn, false)`).
pub fn list_artists(conn: &Connection) -> AppResult<Vec<ArtistSummary>> {
    list_artists_v3(conn, false)
}

/// Resumen de artistas v3 ("Artistas v3", `ipc.md` §2.3): agrupa por `track_artist` con rol
/// `main` y `album` (y `feat` si `include_featured`), de modo que "A feat. B" no crea un
/// artista combinado. Las pistas sin artistas normalizados cuentan como "Artista desconocido".
/// Solo considera pistas disponibles (`missing = 0`).
pub fn list_artists_v3(conn: &Connection, include_featured: bool) -> AppResult<Vec<ArtistSummary>> {
    let roles = if include_featured {
        "('main', 'album', 'feat')"
    } else {
        "('main', 'album')"
    };
    // Agrupa sin distinguir mayúsculas ("bbno$" y "Bbno$" son el mismo artista) y muestra la
    // grafía más usada como artista principal. Cada pista cuenta una sola vez por artista.
    let sql = format!(
        r#"
        WITH resolved AS (
            SELECT DISTINCT t.id AS track_id, ta.name AS artist_name,
                   CASE WHEN ta.role = 'main' THEN 1 ELSE 0 END AS is_main
            FROM track t
            JOIN track_artist ta ON ta.track_id = t.id AND ta.role IN {roles}
            WHERE t.missing = 0
            UNION ALL
            SELECT t.id, 'Artista desconocido', 1
            FROM track t
            WHERE t.missing = 0
              AND NOT EXISTS (
                  SELECT 1 FROM track_artist ta2
                  WHERE ta2.track_id = t.id AND ta2.role IN {roles}
              )
        ),
        spelling AS (
            SELECT lower(artist_name) AS k, artist_name,
                   ROW_NUMBER() OVER (
                       PARTITION BY lower(artist_name)
                       ORDER BY SUM(is_main) DESC, COUNT(*) DESC, artist_name
                   ) AS rn
            FROM resolved
            GROUP BY lower(artist_name), artist_name
        ),
        per_track AS (
            SELECT DISTINCT track_id, lower(artist_name) AS k FROM resolved
        )
        SELECT
            s.artist_name,
            COUNT(DISTINCT COALESCE(NULLIF(TRIM(t.album), ''), 'Álbum desconocido')) AS album_count,
            COUNT(DISTINCT t.id) AS track_count,
            COALESCE(SUM(t.duration_ms), 0) AS duration_ms,
            (SELECT MAX(ra.cache_path) FROM artist_cover rc
             JOIN artwork ra ON rc.artwork_id = ra.id
             WHERE lower(rc.artist) = p.k) AS artwork_path
        FROM per_track p
        JOIN track t ON t.id = p.track_id
        JOIN spelling s ON s.k = p.k AND s.rn = 1
        GROUP BY p.k
        ORDER BY s.artist_name COLLATE NOCASE ASC;
        "#
    );
    let mut stmt = conn.prepare(&sql)?;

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

type SqlParams = Vec<Box<dyn rusqlite::types::ToSql>>;

/// Columnas leídas por [`map_track_row`] (alias `t` = track, `a` = artwork).
const TRACK_ROW_COLUMNS: &str = r#"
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
            t.ctime,
            t.rating
"#;

/// Categoría de un campo de Smart Playlist según su tipo de dato.
enum RuleColumn {
    /// Texto: expresión SQL (`COALESCE(col, '')`) y columna cruda para `isEmpty`.
    Text {
        expr: &'static str,
        raw: &'static str,
    },
    /// Numérico: columna (puede ser NULL) y expresión para `contains`.
    Number {
        col: &'static str,
        like_expr: &'static str,
    },
    /// Fecha en segundos Unix (admite `inLastDays` / `notInLastDays`).
    Date { col: &'static str },
}

fn rule_column(field: SmartRuleField) -> Option<RuleColumn> {
    use RuleColumn::{Date, Number, Text};
    Some(match field {
        SmartRuleField::Title => Text {
            expr: "COALESCE(t.title, '')",
            raw: "t.title",
        },
        SmartRuleField::Artist => Text {
            expr: "COALESCE(t.artist, '')",
            raw: "t.artist",
        },
        SmartRuleField::Album => Text {
            expr: "COALESCE(t.album, '')",
            raw: "t.album",
        },
        SmartRuleField::Genre => Text {
            expr: "COALESCE(t.genre, '')",
            raw: "t.genre",
        },
        SmartRuleField::Codec => Text {
            expr: "COALESCE(t.codec, '')",
            raw: "t.codec",
        },
        SmartRuleField::Year => Number {
            col: "t.year",
            like_expr: "CAST(COALESCE(t.year, 0) AS TEXT)",
        },
        SmartRuleField::PlayCount => Number {
            col: "t.play_count",
            like_expr: "CAST(t.play_count AS TEXT)",
        },
        SmartRuleField::Rating => Number {
            col: "t.rating",
            like_expr: "CAST(COALESCE(t.rating, '') AS TEXT)",
        },
        SmartRuleField::DurationMs => Number {
            col: "t.duration_ms",
            like_expr: "CAST(COALESCE(t.duration_ms, '') AS TEXT)",
        },
        SmartRuleField::SkipCount => Number {
            col: "t.skip_count",
            like_expr: "CAST(t.skip_count AS TEXT)",
        },
        SmartRuleField::LastPlayedAt => Date {
            col: "t.last_played_at",
        },
        SmartRuleField::AddedAt => Date { col: "t.added_at" },
        SmartRuleField::Favorite | SmartRuleField::RootKind | SmartRuleField::CustomTags => {
            return None;
        }
    })
}

const NEVER: &str = "(0 = 1)";

/// Interpreta `"min..max"` (operador `between`).
fn parse_between(val: &str) -> Option<(&str, &str)> {
    let (lo, hi) = val.split_once("..")?;
    let (lo, hi) = (lo.trim(), hi.trim());
    if lo.is_empty() || hi.is_empty() {
        None
    } else {
        Some((lo, hi))
    }
}

fn parse_num(val: &str) -> Option<f64> {
    val.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Expresión SQL con el instante actual en segundos Unix.
const NOW_SQL: &str = "CAST(strftime('%s', 'now') AS INTEGER)";

fn text_rule_sql(
    expr: &str,
    raw: &str,
    op: SmartRuleOp,
    val: &str,
    params: &mut SqlParams,
) -> String {
    match op {
        SmartRuleOp::Contains => {
            params.push(Box::new(format!("%{val}%")));
            format!("{expr} LIKE ?")
        }
        SmartRuleOp::NotContains => {
            params.push(Box::new(format!("%{val}%")));
            format!("{expr} NOT LIKE ?")
        }
        SmartRuleOp::Equals => {
            params.push(Box::new(val.to_string()));
            format!("{expr} = ? COLLATE NOCASE")
        }
        SmartRuleOp::Gte => {
            params.push(Box::new(val.to_string()));
            format!("{expr} >= ? COLLATE NOCASE")
        }
        SmartRuleOp::Lte => {
            params.push(Box::new(val.to_string()));
            format!("{expr} <= ? COLLATE NOCASE")
        }
        SmartRuleOp::Between => match parse_between(val) {
            Some((lo, hi)) => {
                params.push(Box::new(lo.to_string()));
                params.push(Box::new(hi.to_string()));
                format!("({expr} >= ? COLLATE NOCASE AND {expr} <= ? COLLATE NOCASE)")
            }
            None => NEVER.to_string(),
        },
        SmartRuleOp::IsEmpty => format!("({raw} IS NULL OR TRIM({raw}) = '')"),
        SmartRuleOp::InLastDays | SmartRuleOp::NotInLastDays => NEVER.to_string(),
    }
}

fn number_rule_sql(
    col: &str,
    like_expr: &str,
    is_legacy_int: bool,
    op: SmartRuleOp,
    val: &str,
    params: &mut SqlParams,
) -> String {
    let push_num = |params: &mut SqlParams, v: &str| -> bool {
        if is_legacy_int {
            // v2: los campos `year`/`playCount` toman 0 si el valor no es numérico.
            params.push(Box::new(v.trim().parse::<i64>().unwrap_or(0)));
            true
        } else if let Some(n) = parse_num(v) {
            params.push(Box::new(n));
            true
        } else {
            false
        }
    };
    match op {
        SmartRuleOp::Contains => {
            params.push(Box::new(format!("%{val}%")));
            format!("{like_expr} LIKE ?")
        }
        SmartRuleOp::NotContains => {
            params.push(Box::new(format!("%{val}%")));
            format!("{like_expr} NOT LIKE ?")
        }
        SmartRuleOp::Equals | SmartRuleOp::Gte | SmartRuleOp::Lte => {
            let sym = match op {
                SmartRuleOp::Equals => "=",
                SmartRuleOp::Gte => ">=",
                _ => "<=",
            };
            if push_num(params, val) {
                format!("{col} {sym} ?")
            } else {
                NEVER.to_string()
            }
        }
        SmartRuleOp::Between => {
            match parse_between(val).and_then(|(lo, hi)| Some((parse_num(lo)?, parse_num(hi)?))) {
                Some((lo, hi)) => {
                    params.push(Box::new(lo));
                    params.push(Box::new(hi));
                    format!("({col} >= ? AND {col} <= ?)")
                }
                None => NEVER.to_string(),
            }
        }
        SmartRuleOp::IsEmpty => format!("({col} IS NULL)"),
        SmartRuleOp::InLastDays | SmartRuleOp::NotInLastDays => NEVER.to_string(),
    }
}

fn date_rule_sql(col: &str, op: SmartRuleOp, val: &str, params: &mut SqlParams) -> String {
    match op {
        SmartRuleOp::InLastDays | SmartRuleOp::NotInLastDays => match parse_num(val) {
            Some(days) if days >= 0.0 => {
                params.push(Box::new((days * 86_400.0).round() as i64));
                if op == SmartRuleOp::InLastDays {
                    format!("({col} IS NOT NULL AND {col} >= {NOW_SQL} - ?)")
                } else {
                    format!("({col} IS NULL OR {col} < {NOW_SQL} - ?)")
                }
            }
            _ => NEVER.to_string(),
        },
        other => number_rule_sql(
            col,
            &format!("CAST(COALESCE({col}, '') AS TEXT)"),
            false,
            other,
            val,
            params,
        ),
    }
}

/// Traduce una regla individual de Smart Playlist a fragmento SQL y parámetros.
pub fn build_smart_rule_sql(rule: &SmartRule) -> (String, Vec<Box<dyn rusqlite::types::ToSql>>) {
    let mut params: SqlParams = Vec::new();
    let val = rule.value.trim();
    let op = rule.op;

    let sql = match rule.field {
        SmartRuleField::Favorite => {
            let is_fav = val.eq_ignore_ascii_case("true") || val == "1";
            let num: i64 = if is_fav { 1 } else { 0 };
            match op {
                SmartRuleOp::Contains
                | SmartRuleOp::Equals
                | SmartRuleOp::Gte
                | SmartRuleOp::Lte => {
                    params.push(Box::new(num));
                    "t.favorite = ?".to_string()
                }
                SmartRuleOp::NotContains => {
                    params.push(Box::new(num));
                    "t.favorite <> ?".to_string()
                }
                SmartRuleOp::Between
                | SmartRuleOp::InLastDays
                | SmartRuleOp::NotInLastDays
                | SmartRuleOp::IsEmpty => NEVER.to_string(),
            }
        }
        SmartRuleField::RootKind => {
            let kind = val.to_lowercase();
            match op {
                SmartRuleOp::Contains => {
                    params.push(Box::new(format!("%{kind}%")));
                    "ro.kind LIKE ?".to_string()
                }
                SmartRuleOp::NotContains => {
                    params.push(Box::new(format!("%{kind}%")));
                    "ro.kind NOT LIKE ?".to_string()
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
                SmartRuleOp::Between
                | SmartRuleOp::InLastDays
                | SmartRuleOp::NotInLastDays
                | SmartRuleOp::IsEmpty => NEVER.to_string(),
            }
        }
        SmartRuleField::CustomTags => match op {
            SmartRuleOp::Contains => {
                params.push(Box::new(format!("%{val}%")));
                "COALESCE(t.custom_tags, '') LIKE ?".to_string()
            }
            SmartRuleOp::NotContains => {
                params.push(Box::new(format!("%{val}%")));
                "COALESCE(t.custom_tags, '') NOT LIKE ?".to_string()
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
            SmartRuleOp::IsEmpty => {
                "(t.custom_tags IS NULL OR TRIM(t.custom_tags) IN ('', '[]'))".to_string()
            }
            SmartRuleOp::Between | SmartRuleOp::InLastDays | SmartRuleOp::NotInLastDays => {
                NEVER.to_string()
            }
        },
        field => match rule_column(field) {
            Some(RuleColumn::Text { expr, raw }) => text_rule_sql(expr, raw, op, val, &mut params),
            Some(RuleColumn::Number { col, like_expr }) => {
                let legacy = matches!(field, SmartRuleField::Year | SmartRuleField::PlayCount);
                number_rule_sql(col, like_expr, legacy, op, val, &mut params)
            }
            Some(RuleColumn::Date { col }) => date_rule_sql(col, op, val, &mut params),
            None => NEVER.to_string(),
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

/// Expresión `ORDER BY` para una clave de orden sobre el alias `alias`.
///
/// Con `natural` los campos de texto usan la *collation* `NATURAL`; `rating` y `lastPlayedAt`
/// dejan los NULL al final en ambas direcciones. Siempre desempata por `id ASC`.
fn order_by_sql(key: SortKey, dir: SortDir, alias: &str, natural: bool) -> String {
    let dir_str = match dir {
        SortDir::Asc => "ASC",
        SortDir::Desc => "DESC",
    };
    // `NATURAL` es palabra reservada de SQL: se cita como identificador.
    let text_coll = if natural { "\"NATURAL\"" } else { "NOCASE" };
    let col = match key {
        SortKey::Title => format!("{alias}.title COLLATE {text_coll}"),
        SortKey::Artist => format!("{alias}.artist COLLATE {text_coll}"),
        SortKey::Album => format!("{alias}.album COLLATE {text_coll}"),
        SortKey::DurationMs => format!("{alias}.duration_ms"),
        SortKey::AddedAt => format!("{alias}.added_at"),
        SortKey::PlayCount => format!("{alias}.play_count"),
        SortKey::Year => format!("{alias}.year"),
        SortKey::Mtime => format!("{alias}.mtime"),
        SortKey::Ctime => format!("COALESCE({alias}.ctime, {alias}.mtime)"),
        SortKey::Rating => format!("{alias}.rating"),
        SortKey::LastPlayedAt => format!("{alias}.last_played_at"),
        SortKey::SkipCount => format!("{alias}.skip_count"),
    };
    let nulls_last = match key {
        SortKey::Rating => format!("{alias}.rating IS NULL ASC, "),
        SortKey::LastPlayedAt => format!("{alias}.last_played_at IS NULL ASC, "),
        _ => String::new(),
    };
    format!("{nulls_last}{col} {dir_str}, {alias}.id ASC")
}

/// Orden de una Smart Playlist: `sortBy`/`sortDir` (v3) o `added_at DESC` por defecto.
fn smart_order_sql(rules: &SmartPlaylistRules, alias: &str, natural: bool) -> String {
    match rules.sort_by {
        Some(key) => order_by_sql(key, rules.sort_dir.unwrap_or(SortDir::Asc), alias, natural),
        None => format!("{alias}.added_at DESC, {alias}.id ASC"),
    }
}

/// Orden natural efectivo: el parámetro explícito o `Settings.natural_sort`.
fn natural_sort_enabled(conn: &Connection, explicit: Option<bool>) -> bool {
    explicit.unwrap_or_else(|| get_settings(conn).map(|s| s.natural_sort).unwrap_or(true))
}

/// Evalúa las reglas de una Smart Playlist y devuelve las pistas coincidentes ordenadas por
/// `sortBy`/`sortDir` (por defecto `added_at DESC`), aplicando `limit` después de ordenar.
pub fn evaluate_smart_playlist_tracks(
    conn: &Connection,
    rules: &SmartPlaylistRules,
) -> AppResult<Vec<TrackRow>> {
    let (rules_where, params) = build_smart_rules_where(rules);
    let limit_clause = match rules.limit {
        Some(lim) if lim > 0 => format!("LIMIT {lim}"),
        _ => String::new(),
    };
    let order = smart_order_sql(rules, "t", natural_sort_enabled(conn, None));

    let sql = format!(
        r#"
        SELECT {TRACK_ROW_COLUMNS}
        FROM track t
        JOIN root ro ON t.root_id = ro.id
        LEFT JOIN artwork a ON t.artwork_id = a.id
        WHERE t.missing = 0 AND {rules_where}
        ORDER BY {order}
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

/// Trigramas (en minúsculas, sin repetir) de las palabras de ≥ 3 caracteres de la búsqueda.
fn query_trigrams(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
    {
        let chars: Vec<char> = word.to_lowercase().chars().collect();
        for win in chars.windows(3) {
            let tri: String = win.iter().collect();
            if !out.contains(&tri) {
                out.push(tri);
            }
        }
    }
    out
}

/// Máximo de candidatos (por número de trigramas coincidentes) de la búsqueda difusa.
const FUZZY_MAX_CANDIDATES: usize = 2000;
/// Fracción mínima de trigramas de la búsqueda que deben aparecer en la pista.
const FUZZY_MIN_TRIGRAM_RATIO: f64 = 0.5;
/// Pistas a partir de las cuales un trigrama se considera frecuente.
const FUZZY_COMMON_LIMIT: usize = 500;

/// Búsqueda tolerante a erratas sobre `track_fts_tri`.
///
/// 1. Cuenta, por pista, cuántos trigramas de la búsqueda contiene (una consulta por trigrama).
/// 2. Conserva las pistas con al menos `FUZZY_MIN_TRIGRAM_RATIO` de los trigramas.
/// 3. Ordena por trigramas coincidentes y, a igualdad, por `bm25` (calculado solo sobre los
///    candidatos, no sobre todo el índice).
///
/// Devuelve los IDs en orden de relevancia.
fn fuzzy_candidate_ids(conn: &Connection, query: &str) -> AppResult<Vec<i64>> {
    let trigrams = query_trigrams(query);
    if trigrams.is_empty() {
        return Ok(Vec::new());
    }
    let quoted: Vec<String> = trigrams
        .iter()
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect();

    let min_hits = ((trigrams.len() as f64 * FUZZY_MIN_TRIGRAM_RATIO).ceil() as usize).max(1);

    // Trigramas frecuentes (> FUZZY_COMMON_LIMIT pistas): no generan candidatos; se verifican
    // después sobre los candidatos. Si hay tantos que una pista podría cumplir el umbral solo con
    // ellos, se cuentan completos (principio del palomar).
    let mut hits: HashMap<i64, usize> = HashMap::new();
    let mut common: Vec<usize> = Vec::new();
    {
        let mut limited =
            conn.prepare("SELECT rowid FROM track_fts_tri WHERE track_fts_tri MATCH ?1 LIMIT ?2;")?;
        let probe_limit = i64::try_from(FUZZY_COMMON_LIMIT + 1).unwrap_or(i64::MAX);
        for (idx, term) in quoted.iter().enumerate() {
            let rowids: Vec<i64> = limited
                .query_map(rusqlite::params![term, probe_limit], |r| r.get::<_, i64>(0))?
                .collect::<Result<_, _>>()?;
            if rowids.len() > FUZZY_COMMON_LIMIT {
                common.push(idx);
            } else {
                for id in rowids {
                    *hits.entry(id).or_insert(0) += 1;
                }
            }
        }
    }
    if !common.is_empty() {
        if common.len() >= min_hits {
            let mut full =
                conn.prepare("SELECT rowid FROM track_fts_tri WHERE track_fts_tri MATCH ?1;")?;
            for idx in &common {
                let mut rows = full.query([&quoted[*idx]])?;
                while let Some(row) = rows.next()? {
                    *hits.entry(row.get::<_, i64>(0)?).or_insert(0) += 1;
                }
            }
        } else if !hits.is_empty() {
            let ids: Vec<i64> = hits.keys().copied().collect();
            let ids_json = serde_json::to_string(&ids)
                .map_err(|e| AppError::Internal(format!("Failed to serialize fuzzy ids: {e}")))?;
            let mut stmt = conn.prepare(
                r#"
                SELECT id, COALESCE(title, ''), COALESCE(artist, ''), COALESCE(album, '')
                FROM track
                WHERE id IN (SELECT value FROM json_each(?1));
                "#,
            )?;
            let rows = stmt.query_map([ids_json], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            for row in rows {
                let (id, title, artist, album) = row?;
                let haystack = format!("{title}\u{1}{artist}\u{1}{album}").to_lowercase();
                let extra = common
                    .iter()
                    .filter(|idx| haystack.contains(trigrams[**idx].as_str()))
                    .count();
                if let Some(n) = hits.get_mut(&id) {
                    *n += extra;
                }
            }
        }
    }

    let mut candidates: Vec<(usize, i64)> = hits
        .into_iter()
        .filter(|(_, n)| *n >= min_hits)
        .map(|(id, n)| (n, id))
        .collect();
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    candidates.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    candidates.truncate(FUZZY_MAX_CANDIDATES);

    let ids: Vec<i64> = candidates.iter().map(|(_, id)| *id).collect();
    let ids_json = serde_json::to_string(&ids)
        .map_err(|e| AppError::Internal(format!("Failed to serialize fuzzy ids: {e}")))?;
    let mut stmt = conn.prepare(
        r#"
        SELECT rowid
        FROM track_fts_tri
        WHERE track_fts_tri MATCH ?1
          AND rowid IN (SELECT value FROM json_each(?2))
        ORDER BY bm25(track_fts_tri) ASC, rowid ASC;
        "#,
    )?;
    let rows = stmt.query_map(rusqlite::params![quoted.join(" OR "), ids_json], |r| {
        r.get::<_, i64>(0)
    })?;
    let mut by_bm25: HashMap<i64, usize> = HashMap::new();
    for (pos, row) in rows.enumerate() {
        by_bm25.insert(row?, pos);
    }
    candidates.sort_by_key(|(n, id)| {
        (
            std::cmp::Reverse(*n),
            by_bm25.get(id).copied().unwrap_or(usize::MAX),
        )
    });
    Ok(candidates.into_iter().map(|(_, id)| id).collect())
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
        rating: r.get(21)?,
    })
}

/// Modo de búsqueda resuelto para `tracks_query`.
enum SearchMode {
    None,
    Fts(String),
    Fuzzy(String),
}

/// Ejecuta la consulta filtrada, ordenada y paginada de la biblioteca de pistas.
/// Devuelve el total de pistas y cuántas están marcadas como favoritas en una sola consulta.
pub fn library_counts(conn: &Connection) -> AppResult<LibraryCounts> {
    conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(CASE WHEN favorite = 1 THEN 1 ELSE 0 END), 0) FROM track;",
        [],
        |r| {
            Ok(LibraryCounts {
                total: r.get(0)?,
                favorites: r.get(1)?,
            })
        },
    )
    .map_err(AppError::from)
}

pub fn tracks_query(conn: &Connection, params: &TracksQueryParams) -> AppResult<TracksQueryResult> {
    match tracks_query_inner(conn, params, false)? {
        QueryOutput::Rows(res) => Ok(res),
        QueryOutput::Ids(_) => Ok(TracksQueryResult {
            total: 0,
            items: Vec::new(),
        }),
    }
}

/// Igual que [`tracks_query`], pero devuelve únicamente los IDs ordenados (sin `artwork` JOIN ni
/// columnas de texto). Con `params.limit <= 0` devuelve todos los IDs coincidentes.
pub fn tracks_query_ids(conn: &Connection, params: &TracksQueryParams) -> AppResult<Vec<i64>> {
    match tracks_query_inner(conn, params, true)? {
        QueryOutput::Ids(ids) => Ok(ids),
        QueryOutput::Rows(_) => Ok(Vec::new()),
    }
}

enum QueryOutput {
    Rows(TracksQueryResult),
    Ids(Vec<i64>),
}

fn tracks_query_inner(
    conn: &Connection,
    params: &TracksQueryParams,
    ids_only: bool,
) -> AppResult<QueryOutput> {
    let fts_query = params.search.as_deref().and_then(escape_fts5_query);
    let first = match fts_query {
        Some(fts) => SearchMode::Fts(fts),
        None => SearchMode::None,
    };
    let is_fts = matches!(first, SearchMode::Fts(_));
    let result = tracks_query_with(conn, params, first, ids_only)?;

    // v3: sin resultados exactos y con `fuzzy`, reintenta con trigramas (búsqueda ≥ 3 caracteres).
    let is_empty = match &result {
        QueryOutput::Rows(r) => r.total == 0,
        QueryOutput::Ids(ids) => ids.is_empty(),
    };
    if is_fts && is_empty && params.fuzzy == Some(true) {
        if let Some(search) = params.search.as_deref() {
            if search.trim().chars().count() >= 3 {
                let ids = fuzzy_candidate_ids(conn, search)?;
                if !ids.is_empty() {
                    let ids_json = serde_json::to_string(&ids).map_err(|e| {
                        AppError::Internal(format!("Failed to serialize fuzzy ids: {e}"))
                    })?;
                    return tracks_query_with(conn, params, SearchMode::Fuzzy(ids_json), ids_only);
                }
            }
        }
    }
    Ok(result)
}

fn tracks_query_with(
    conn: &Connection,
    params: &TracksQueryParams,
    search: SearchMode,
    ids_only: bool,
) -> AppResult<QueryOutput> {
    let limit = params.limit.max(0);
    let offset = params.offset.max(0);
    let natural = natural_sort_enabled(conn, params.natural_sort);

    let mut where_clauses = Vec::new();
    let mut filter_params: SqlParams = Vec::new();
    let mut join_params: SqlParams = Vec::new();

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
                // Las reglas usan el alias `t`; dentro de la subconsulta se reescriben a `t_sub`
                // para no correlacionarlas con la consulta exterior.
                let sw = sw.replace("t.", "t_sub.");
                if let Some(lim) = rules.limit {
                    if lim > 0 {
                        let order = smart_order_sql(&rules, "t_sub", natural);
                        let subquery = format!(
                            "t.id IN (SELECT t_sub.id FROM track t_sub JOIN root ro ON t_sub.root_id = ro.id WHERE t_sub.missing = 0 AND {sw} ORDER BY {order} LIMIT {lim})"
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

    let (search_join, fuzzy_order) = match search {
        SearchMode::None => ("", false),
        SearchMode::Fts(fts) => {
            where_clauses.push("fts.track_fts MATCH ?".to_string());
            filter_params.push(Box::new(fts));
            ("JOIN track_fts fts ON fts.rowid = t.id", false)
        }
        SearchMode::Fuzzy(ids_json) => {
            join_params.push(Box::new(ids_json));
            ("JOIN json_each(?) fz ON fz.value = t.id", true)
        }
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
        // v3: también coincide con los artistas normalizados (`track_artist`), de modo que un
        // artista de "A feat. B" o "A; B" muestra sus pistas.
        where_clauses.push(
            "(COALESCE(NULLIF(TRIM(t.artist), ''), 'Artista desconocido') = ? COLLATE NOCASE \
             OR EXISTS (SELECT 1 FROM track_artist ta_f WHERE ta_f.track_id = t.id \
             AND ta_f.name = ? COLLATE NOCASE))"
                .to_string(),
        );
        filter_params.push(Box::new(art.clone()));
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

    // v3: género normalizado, rango de años, valoración mínima y solo ausentes.
    if let Some(ref genre) = params.genre {
        where_clauses.push(
            "EXISTS (SELECT 1 FROM track_genre tg_f WHERE tg_f.track_id = t.id AND tg_f.name = ? COLLATE NOCASE)"
                .to_string(),
        );
        filter_params.push(Box::new(genre.clone()));
    }
    if let Some(year_from) = params.year_from {
        where_clauses.push("t.year >= ?".to_string());
        filter_params.push(Box::new(year_from));
    }
    if let Some(year_to) = params.year_to {
        where_clauses.push("t.year <= ?".to_string());
        filter_params.push(Box::new(year_to));
    }
    if let Some(min_rating) = params.min_rating {
        where_clauses.push("t.rating >= ?".to_string());
        filter_params.push(Box::new(min_rating));
    }
    if params.missing_only == Some(true) {
        where_clauses.push("t.missing = 1".to_string());
    }

    let where_sql = if where_clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", where_clauses.join(" AND "))
    };

    // Orden de parámetros: los del JOIN de búsqueda difusa preceden a los del WHERE.
    let mut param_refs: Vec<&dyn rusqlite::types::ToSql> =
        join_params.iter().map(|b| b.as_ref()).collect();
    param_refs.extend(filter_params.iter().map(|b| b.as_ref()));

    let order_by = if let Some(sort_key) = params.sort {
        order_by_sql(sort_key, params.dir.unwrap_or(SortDir::Asc), "t", natural)
    } else if fuzzy_order {
        "CAST(fz.key AS INTEGER) ASC, t.id ASC".to_string()
    } else if params.playlist_id.is_some() && !is_smart_playlist {
        "pt.position ASC, t.id ASC".to_string()
    } else {
        "t.added_at DESC, t.id ASC".to_string()
    };

    if ids_only {
        let mut id_param_refs = param_refs;
        let limit_sql = if limit > 0 {
            id_param_refs.push(&limit);
            id_param_refs.push(&offset);
            "LIMIT ? OFFSET ?"
        } else {
            ""
        };
        let ids_sql = format!(
            "SELECT t.id FROM track t {search_join} {playlist_join} {where_sql} ORDER BY {order_by} {limit_sql};"
        );
        let mut stmt = conn.prepare(&ids_sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(&id_param_refs), |r| {
            r.get::<_, i64>(0)
        })?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        return Ok(QueryOutput::Ids(ids));
    }

    let count_sql =
        format!("SELECT COUNT(*) FROM track t {search_join} {playlist_join} {where_sql};");
    let total: i64 = conn.query_row(&count_sql, rusqlite::params_from_iter(&param_refs), |r| {
        r.get(0)
    })?;

    if total == 0 || limit == 0 {
        return Ok(QueryOutput::Rows(TracksQueryResult {
            total,
            items: Vec::new(),
        }));
    }

    let items_sql = if params.sort.is_some() {
        // Con orden explícito se pagina primero solo por ID (registros de ordenación pequeños,
        // relevante con la collation `NATURAL`, que no tiene índice) y después se leen las filas
        // completas de la página. El orden solo depende de columnas de `t`.
        format!(
            r#"
            SELECT {TRACK_ROW_COLUMNS}
            FROM (
                SELECT t.id AS page_id
                FROM track t
                {search_join}
                {playlist_join}
                {where_sql}
                ORDER BY {order_by}
                LIMIT ? OFFSET ?
            ) page
            JOIN track t ON t.id = page.page_id
            LEFT JOIN artwork a ON t.artwork_id = a.id
            ORDER BY {order_by};
            "#
        )
    } else {
        format!(
            r#"
            SELECT {TRACK_ROW_COLUMNS}
            FROM track t
            {search_join}
            LEFT JOIN artwork a ON t.artwork_id = a.id
            {playlist_join}
            {where_sql}
            ORDER BY {order_by}
            LIMIT ? OFFSET ?;
            "#
        )
    };

    let mut item_param_refs = param_refs;
    item_param_refs.push(&limit);
    item_param_refs.push(&offset);

    let mut stmt = conn.prepare(&items_sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(&item_param_refs), map_track_row)?;

    let mut items = Vec::new();
    for row in rows {
        items.push(row?);
    }

    Ok(QueryOutput::Rows(TracksQueryResult { total, items }))
}

// ---------------------------------------------------------------------------
// Detalle, enlaces y mutación de pistas
// ---------------------------------------------------------------------------

fn parse_replaygain_source(s: Option<String>) -> Option<ReplayGainSource> {
    match s.as_deref() {
        Some("tag") => Some(ReplayGainSource::Tag),
        Some("analyzed") => Some(ReplayGainSource::Analyzed),
        _ => None,
    }
}

/// Artistas normalizados de una pista ordenados por rol (`main`, `feat`, `album`) y posición.
pub fn get_track_artists(conn: &Connection, track_id: i64) -> AppResult<Vec<TrackArtist>> {
    let mut stmt = conn.prepare_cached(
        r#"
        SELECT name, role FROM track_artist
        WHERE track_id = ?1
        ORDER BY CASE role WHEN 'main' THEN 0 WHEN 'feat' THEN 1 ELSE 2 END, position ASC, name ASC;
        "#,
    )?;
    let rows = stmt.query_map([track_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (name, role) = row?;
        out.push(TrackArtist {
            name,
            role: normalize::parse_role(&role)?,
        });
    }
    Ok(out)
}

/// Géneros normalizados de una pista (orden alfabético).
pub fn get_track_genres(conn: &Connection, track_id: i64) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT name FROM track_genre WHERE track_id = ?1 ORDER BY name COLLATE NOCASE ASC;",
    )?;
    let rows = stmt.query_map([track_id], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Obtiene el detalle completo de una pista por su ID, incluyendo enlaces y metadatos técnicos.
pub fn get_track_detail(conn: &Connection, id: i64) -> AppResult<TrackDetail> {
    let detail_opt = conn
        .query_row(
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
                t.ctime,
                t.rating,
                t.skip_count,
                t.title_sort,
                t.artist_sort,
                t.album_sort,
                t.album_artist_sort,
                t.replaygain_source,
                t.loudness_lufs,
                t.eq_preset_id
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
                let custom_tags_raw: Option<String> = r.get(27)?;
                let waveform_bytes: Option<Vec<u8>> = r.get(28)?;
                let detail = TrackDetail {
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
                    missing: missing_int != 0,
                    size: r.get(19)?,
                    mtime: r.get(20)?,
                    ctime: r.get(30)?,
                    sample_rate: r.get(21)?,
                    bitrate: r.get(22)?,
                    codec: r.get(23)?,
                    replaygain_db: r.get(24)?,
                    // Se resuelve fuera del cierre (puede fallar con `AppError`).
                    root_kind: RootKind::Local,
                    links: Vec::new(),
                    notes: r.get(26)?,
                    custom_tags: Vec::new(),
                    waveform: waveform_bytes
                        .map(|bytes| bytes.into_iter().map(|b| b as f32 / 255.0).collect()),
                    resume_pos_ms: r.get(29)?,
                    rating: r.get(31)?,
                    skip_count: r.get(32)?,
                    title_sort: r.get(33)?,
                    artist_sort: r.get(34)?,
                    album_sort: r.get(35)?,
                    album_artist_sort: r.get(36)?,
                    replaygain_source: parse_replaygain_source(r.get(37)?),
                    loudness_lufs: r.get(38)?,
                    eq_preset_id: r.get(39)?,
                    artists: Vec::new(),
                    genres: Vec::new(),
                };
                Ok((detail, root_kind_str, custom_tags_raw))
            },
        )
        .optional()?;

    let Some((mut detail, root_kind_str, custom_tags_raw)) = detail_opt else {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    };

    detail.root_kind = parse_root_kind(&root_kind_str)?;

    let mut link_stmt = conn
        .prepare("SELECT platform, url FROM track_link WHERE track_id = ?1 ORDER BY rowid ASC;")?;
    let link_rows = link_stmt.query_map([id], |r| {
        Ok(TrackLink {
            platform: r.get(0)?,
            url: r.get(1)?,
        })
    })?;
    for l in link_rows {
        detail.links.push(l?);
    }

    detail.custom_tags = match custom_tags_raw {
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

    detail.artists = get_track_artists(conn, id)?;
    detail.genres = get_track_genres(conn, id)?;

    Ok(detail)
}

fn validate_rating(rating: Option<i32>) -> AppResult<()> {
    match rating {
        Some(v) if !(1..=5).contains(&v) => Err(AppError::InvalidInput(format!(
            "La valoración debe estar entre 1 y 5: {v}"
        ))),
        _ => Ok(()),
    }
}

/// Traduce un `TrackPatch` a cláusulas `SET` y parámetros (v2 + v3).
fn patch_set_clauses(patch: &TrackPatch) -> AppResult<(Vec<&'static str>, SqlParams)> {
    let mut set_clauses = Vec::new();
    let mut params: SqlParams = Vec::new();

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
    // v3
    if let Some(rating) = patch.rating {
        validate_rating(rating)?;
        set_clauses.push("rating = ?");
        params.push(Box::new(rating));
    }
    if let Some(ref v) = patch.title_sort {
        set_clauses.push("title_sort = ?");
        params.push(Box::new(v.clone()));
    }
    if let Some(ref v) = patch.artist_sort {
        set_clauses.push("artist_sort = ?");
        params.push(Box::new(v.clone()));
    }
    if let Some(ref v) = patch.album_sort {
        set_clauses.push("album_sort = ?");
        params.push(Box::new(v.clone()));
    }
    if let Some(ref v) = patch.album_artist_sort {
        set_clauses.push("album_artist_sort = ?");
        params.push(Box::new(v.clone()));
    }

    Ok((set_clauses, params))
}

/// `true` si el parche modifica campos que alimentan `track_artist`/`track_genre`.
fn patch_touches_normalized(patch: &TrackPatch) -> bool {
    patch.artist.is_some() || patch.album_artist.is_some() || patch.genre.is_some()
}

/// Actualiza metadatos editables de una pista usando un `TrackPatch`.
pub fn update_track_metadata(
    conn: &Connection,
    id: i64,
    patch: &TrackPatch,
) -> AppResult<TrackDetail> {
    let (set_clauses, mut params) = patch_set_clauses(patch)?;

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
    if patch_touches_normalized(patch) {
        let settings = get_settings(conn)?;
        normalize::refresh_track_artists_genres(conn, id, &settings)?;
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

    let (set_clauses, params) = patch_set_clauses(patch)?;

    if set_clauses.is_empty() {
        return Ok(0);
    }

    let tx = conn.transaction()?;
    let settings = get_settings(&tx)?;
    let refresh = patch_touches_normalized(patch);
    let sql = format!("UPDATE track SET {} WHERE id = ?;", set_clauses.join(", "));
    let mut stmt = tx.prepare(&sql)?;

    let mut updated_count = 0;
    for &id in ids {
        let mut row_params: Vec<&dyn rusqlite::types::ToSql> =
            params.iter().map(|b| b.as_ref()).collect();
        row_params.push(&id);
        let count = stmt.execute(rusqlite::params_from_iter(&row_params))?;
        if count > 0 && refresh {
            normalize::refresh_track_artists_genres(&tx, id, &settings)?;
        }
        updated_count += count;
    }

    drop(stmt);
    tx.commit()?;
    Ok(updated_count)
}

/// v3: asigna (1..5) o quita (`None`) la valoración de una pista.
pub fn set_track_rating(conn: &Connection, id: i64, rating: Option<i32>) -> AppResult<()> {
    validate_rating(rating)?;
    let rows = conn.execute(
        "UPDATE track SET rating = ?1 WHERE id = ?2;",
        rusqlite::params![rating, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    }
    Ok(())
}

/// v3: guarda el resultado del análisis EBU R128 (`loudness_lufs`, `replaygain_db` con referencia
/// -18 LUFS y `replaygain_source = 'analyzed'`). No escribe si la pista tiene ReplayGain de
/// etiquetas: `replaygain_source = 'tag'` o, en bases anteriores a v5, un `replaygain_db`
/// sin origen registrado. Devuelve `true` si se escribió.
pub fn set_track_loudness(conn: &Connection, id: i64, lufs: f64, gain_db: f64) -> AppResult<bool> {
    let source: Option<(Option<String>, Option<f64>)> = conn
        .query_row(
            "SELECT replaygain_source, replaygain_db FROM track WHERE id = ?1;",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((source, current_db)) = source else {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    };
    let from_tags = match source.as_deref() {
        Some("tag") => true,
        Some(_) => false,
        None => current_db.is_some(),
    };
    if from_tags {
        return Ok(false);
    }
    conn.execute(
        r#"
        UPDATE track
        SET loudness_lufs = ?1, replaygain_db = ?2, replaygain_source = 'analyzed'
        WHERE id = ?3 AND (replaygain_source IS NULL OR replaygain_source <> 'tag');
        "#,
        rusqlite::params![lufs, gain_db, id],
    )?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// Vistas v3: géneros, años, duplicados y limpieza
// ---------------------------------------------------------------------------

/// Resumen de la vista Géneros (desde `track_genre`, pistas disponibles).
pub fn list_genres(conn: &Connection) -> AppResult<Vec<GenreSummary>> {
    let mut stmt = conn.prepare(
        r#"
        WITH grp AS (
            SELECT
                MIN(g.name) AS genre,
                COUNT(DISTINCT t.id) AS track_count,
                COALESCE(SUM(t.duration_ms), 0) AS duration_ms
            FROM track_genre g
            JOIN track t ON t.id = g.track_id
            WHERE t.missing = 0
            GROUP BY g.name COLLATE NOCASE
        )
        SELECT
            grp.genre,
            grp.track_count,
            grp.duration_ms,
            (
                SELECT a2.cache_path
                FROM track_genre g2
                JOIN track t2 ON t2.id = g2.track_id
                JOIN artwork a2 ON a2.id = t2.artwork_id
                WHERE g2.name = grp.genre COLLATE NOCASE AND t2.missing = 0
                ORDER BY t2.play_count DESC, t2.id ASC
                LIMIT 1
            ) AS artwork_path
        FROM grp
        ORDER BY grp.genre COLLATE NOCASE ASC;
        "#,
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(GenreSummary {
            genre: r.get(0)?,
            track_count: r.get(1)?,
            duration_ms: r.get(2)?,
            artwork_path: r.get(3)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Resumen de la vista Años/Décadas (años ascendentes; pistas sin año al final).
pub fn list_years(conn: &Connection) -> AppResult<Vec<YearSummary>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT
            t.year,
            CASE WHEN t.year IS NULL THEN NULL ELSE (t.year / 10) * 10 END AS decade,
            COUNT(*) AS track_count,
            COALESCE(SUM(t.duration_ms), 0) AS duration_ms
        FROM track t
        WHERE t.missing = 0
        GROUP BY t.year
        ORDER BY t.year IS NULL ASC, t.year ASC;
        "#,
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(YearSummary {
            year: r.get(0)?,
            decade: r.get(1)?,
            track_count: r.get(2)?,
            duration_ms: r.get(3)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Normaliza texto para comparar duplicados: minúsculas, espacios colapsados y recortados.
fn normalize_dup_text(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Tolerancia de duración para duplicados por metadatos (±2 s).
const DUPLICATE_DURATION_TOLERANCE_MS: i64 = 2000;

/// Busca pistas duplicadas (`ipc.md` §2.3) entre las disponibles:
/// - `metadata`: mismo título y artista normalizados y duración ±2 s (agrupación encadenada);
/// - `fileSize`: mismo tamaño y misma duración.
///
/// Cada grupo tiene ≥ 2 IDs ordenados; un grupo `fileSize` idéntico a uno `metadata` se omite.
pub fn find_duplicates(conn: &Connection) -> AppResult<Vec<DuplicateGroup>> {
    let mut stmt = conn.prepare(
        "SELECT id, title, artist, duration_ms, size FROM track WHERE missing = 0 ORDER BY id ASC;",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;

    let mut by_meta: HashMap<(String, String), Vec<(i64, i64)>> = HashMap::new();
    let mut by_size: HashMap<(i64, Option<i64>), Vec<i64>> = HashMap::new();
    for row in rows {
        let (id, title, artist, duration, size) = row?;
        let title_n = normalize_dup_text(title.as_deref().unwrap_or(""));
        if !title_n.is_empty() {
            if let Some(d) = duration {
                let artist_n = normalize_dup_text(artist.as_deref().unwrap_or(""));
                by_meta
                    .entry((title_n, artist_n))
                    .or_default()
                    .push((d, id));
            }
        }
        if size > 0 {
            by_size.entry((size, duration)).or_default().push(id);
        }
    }

    let mut groups: Vec<DuplicateGroup> = Vec::new();
    for (_, mut items) in by_meta {
        if items.len() < 2 {
            continue;
        }
        items.sort_unstable();
        let mut current: Vec<i64> = Vec::new();
        let mut last_duration: Option<i64> = None;
        for (d, id) in items {
            match last_duration {
                Some(prev) if d - prev <= DUPLICATE_DURATION_TOLERANCE_MS => current.push(id),
                _ => {
                    if current.len() >= 2 {
                        current.sort_unstable();
                        groups.push(DuplicateGroup {
                            reason: DuplicateReason::Metadata,
                            track_ids: std::mem::take(&mut current),
                        });
                    }
                    current = vec![id];
                }
            }
            last_duration = Some(d);
        }
        if current.len() >= 2 {
            current.sort_unstable();
            groups.push(DuplicateGroup {
                reason: DuplicateReason::Metadata,
                track_ids: current,
            });
        }
    }

    for (_, mut ids) in by_size {
        if ids.len() < 2 {
            continue;
        }
        ids.sort_unstable();
        let already = groups.iter().any(|g| g.track_ids == ids);
        if !already {
            groups.push(DuplicateGroup {
                reason: DuplicateReason::FileSize,
                track_ids: ids,
            });
        }
    }

    groups.sort_by(|a, b| {
        a.track_ids
            .first()
            .cmp(&b.track_ids.first())
            .then_with(|| (a.reason as u8).cmp(&(b.reason as u8)))
    });
    Ok(groups)
}

/// Borra pistas ausentes (`missing = 1`). Con `ids = None` borra todas; con una lista solo las
/// indicadas que sigan ausentes. Devuelve las filas borradas.
pub fn purge_missing(conn: &Connection, ids: Option<&[i64]>) -> AppResult<usize> {
    let rows = match ids {
        None => conn.execute("DELETE FROM track WHERE missing = 1;", [])?,
        Some([]) => 0,
        Some(list) => {
            let ids_json = serde_json::to_string(list)
                .map_err(|e| AppError::Internal(format!("Failed to serialize ids: {e}")))?;
            conn.execute(
                "DELETE FROM track WHERE missing = 1 AND id IN (SELECT value FROM json_each(?1));",
                [ids_json],
            )?
        }
    };
    Ok(rows)
}

/// Quita pistas de la biblioteca (estén o no presentes en disco) sin tocar nunca los archivos.
///
/// Las filas dependientes (`playlist_track`, `play_event`, `track_artist`, `track_genre`,
/// `track_link`, `bookmark`) se eliminan por `ON DELETE CASCADE`. Devuelve las filas borradas.
pub fn remove_tracks(conn: &Connection, ids: &[i64]) -> AppResult<usize> {
    if ids.is_empty() {
        return Ok(0);
    }
    let ids_json = serde_json::to_string(ids)
        .map_err(|e| AppError::Internal(format!("Failed to serialize ids: {e}")))?;
    let rows = conn.execute(
        "DELETE FROM track WHERE id IN (SELECT value FROM json_each(?1));",
        [ids_json],
    )?;
    Ok(rows)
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

/// Registra una escucha completa (envoltorio de [`repo_stats::record_listen`] con `skipped = false`).
pub fn record_play_event(
    conn: &Connection,
    track_id: i64,
    played_at: i64,
    listened_ms: i64,
) -> AppResult<()> {
    repo_stats::record_listen(conn, track_id, played_at, listened_ms, false)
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
