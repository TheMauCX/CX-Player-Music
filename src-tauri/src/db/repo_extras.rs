//! Repositorio v3 (Fase 7): presets de ecualizador, marcadores y cola de scrobbling.

use rusqlite::{Connection, OptionalExtension};

use crate::error::{AppError, AppResult};
use crate::state::{Bookmark, EqBand, EqBandKind, EqPreset, EqPresetInput, EqPresetSource};

fn now_timestamp() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn track_exists(conn: &Connection, track_id: i64) -> AppResult<bool> {
    Ok(conn
        .query_row("SELECT 1 FROM track WHERE id = ?1;", [track_id], |_| Ok(()))
        .optional()?
        .is_some())
}

// ---------------------------------------------------------------------------
// Presets de ecualizador (`eq_preset`)
// ---------------------------------------------------------------------------

/// Número máximo de bandas por preset (`ipc.md` §2.10).
pub const MAX_EQ_BANDS: usize = 10;

/// Frecuencias centrales (Hz) de los presets `builtin`: ecualizador gráfico ISO de 10 bandas
/// (filtros `peaking`, Q = 1.41, ~1 octava).
const BUILTIN_FREQS_HZ: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
const BUILTIN_Q: f32 = 1.41;

/// Presets `builtin` sembrados de forma idempotente: `(nombre, preamp dB, ganancias dB por banda)`.
///
/// | Preset   | Preamp | 31 | 62 | 125 | 250 | 500 | 1k | 2k | 4k | 8k | 16k |
/// |----------|-------:|---:|---:|----:|----:|----:|---:|---:|---:|---:|----:|
/// | Plano    |      0 |  0 |  0 |   0 |   0 |   0 |  0 |  0 |  0 |  0 |   0 |
/// | Graves + |     -6 |  6 |  5 |   4 |   2 |   0 |  0 |  0 |  0 |  0 |   0 |
/// | Agudos + |     -6 |  0 |  0 |   0 |   0 |   0 |  0 |  2 |  4 |  5 |   6 |
/// | Voz      |     -4 | -3 | -2 |  -1 |   0 |   2 |  4 |  4 |  2 |  0 |  -1 |
/// | Loudness |     -6 |  6 |  4 |   2 |   0 |  -1 | -1 |  0 |  2 |  4 |   5 |
///
/// El preamp negativo compensa la ganancia máxima para evitar recortes.
const BUILTIN_PRESETS: [(&str, f32, [f32; 10]); 5] = [
    ("Plano", 0.0, [0.0; 10]),
    (
        "Graves +",
        -6.0,
        [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ),
    (
        "Agudos +",
        -6.0,
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 5.0, 6.0],
    ),
    (
        "Voz",
        -4.0,
        [-3.0, -2.0, -1.0, 0.0, 2.0, 4.0, 4.0, 2.0, 0.0, -1.0],
    ),
    (
        "Loudness",
        -6.0,
        [6.0, 4.0, 2.0, 0.0, -1.0, -1.0, 0.0, 2.0, 4.0, 5.0],
    ),
];

/// Nombres de los presets `builtin`, en orden de siembra.
pub fn builtin_preset_names() -> Vec<&'static str> {
    BUILTIN_PRESETS.iter().map(|(name, _, _)| *name).collect()
}

fn builtin_bands(gains: &[f32; 10]) -> Vec<EqBand> {
    BUILTIN_FREQS_HZ
        .iter()
        .zip(gains.iter())
        .map(|(&freq_hz, &gain_db)| EqBand {
            kind: EqBandKind::Peaking,
            freq_hz,
            gain_db,
            q: BUILTIN_Q,
        })
        .collect()
}

const fn source_to_str(source: EqPresetSource) -> &'static str {
    match source {
        EqPresetSource::Builtin => "builtin",
        EqPresetSource::User => "user",
        EqPresetSource::Autoeq => "autoeq",
    }
}

fn parse_source(s: &str) -> AppResult<EqPresetSource> {
    match s {
        "builtin" => Ok(EqPresetSource::Builtin),
        "user" => Ok(EqPresetSource::User),
        "autoeq" => Ok(EqPresetSource::Autoeq),
        other => Err(AppError::Db(format!("Invalid eq preset source: {other}"))),
    }
}

fn bands_to_json(bands: &[EqBand]) -> AppResult<String> {
    serde_json::to_string(bands)
        .map_err(|e| AppError::Internal(format!("Failed to serialize EQ bands: {e}")))
}

