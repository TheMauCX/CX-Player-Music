//! Módulo de base de datos SQLite y repositorios de CX Player.
//!
//! Configura la conexión a SQLite en modo WAL, aplica migraciones automáticas
//! gobernadas por `PRAGMA user_version` y proporciona un pool thread-safe
//! con escritor exclusivo y lector dedicado.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use rusqlite::{Connection, OpenFlags};

use crate::error::{AppError, AppResult};

pub mod backup;
pub mod repo_playlists;
pub mod repo_tracks;

#[cfg(test)]
mod tests;

/// Esquema SQL congelado de la base de datos (`docs/contracts/schema.sql`).
pub const SCHEMA_SQL: &str = include_str!("../../../docs/contracts/schema.sql");

static MEM_COUNTER: AtomicU64 = AtomicU64::new(0);

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        AppError::Db(err.to_string())
    }
}

/// Contenedor thread-safe de conexiones a SQLite con escritor exclusivo y lector dedicado.
pub struct Db {
    writer: Mutex<Connection>,
    reader: Mutex<Connection>,
}

impl Db {
    /// Abre o crea la base de datos en archivo en la ruta especificada.
    pub fn open(path: impl AsRef<Path>) -> AppResult<Self> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }

        let writer = Connection::open(path_ref)?;
        configure_connection(&writer, true)?;
        apply_migrations(&writer)?;

        let reader = Connection::open_with_flags(
            path_ref,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        configure_connection(&reader, false)?;

        Ok(Self {
            writer: Mutex::new(writer),
            reader: Mutex::new(reader),
        })
    }

    /// Abre una base de datos SQLite en memoria para tests con caché compartida entre escritor y lector.
    pub fn open_in_memory() -> AppResult<Self> {
        let id = MEM_COUNTER.fetch_add(1, Ordering::Relaxed);
        let uri = format!("file:mem_cx_{id}?mode=memory&cache=shared");
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI;

        let writer = Connection::open_with_flags(&uri, flags)?;
        configure_connection(&writer, true)?;
        apply_migrations(&writer)?;

        let reader = Connection::open_with_flags(&uri, flags)?;
        configure_connection(&reader, false)?;

        Ok(Self {
            writer: Mutex::new(writer),
            reader: Mutex::new(reader),
        })
    }

    /// Ejecuta una operación de escritura (o transacción) garantizando acceso exclusivo al escritor.
    pub fn write<F, R>(&self, f: F) -> AppResult<R>
    where
        F: FnOnce(&mut Connection) -> AppResult<R>,
    {
        let mut conn = self
            .writer
            .lock()
            .map_err(|e| AppError::Db(format!("Writer lock poisoned: {e}")))?;
        f(&mut conn)
    }

    /// Ejecuta una operación de lectura mediante la conexión dedicada de lectura.
    pub fn read<F, R>(&self, f: F) -> AppResult<R>
    where
        F: FnOnce(&Connection) -> AppResult<R>,
    {
        let conn = self
            .reader
            .lock()
            .map_err(|e| AppError::Db(format!("Reader lock poisoned: {e}")))?;
        f(&conn)
    }
}

/// Configura los pragmas obligatorios de cada conexión (`schema.sql`).
fn configure_connection(conn: &Connection, is_writer: bool) -> AppResult<()> {
    if is_writer {
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA synchronous = NORMAL;
            PRAGMA busy_timeout = 5000;
            "#,
        )?;
    } else {
        conn.execute_batch(
            r#"
            PRAGMA foreign_keys = ON;
            PRAGMA synchronous = NORMAL;
            PRAGMA busy_timeout = 5000;
            "#,
        )?;
    }
    Ok(())
}

/// Tablas de portadas propias de álbum y artista (esquema v3), idempotentes.
const COVERS_V3_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS album_cover (
  album TEXT PRIMARY KEY,
  artwork_id INTEGER NOT NULL REFERENCES artwork(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS artist_cover (
  artist TEXT PRIMARY KEY,
  artwork_id INTEGER NOT NULL REFERENCES artwork(id) ON DELETE CASCADE
);
"#;

/// Aplica las migraciones hasta dejar `PRAGMA user_version` en 4.
pub(crate) fn apply_migrations(conn: &Connection) -> AppResult<()> {
    let version: i32 = conn.query_row("PRAGMA user_version;", [], |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(SCHEMA_SQL)?;
    } else if version == 1 {
        add_column_if_missing(conn, "track", "notes", "TEXT")?;
        add_column_if_missing(conn, "track", "custom_tags", "TEXT")?;
        add_column_if_missing(conn, "track", "resume_pos_ms", "INTEGER")?;
        add_column_if_missing(conn, "track", "lyrics_txt", "TEXT")?;
        add_column_if_missing(conn, "track", "lyrics_lrc", "TEXT")?;
        add_column_if_missing(conn, "playlist", "folder_name", "TEXT")?;
    }
    if version < 3 {
        conn.execute_batch(COVERS_V3_SQL)?;
    }
    if version < 4 {
        // v4: fecha de creación del archivo (`ctime`, segundos Unix) para ordenar y filtrar.
        add_column_if_missing(conn, "track", "ctime", "INTEGER")?;
        conn.execute_batch("PRAGMA user_version = 4;")?;
    }
    Ok(())
}

fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    col_type: &str,
) -> AppResult<()> {
    let pragma_sql = format!("PRAGMA table_info({table});");
    let mut stmt = conn.prepare(&pragma_sql)?;
    let mut rows = stmt.query([])?;
    let mut exists = false;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name.eq_ignore_ascii_case(column) {
            exists = true;
            break;
        }
    }
    if !exists {
        let alter_sql = format!("ALTER TABLE {table} ADD COLUMN {column} {col_type};");
        conn.execute(&alter_sql, [])?;
    }
    Ok(())
}
