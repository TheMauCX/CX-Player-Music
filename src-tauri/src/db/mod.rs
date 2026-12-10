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
pub mod normalize;
pub mod repo_downloads;
pub mod repo_extras;
pub mod repo_playlists;
pub mod repo_stats;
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

/// Configura los pragmas obligatorios de cada conexión (`schema.sql`) y registra la
/// *collation* `NATURAL` (orden natural v3).
fn configure_connection(conn: &Connection, is_writer: bool) -> AppResult<()> {
    normalize::register_natural_collation(conn)?;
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

/// Columnas v5 (Fase 7) de `track`, tal cual `docs/contracts/schema.sql`.
const TRACK_V5_COLUMNS: [(&str, &str); 10] = [
    (
        "rating",
        "INTEGER CHECK(rating IS NULL OR rating BETWEEN 1 AND 5)",
    ),
    ("skip_count", "INTEGER NOT NULL DEFAULT 0"),
    ("title_sort", "TEXT"),
    ("artist_sort", "TEXT"),
    ("album_sort", "TEXT"),
    ("album_artist_sort", "TEXT"),
    (
        "replaygain_source",
        "TEXT CHECK(replaygain_source IS NULL OR replaygain_source IN ('tag', 'analyzed'))",
    ),
    ("loudness_lufs", "REAL"),
    ("moodbar", "BLOB"),
    (
        "eq_preset_id",
        "INTEGER REFERENCES eq_preset(id) ON DELETE SET NULL",
    ),
];

/// Aplica las migraciones hasta dejar `PRAGMA user_version` en 6.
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
    if version < 5 {
        migrate_v4_to_v5(conn)?;
    }
    if version < 6 {
        migrate_v5_to_v6(conn)?;
    }
    repo_extras::seed_builtin_eq_presets(conn)?;
    // Reparación de datos (no cambia el esquema): rutas verbatim de descargas antiguas.
    repo_tracks::repair_verbatim_paths(conn)?;
    Ok(())
}

/// Migración v4 → v5 (WP40), atómica: `ADD COLUMN` + `CREATE … IF NOT EXISTS` del bloque v5,
/// *backfill* de `track_artist`/`track_genre`, reconstrucción de `track_fts_tri` y
/// `PRAGMA user_version = 5`. Si falla, la base queda en v4 y se reintenta al abrir.
fn migrate_v4_to_v5(conn: &Connection) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    for (column, col_type) in TRACK_V5_COLUMNS {
        add_column_if_missing(&tx, "track", column, col_type)?;
    }
    add_column_if_missing(
        &tx,
        "play_event",
        "skipped",
        "INTEGER NOT NULL DEFAULT 0 CHECK(skipped IN (0, 1))",
    )?;
    // Todo el esquema es `IF NOT EXISTS`: crea solo las tablas, índices y triggers que falten.
    tx.execute_batch(SCHEMA_SQL)?;

    let settings = repo_tracks::get_settings(&tx)?;
    normalize::backfill_all(&tx, &settings)?;
    tx.execute_batch(
        "INSERT INTO track_fts_tri(track_fts_tri) VALUES('rebuild');
PRAGMA user_version = 5;",
    )?;
    tx.commit()?;
    Ok(())
}

/// Tabla e índices v6 (Fase 8, WP53): cola e historial persistente de descargas con yt-dlp.
const DOWNLOADS_V6_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS download (
  id INTEGER PRIMARY KEY,
  url TEXT NOT NULL,
  title TEXT,
  status TEXT NOT NULL CHECK(status IN ('queued', 'probing', 'downloading', 'processing', 'done', 'error', 'cancelled')),
  dest_dir TEXT,
  playlist_id INTEGER REFERENCES playlist(id) ON DELETE SET NULL,
  file_path TEXT,
  track_id INTEGER REFERENCES track(id) ON DELETE SET NULL,
  error_message TEXT,
  created_at INTEGER NOT NULL,
  finished_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_download_status ON download(status);
CREATE INDEX IF NOT EXISTS idx_download_created_at ON download(created_at DESC);
PRAGMA user_version = 6;
"#;

/// Migración v5 → v6 (WP53), atómica: crea la tabla `download` y sus índices sin alterar tablas previas.
fn migrate_v5_to_v6(conn: &Connection) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(DOWNLOADS_V6_SQL)?;
    tx.commit()?;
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
    let mut table_exists = false;
    while let Some(row) = rows.next()? {
        table_exists = true;
        let name: String = row.get(1)?;
        if name.eq_ignore_ascii_case(column) {
            exists = true;
            break;
        }
    }
    // Si la tabla aún no existe, `SCHEMA_SQL` la creará ya con la columna.
    if table_exists && !exists {
        let alter_sql = format!("ALTER TABLE {table} ADD COLUMN {column} {col_type};");
        conn.execute(&alter_sql, [])?;
    }
    Ok(())
}