/// Siembra (idempotente) los presets `builtin`. No sobrescribe presets existentes con el mismo nombre.
pub fn seed_builtin_eq_presets(conn: &Connection) -> AppResult<()> {
    let now = now_timestamp();
    let mut stmt = conn.prepare(
        r#"
        INSERT INTO eq_preset (name, preamp_db, bands_json, source, created_at)
        VALUES (?1, ?2, ?3, 'builtin', ?4)
        ON CONFLICT(name) DO NOTHING;
        "#,
    )?;
    for (name, preamp, gains) in &BUILTIN_PRESETS {
        let json = bands_to_json(&builtin_bands(gains))?;
        stmt.execute(rusqlite::params![name, f64::from(*preamp), json, now])?;
    }
    Ok(())
}

/// Valida nombre, preamp y bandas de un preset (`ipc.md` §2.10).
pub fn validate_eq_preset_input(input: &EqPresetInput) -> AppResult<()> {
    if input.name.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "El nombre del preset no puede estar vacío".to_string(),
        ));
    }
    if !(-24.0..=12.0).contains(&input.preamp_db) {
        return Err(AppError::InvalidInput(format!(
            "Preamp fuera de rango (-24..12 dB): {}",
            input.preamp_db
        )));
    }
    if input.bands.len() > MAX_EQ_BANDS {
        return Err(AppError::InvalidInput(format!(
            "Máximo {MAX_EQ_BANDS} bandas por preset"
        )));
    }
    for band in &input.bands {
        if !(20.0..=20000.0).contains(&band.freq_hz)
            || !(-24.0..=24.0).contains(&band.gain_db)
            || !(0.1..=10.0).contains(&band.q)
        {
            return Err(AppError::InvalidInput(format!(
                "Banda de ecualizador fuera de rango: {band:?}"
            )));
        }
    }
    Ok(())
}

fn map_preset(r: &rusqlite::Row) -> rusqlite::Result<(i64, String, f64, String, String, i64)> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

fn build_preset(raw: (i64, String, f64, String, String, i64)) -> AppResult<EqPreset> {
    let (id, name, preamp_db, bands_json, source, created_at) = raw;
    let bands: Vec<EqBand> = serde_json::from_str(&bands_json)
        .map_err(|e| AppError::Db(format!("Invalid bands_json for preset {id}: {e}")))?;
    Ok(EqPreset {
        id,
        name,
        preamp_db: preamp_db as f32,
        bands,
        source: parse_source(&source)?,
        created_at,
    })
}

/// Lista los presets: primero los `builtin` (orden de siembra) y después el resto por nombre.
pub fn list_eq_presets(conn: &Connection) -> AppResult<Vec<EqPreset>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, name, preamp_db, bands_json, source, created_at
        FROM eq_preset
        ORDER BY CASE source WHEN 'builtin' THEN 0 ELSE 1 END,
                 CASE source WHEN 'builtin' THEN id ELSE 0 END,
                 name COLLATE NOCASE ASC, id ASC;
        "#,
    )?;
    let rows = stmt.query_map([], map_preset)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(build_preset(row?)?);
    }
    Ok(out)
}

/// Obtiene un preset por ID.
pub fn get_eq_preset(conn: &Connection, id: i64) -> AppResult<EqPreset> {
    let raw = conn
        .query_row(
            "SELECT id, name, preamp_db, bands_json, source, created_at FROM eq_preset WHERE id = ?1;",
            [id],
            map_preset,
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("EQ preset with id {id} not found")))?;
    build_preset(raw)
}

fn map_unique_name_error(err: rusqlite::Error, name: &str) -> AppError {
    match err {
        rusqlite::Error::SqliteFailure(e, _)
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            AppError::InvalidInput(format!("Ya existe un preset llamado \"{name}\""))
        }
        other => AppError::from(other),
    }
}

