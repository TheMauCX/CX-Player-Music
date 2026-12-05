//! Repositorio SQLite para la cola e historial de descargas (`download`, esquema v6 — WP53).

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{AppError, AppResult};
use crate::state::{DownloadItem, DownloadStatus};

/// Registro completo de una fila en la tabla `download`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRecord {
    pub id: i64,
    pub url: String,
    pub title: Option<String>,
    pub status: DownloadStatus,
    pub dest_dir: Option<String>,
    pub playlist_id: Option<i64>,
    pub file_path: Option<String>,
    pub track_id: Option<i64>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

impl DownloadRecord {
    /// Convierte el registro persistido al DTO de IPC (`DownloadItem`), adjuntando el progreso en vivo.
    pub fn to_item(
        &self,
        percent: Option<f32>,
        speed_bps: Option<u64>,
        eta_s: Option<u64>,
    ) -> DownloadItem {
        let effective_percent = match self.status {
            DownloadStatus::Done => Some(100.0),
            _ => percent,
        };
        DownloadItem {
            id: self.id,
            url: self.url.clone(),
            title: self.title.clone(),
            status: self.status,
            percent: effective_percent,
            speed_bps,
            eta_s,
            track_id: self.track_id,
            error_message: self.error_message.clone(),
            created_at: self.created_at,
        }
    }
}

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn status_to_str(status: DownloadStatus) -> &'static str {
    match status {
        DownloadStatus::Queued => "queued",
        DownloadStatus::Probing => "probing",
        DownloadStatus::Downloading => "downloading",
        DownloadStatus::Processing => "processing",
        DownloadStatus::Done => "done",
        DownloadStatus::Error => "error",
        DownloadStatus::Cancelled => "cancelled",
    }
}

pub fn status_from_str(raw: &str) -> AppResult<DownloadStatus> {
    match raw {
        "queued" => Ok(DownloadStatus::Queued),
        "probing" => Ok(DownloadStatus::Probing),
        "downloading" => Ok(DownloadStatus::Downloading),
        "processing" => Ok(DownloadStatus::Processing),
        "done" => Ok(DownloadStatus::Done),
        "error" => Ok(DownloadStatus::Error),
        "cancelled" => Ok(DownloadStatus::Cancelled),
        other => Err(AppError::Db(format!(
            "Estado de descarga desconocido en SQLite: '{other}'"
        ))),
    }
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadRecord> {
    let status_str: String = row.get(3)?;
    let status = status_from_str(&status_str).unwrap_or(DownloadStatus::Error);
    Ok(DownloadRecord {
        id: row.get(0)?,
        url: row.get(1)?,
        title: row.get(2)?,
        status,
        dest_dir: row.get(4)?,
        playlist_id: row.get(5)?,
        file_path: row.get(6)?,
        track_id: row.get(7)?,
        error_message: row.get(8)?,
        created_at: row.get(9)?,
        finished_at: row.get(10)?,
    })
}

/// Inserta una nueva descarga en estado `queued` y devuelve el registro creado.
pub fn insert_download(
    conn: &Connection,
    url: &str,
    title: Option<&str>,
    dest_dir: Option<&str>,
    playlist_id: Option<i64>,
) -> AppResult<DownloadRecord> {
    let created_at = now_unix_secs();
    conn.execute(
        "INSERT INTO download (url, title, status, dest_dir, playlist_id, created_at)
         VALUES (?1, ?2, 'queued', ?3, ?4, ?5);",
        params![url, title, dest_dir, playlist_id, created_at],
    )?;
    let id = conn.last_insert_rowid();
    get_download(conn, id)
}

/// Obtiene una descarga por su `id`.
pub fn get_download(conn: &Connection, id: i64) -> AppResult<DownloadRecord> {
    conn.query_row(
        "SELECT id, url, title, status, dest_dir, playlist_id, file_path, track_id,
                error_message, created_at, finished_at
         FROM download
         WHERE id = ?1;",
        [id],
        row_to_record,
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("Descarga {id} no encontrada")))
}