/// Crea un preset nuevo con el origen indicado (`user` o `autoeq`; `builtin` no se admite).
pub fn create_eq_preset(
    conn: &Connection,
    input: &EqPresetInput,
    source: EqPresetSource,
) -> AppResult<EqPreset> {
    validate_eq_preset_input(input)?;
    if source == EqPresetSource::Builtin {
        return Err(AppError::InvalidInput(
            "No se pueden crear presets builtin".to_string(),
        ));
    }
    let name = input.name.trim();
    let json = bands_to_json(&input.bands)?;
    let id: i64 = conn
        .query_row(
            r#"
            INSERT INTO eq_preset (name, preamp_db, bands_json, source, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            RETURNING id;
            "#,
            rusqlite::params![
                name,
                f64::from(input.preamp_db),
                json,
                source_to_str(source),
                now_timestamp()
            ],
            |r| r.get(0),
        )
        .map_err(|e| map_unique_name_error(e, name))?;
    get_eq_preset(conn, id)
}

/// Crea (`id = None`) o actualiza un preset de usuario. Los `builtin` no se modifican (`INVALID_INPUT`).
pub fn save_eq_preset(conn: &Connection, input: &EqPresetInput) -> AppResult<EqPreset> {
    let Some(id) = input.id else {
        return create_eq_preset(conn, input, EqPresetSource::User);
    };
    validate_eq_preset_input(input)?;
    let existing = get_eq_preset(conn, id)?;
    if existing.source == EqPresetSource::Builtin {
        return Err(AppError::InvalidInput(
            "Los presets builtin no se pueden modificar".to_string(),
        ));
    }
    let name = input.name.trim();
    let json = bands_to_json(&input.bands)?;
    conn.execute(
        "UPDATE eq_preset SET name = ?1, preamp_db = ?2, bands_json = ?3 WHERE id = ?4;",
        rusqlite::params![name, f64::from(input.preamp_db), json, id],
    )
    .map_err(|e| map_unique_name_error(e, name))?;
    get_eq_preset(conn, id)
}

/// Elimina un preset. Los `builtin` no se borran (`INVALID_INPUT`).
pub fn delete_eq_preset(conn: &Connection, id: i64) -> AppResult<()> {
    let existing = get_eq_preset(conn, id)?;
    if existing.source == EqPresetSource::Builtin {
        return Err(AppError::InvalidInput(
            "Los presets builtin no se pueden borrar".to_string(),
        ));
    }
    conn.execute("DELETE FROM eq_preset WHERE id = ?1;", [id])?;
    Ok(())
}

/// Asigna (o quita con `None`) el preset de ecualizador propio de una pista.
pub fn set_track_eq_preset(
    conn: &Connection,
    track_id: i64,
    preset_id: Option<i64>,
) -> AppResult<()> {
    if let Some(pid) = preset_id {
        get_eq_preset(conn, pid)?;
    }
    let rows = conn.execute(
        "UPDATE track SET eq_preset_id = ?1 WHERE id = ?2;",
        rusqlite::params![preset_id, track_id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Track with id {track_id} not found"
        )));
    }
    Ok(())
}

/// Preset de ecualizador propio de una pista, si tiene.
pub fn get_track_eq_preset_id(conn: &Connection, track_id: i64) -> AppResult<Option<i64>> {
    conn.query_row(
        "SELECT eq_preset_id FROM track WHERE id = ?1;",
        [track_id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("Track with id {track_id} not found")))
}

// ---------------------------------------------------------------------------
// Marcadores (`bookmark`)
// ---------------------------------------------------------------------------

fn map_bookmark(r: &rusqlite::Row) -> rusqlite::Result<Bookmark> {
    Ok(Bookmark {
        id: r.get(0)?,
        track_id: r.get(1)?,
        position_ms: r.get(2)?,
        label: r.get(3)?,
        created_at: r.get(4)?,
    })
}

/// Marcadores de una pista ordenados por posición.
pub fn list_bookmarks(conn: &Connection, track_id: i64) -> AppResult<Vec<Bookmark>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, track_id, position_ms, label, created_at
        FROM bookmark
        WHERE track_id = ?1
        ORDER BY position_ms ASC, id ASC;
        "#,
    )?;
    let rows = stmt.query_map([track_id], map_bookmark)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Añade un marcador a una pista.
pub fn add_bookmark(
    conn: &Connection,
    track_id: i64,
    position_ms: i64,
    label: Option<&str>,
) -> AppResult<Bookmark> {
    if position_ms < 0 {
        return Err(AppError::InvalidInput(
            "La posición del marcador no puede ser negativa".to_string(),
        ));
    }
    if !track_exists(conn, track_id)? {
        return Err(AppError::NotFound(format!(
            "Track with id {track_id} not found"
        )));
    }
    let label = label.map(str::trim).filter(|l| !l.is_empty());
    let bookmark = conn.query_row(
        r#"
        INSERT INTO bookmark (track_id, position_ms, label, created_at)
        VALUES (?1, ?2, ?3, ?4)
        RETURNING id, track_id, position_ms, label, created_at;
        "#,
        rusqlite::params![track_id, position_ms, label, now_timestamp()],
        map_bookmark,
    )?;
    Ok(bookmark)
}

/// Elimina un marcador.
pub fn remove_bookmark(conn: &Connection, id: i64) -> AppResult<()> {
    let rows = conn.execute("DELETE FROM bookmark WHERE id = ?1;", [id])?;
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Bookmark with id {id} not found"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Cola persistente de scrobbling (`scrobble_queue`)
// ---------------------------------------------------------------------------

/// Cola de scrobbles pendientes. Nunca guarda tokens (viven en `keyring`).
pub mod scrobble_queue {
    use rusqlite::Connection;

    use super::now_timestamp;
    use crate::error::{AppError, AppResult};
    use crate::state::ScrobbleService;

    /// Scrobble pendiente de envío.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ScrobbleQueueItem {
        pub id: i64,
        pub service: ScrobbleService,
        pub payload_json: String,
        pub created_at: i64,
        pub attempts: i64,
    }

    const fn service_to_str(service: ScrobbleService) -> &'static str {
        match service {
            ScrobbleService::Listenbrainz => "listenbrainz",
            ScrobbleService::Lastfm => "lastfm",
        }
    }

    fn parse_service(s: &str) -> AppResult<ScrobbleService> {
        match s {
            "listenbrainz" => Ok(ScrobbleService::Listenbrainz),
            "lastfm" => Ok(ScrobbleService::Lastfm),
            other => Err(AppError::Db(format!("Invalid scrobble service: {other}"))),
        }
    }

    fn ids_json(ids: &[i64]) -> AppResult<String> {
        serde_json::to_string(ids)
            .map_err(|e| AppError::Internal(format!("Failed to serialize ids: {e}")))
    }

    /// Encola un scrobble y devuelve su ID.
    pub fn enqueue(
        conn: &Connection,
        service: ScrobbleService,
        payload_json: &str,
    ) -> AppResult<i64> {
        let id = conn.query_row(
            r#"
            INSERT INTO scrobble_queue (service, payload_json, created_at, attempts)
            VALUES (?1, ?2, ?3, 0)
            RETURNING id;
            "#,
            rusqlite::params![service_to_str(service), payload_json, now_timestamp()],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    /// Devuelve hasta `n` scrobbles pendientes del servicio, del más antiguo al más reciente.
    pub fn peek_batch(
        conn: &Connection,
        service: ScrobbleService,
        n: usize,
    ) -> AppResult<Vec<ScrobbleQueueItem>> {
        let limit = i64::try_from(n).unwrap_or(i64::MAX);
        let mut stmt = conn.prepare(
            r#"
            SELECT id, service, payload_json, created_at, attempts
            FROM scrobble_queue
            WHERE service = ?1
            ORDER BY created_at ASC, id ASC
            LIMIT ?2;
            "#,
        )?;
        let rows = stmt.query_map(rusqlite::params![service_to_str(service), limit], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, service, payload_json, created_at, attempts) = row?;
            out.push(ScrobbleQueueItem {
                id,
                service: parse_service(&service)?,
                payload_json,
                created_at,
                attempts,
            });
        }
        Ok(out)
    }

    /// Elimina de la cola los scrobbles enviados. Devuelve las filas borradas.
    pub fn mark_sent(conn: &Connection, ids: &[i64]) -> AppResult<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let rows = conn.execute(
            "DELETE FROM scrobble_queue WHERE id IN (SELECT value FROM json_each(?1));",
            [ids_json(ids)?],
        )?;
        Ok(rows)
    }

    /// Incrementa el contador de intentos fallidos. Devuelve las filas actualizadas.
    pub fn bump_attempts(conn: &Connection, ids: &[i64]) -> AppResult<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let rows = conn.execute(
            "UPDATE scrobble_queue SET attempts = attempts + 1 WHERE id IN (SELECT value FROM json_each(?1));",
            [ids_json(ids)?],
        )?;
        Ok(rows)
    }

    /// Número de scrobbles pendientes del servicio.
    pub fn count_pending(conn: &Connection, service: ScrobbleService) -> AppResult<i64> {
        let n = conn.query_row(
            "SELECT COUNT(*) FROM scrobble_queue WHERE service = ?1;",
            [service_to_str(service)],
            |r| r.get(0),
        )?;
        Ok(n)
    }
}