/// Lista todas las descargas ordenadas por `created_at DESC, id DESC`.
pub fn list_downloads(conn: &Connection) -> AppResult<Vec<DownloadRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, url, title, status, dest_dir, playlist_id, file_path, track_id,
                error_message, created_at, finished_at
         FROM download
         ORDER BY created_at DESC, id DESC;",
    )?;
    let mapped = stmt.query_map([], row_to_record)?;
    let mut out = Vec::new();
    for row in mapped {
        out.push(row?);
    }
    Ok(out)
}

/// Actualiza estado, mensaje de error y fecha de fin de una descarga.
pub fn update_status(
    conn: &Connection,
    id: i64,
    status: DownloadStatus,
    error_message: Option<&str>,
    finished_at: Option<i64>,
) -> AppResult<()> {
    let updated = conn.execute(
        "UPDATE download
         SET status = ?1, error_message = ?2, finished_at = ?3
         WHERE id = ?4;",
        params![status_to_str(status), error_message, finished_at, id],
    )?;
    if updated == 0 {
        return Err(AppError::NotFound(format!("Descarga {id} no encontrada")));
    }
    Ok(())
}

/// Actualiza el título detectado de una descarga.
pub fn update_title(conn: &Connection, id: i64, title: Option<&str>) -> AppResult<()> {
    conn.execute(
        "UPDATE download SET title = ?1 WHERE id = ?2;",
        params![title, id],
    )?;
    Ok(())
}

/// Marca una descarga como completada (`done`) con su archivo final, pista importada y título.
pub fn mark_done(
    conn: &Connection,
    id: i64,
    file_path: &str,
    track_id: Option<i64>,
    title: Option<&str>,
) -> AppResult<()> {
    let finished_at = now_unix_secs();
    let updated = conn.execute(
        "UPDATE download
         SET status = 'done',
             file_path = ?1,
             track_id = ?2,
             title = COALESCE(?3, title),
             error_message = NULL,
             finished_at = ?4
         WHERE id = ?5;",
        params![file_path, track_id, title, finished_at, id],
    )?;
    if updated == 0 {
        return Err(AppError::NotFound(format!("Descarga {id} no encontrada")));
    }
    Ok(())
}

/// Reencola una descarga en estado `error` o `cancelled` (deja `status = 'queued'`).
pub fn reset_for_retry(conn: &Connection, id: i64) -> AppResult<DownloadRecord> {
    let existing = get_download(conn, id)?;
    if !matches!(
        existing.status,
        DownloadStatus::Error | DownloadStatus::Cancelled
    ) {
        return Err(AppError::InvalidInput(format!(
            "Solo se pueden reintentar descargas con error o canceladas (estado actual: {})",
            status_to_str(existing.status)
        )));
    }
    conn.execute(
        "UPDATE download
         SET status = 'queued',
             file_path = NULL,
             track_id = NULL,
             error_message = NULL,
             finished_at = NULL
         WHERE id = ?1;",
        [id],
    )?;
    get_download(conn, id)
}

/// Elimina del historial únicamente las filas en estados terminales (`done`, `error`, `cancelled`).
/// Nunca borra archivos del disco ni pistas de la biblioteca.
pub fn clear_history(conn: &Connection) -> AppResult<usize> {
    let deleted = conn.execute(
        "DELETE FROM download WHERE status IN ('done', 'error', 'cancelled');",
        [],
    )?;
    Ok(deleted)
}

/// Al arrancar la app, marca como `cancelled` cualquier descarga que quedara en un estado activo
/// (`queued`, `probing`, `downloading`, `processing`) de una sesión anterior interrumpida.
pub fn recover_interrupted(conn: &Connection) -> AppResult<usize> {
    let finished_at = now_unix_secs();
    let updated = conn.execute(
        "UPDATE download
         SET status = 'cancelled',
             error_message = COALESCE(error_message, 'Interrumpida al cerrar la aplicación'),
             finished_at = COALESCE(finished_at, ?1)
         WHERE status IN ('queued', 'probing', 'downloading', 'processing');",
        [finished_at],
    )?;
    Ok(updated)
}
