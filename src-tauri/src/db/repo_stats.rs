//! Repositorio v3 (Fase 7): historial de escucha y estadísticas (`ipc.md` §2.11).
//!
//! Nunca se invoca desde el hilo de audio: los comandos registran la escucha al cambiar de pista.

use rusqlite::{Connection, OptionalExtension};

use crate::error::{AppError, AppResult};
use crate::state::{
    CodecBreakdown, DailyActivityPoint, DailyActivityResult, HistoryEntry, HistoryQueryParams,
    HistoryQueryResult, LibraryStorageSummary, OnThisDayGroup, StatsRangeParams, StatsSummary,
    TopArtist, TopGenre, TopTrack, WrappedReport,
};

/// Límite máximo de `HistoryQueryParams.limit`.
pub const HISTORY_MAX_LIMIT: i64 = 500;
/// Número de elementos de cada ranking dentro de `StatsSummary`.
pub const SUMMARY_TOP_N: i64 = 10;

/// Umbral de escucha (`ipc.md` §2.11): cuenta como escucha al alcanzar `threshold_pct` de la
/// duración **o** `min_seconds`, lo que ocurra antes. Sin duración conocida solo aplica `min_seconds`.
pub fn listen_reaches_threshold(
    listened_ms: i64,
    duration_ms: Option<i64>,
    threshold_pct: u32,
    min_seconds: u32,
) -> bool {
    let by_seconds = listened_ms >= i64::from(min_seconds) * 1000;
    let by_pct = match duration_ms {
        Some(d) if d > 0 => {
            listened_ms.saturating_mul(100) >= d.saturating_mul(threshold_pct.into())
        }
        _ => false,
    };
    by_seconds || by_pct
}

/// Registra una escucha en `play_event`. Si `skipped` es `false` incrementa `play_count` y
/// actualiza `last_played_at`; si es `true` incrementa `skip_count`.
pub fn record_listen(
    conn: &Connection,
    track_id: i64,
    played_at: i64,
    listened_ms: i64,
    skipped: bool,
) -> AppResult<()> {
    let rows = if skipped {
        conn.execute(
            "UPDATE track SET skip_count = skip_count + 1 WHERE id = ?1;",
            [track_id],
        )?
    } else {
        conn.execute(
            r#"
            UPDATE track SET
                play_count = play_count + 1,
                last_played_at = CASE
                    WHEN last_played_at IS NULL OR last_played_at < ?1 THEN ?1
                    ELSE last_played_at
                END
            WHERE id = ?2;
            "#,
            rusqlite::params![played_at, track_id],
        )?
    };
    if rows == 0 {
        return Err(AppError::NotFound(format!(
            "Track with id {track_id} not found"
        )));
    }
    conn.execute(
        "INSERT INTO play_event (track_id, played_at, listened_ms, skipped) VALUES (?1, ?2, ?3, ?4);",
        rusqlite::params![track_id, played_at, listened_ms.max(0), i64::from(skipped)],
    )?;
    Ok(())
}

/// Historial paginado (más reciente primero).
pub fn history_query(
    conn: &Connection,
    params: &HistoryQueryParams,
) -> AppResult<HistoryQueryResult> {
    let limit = params.limit.clamp(0, HISTORY_MAX_LIMIT);
    let offset = params.offset.max(0);
    let include_skipped = params.include_skipped.unwrap_or(false);

    let where_sql = r#"
        WHERE (?1 IS NULL OR played_at >= ?1)
          AND (?2 IS NULL OR played_at < ?2)
          AND (?3 IS NULL OR track_id = ?3)
          AND (?4 = 1 OR skipped = 0)
    "#;
    let base = rusqlite::params![
        params.from,
        params.to,
        params.track_id,
        i64::from(include_skipped)
    ];

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM play_event {where_sql};"),
        base,
        |r| r.get(0),
    )?;
    if total == 0 || limit == 0 {
        return Ok(HistoryQueryResult {
            total,
            items: Vec::new(),
        });
    }

    let mut stmt = conn.prepare(&format!(
        r#"
        SELECT id, track_id, played_at, listened_ms, skipped
        FROM play_event
        {where_sql}
        ORDER BY played_at DESC, id DESC
        LIMIT ?5 OFFSET ?6;
        "#
    ))?;
    let rows = stmt.query_map(
        rusqlite::params![
            params.from,
            params.to,
            params.track_id,
            i64::from(include_skipped),
            limit,
            offset
        ],
        |r| {
            Ok(HistoryEntry {
                event_id: r.get(0)?,
                track_id: r.get(1)?,
                played_at: r.get(2)?,
                listened_ms: r.get(3)?,
                skipped: r.get::<_, i64>(4)? != 0,
            })
        },
    )?;
    let mut items = Vec::new();
    for row in rows {
        items.push(row?);
    }
    Ok(HistoryQueryResult { total, items })
}

/// Borra eventos del historial y recalcula `play_count`, `skip_count` y `last_played_at` de las
/// pistas afectadas. Los contadores se decrementan por los eventos borrados (conservando las
/// escuchas restauradas desde backup sin evento asociado) y `last_played_at` pasa a la última
/// escucha restante si se borró la que lo fijaba. Devuelve los eventos borrados.
pub fn history_delete(conn: &mut Connection, event_ids: &[i64]) -> AppResult<usize> {
    if event_ids.is_empty() {
        return Ok(0);
    }
    let ids_json = serde_json::to_string(event_ids)
        .map_err(|e| AppError::Internal(format!("Failed to serialize ids: {e}")))?;

    let tx = conn.transaction()?;
    // (track_id, escuchas borradas, saltos borrados, última escucha borrada)
    let affected: Vec<(i64, i64, i64, Option<i64>)> = {
        let mut stmt = tx.prepare(
            r#"
            SELECT track_id,
                   SUM(CASE WHEN skipped = 0 THEN 1 ELSE 0 END),
                   SUM(CASE WHEN skipped = 1 THEN 1 ELSE 0 END),
                   MAX(CASE WHEN skipped = 0 THEN played_at END)
            FROM play_event
            WHERE id IN (SELECT value FROM json_each(?1))
            GROUP BY track_id;
            "#,
        )?;
        let rows = stmt.query_map([&ids_json], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };

    let deleted = tx.execute(
        "DELETE FROM play_event WHERE id IN (SELECT value FROM json_each(?1));",
        [&ids_json],
    )?;

    {
        let mut upd = tx.prepare(
            r#"
            UPDATE track SET
                play_count = MAX(0, play_count - ?1),
                skip_count = MAX(0, skip_count - ?2)
            WHERE id = ?3;
            "#,
        )?;
        let mut last_stmt = tx.prepare("SELECT last_played_at FROM track WHERE id = ?1;")?;
        let mut remaining_stmt = tx.prepare(
            "SELECT MAX(played_at) FROM play_event WHERE track_id = ?1 AND skipped = 0;",
        )?;
        let mut set_last = tx.prepare("UPDATE track SET last_played_at = ?1 WHERE id = ?2;")?;

        for (track_id, plays, skips, max_deleted) in &affected {
            upd.execute(rusqlite::params![plays, skips, track_id])?;
            let Some(max_deleted) = max_deleted else {
                continue;
            };
            let current: Option<i64> = last_stmt
                .query_row([track_id], |r| r.get(0))
                .optional()?
                .flatten();
            if current.is_some_and(|c| c <= *max_deleted) {
                let remaining: Option<i64> = remaining_stmt.query_row([track_id], |r| r.get(0))?;
                set_last.execute(rusqlite::params![remaining, track_id])?;
            }
        }
    }

    tx.commit()?;
    Ok(deleted)
}

// ---------------------------------------------------------------------------
// Estadísticas
// ---------------------------------------------------------------------------

/// Filtro común: escuchas válidas (no saltadas) dentro del rango.
const RANGE_WHERE: &str =
    "pe.skipped = 0 AND (?1 IS NULL OR pe.played_at >= ?1) AND (?2 IS NULL OR pe.played_at < ?2)";

/// Pistas más escuchadas del rango.
pub fn stats_top_tracks(
    conn: &Connection,
    range: &StatsRangeParams,
    limit: i64,
) -> AppResult<Vec<TopTrack>> {
    let mut stmt = conn.prepare(&format!(
        r#"
        SELECT pe.track_id, COUNT(*) AS plays, COALESCE(SUM(pe.listened_ms), 0) AS listened
        FROM play_event pe
        WHERE {RANGE_WHERE}
        GROUP BY pe.track_id
        ORDER BY plays DESC, listened DESC, pe.track_id ASC
        LIMIT ?3;
        "#
    ))?;
    let rows = stmt.query_map(rusqlite::params![range.from, range.to, limit.max(0)], |r| {
        Ok(TopTrack {
            track_id: r.get(0)?,
            plays: r.get(1)?,
            listened_ms: r.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Artistas más escuchados del rango (por `track_artist` con rol `main`).
pub fn stats_top_artists(
    conn: &Connection,
    range: &StatsRangeParams,
    limit: i64,
) -> AppResult<Vec<TopArtist>> {
    let mut stmt = conn.prepare(&format!(
        r#"
        SELECT ta.name, COUNT(*) AS plays, COALESCE(SUM(pe.listened_ms), 0) AS listened
        FROM play_event pe
        JOIN track_artist ta ON ta.track_id = pe.track_id AND ta.role = 'main'
        WHERE {RANGE_WHERE}
        GROUP BY ta.name
        ORDER BY plays DESC, listened DESC, ta.name COLLATE NOCASE ASC
        LIMIT ?3;
        "#
    ))?;
    let rows = stmt.query_map(rusqlite::params![range.from, range.to, limit.max(0)], |r| {
        Ok(TopArtist {
            artist: r.get(0)?,
            plays: r.get(1)?,
            listened_ms: r.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Géneros más escuchados del rango (por `track_genre`).
pub fn stats_top_genres(
    conn: &Connection,
    range: &StatsRangeParams,
    limit: i64,
) -> AppResult<Vec<TopGenre>> {
    let mut stmt = conn.prepare(&format!(
        r#"
        SELECT MIN(tg.name), COUNT(*) AS plays, COALESCE(SUM(pe.listened_ms), 0) AS listened
        FROM play_event pe
        JOIN track_genre tg ON tg.track_id = pe.track_id
        WHERE {RANGE_WHERE}
        GROUP BY tg.name COLLATE NOCASE
        ORDER BY plays DESC, listened DESC, MIN(tg.name) COLLATE NOCASE ASC
        LIMIT ?3;
        "#
    ))?;
    let rows = stmt.query_map(rusqlite::params![range.from, range.to, limit.max(0)], |r| {
        Ok(TopGenre {
            genre: r.get(0)?,
            plays: r.get(1)?,
            listened_ms: r.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Resumen de estadísticas del rango. `playsByHour` (24) y `playsByWeekday` (7, 0 = lunes)
/// se calculan en hora local.
pub fn stats_summary(conn: &Connection, range: &StatsRangeParams) -> AppResult<StatsSummary> {
    let (total_plays, total_listened_ms, unique_tracks): (i64, i64, i64) = conn.query_row(
        &format!(
            r#"
            SELECT COUNT(*), COALESCE(SUM(pe.listened_ms), 0), COUNT(DISTINCT pe.track_id)
            FROM play_event pe
            WHERE {RANGE_WHERE};
            "#
        ),
        rusqlite::params![range.from, range.to],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;

    let unique_artists: i64 = conn.query_row(
        &format!(
            r#"
            SELECT COUNT(DISTINCT ta.name)
            FROM play_event pe
            JOIN track_artist ta ON ta.track_id = pe.track_id AND ta.role = 'main'
            WHERE {RANGE_WHERE};
            "#
        ),
        rusqlite::params![range.from, range.to],
        |r| r.get(0),
    )?;

    let mut plays_by_hour = vec![0i64; 24];
    let mut plays_by_weekday = vec![0i64; 7];
    {
        let mut stmt = conn.prepare(&format!(
            r#"
            SELECT CAST(strftime('%H', pe.played_at, 'unixepoch', 'localtime') AS INTEGER) AS h,
                   CAST(strftime('%w', pe.played_at, 'unixepoch', 'localtime') AS INTEGER) AS w,
                   COUNT(*)
            FROM play_event pe
            WHERE {RANGE_WHERE}
            GROUP BY h, w;
            "#
        ))?;
        let rows = stmt.query_map(rusqlite::params![range.from, range.to], |r| {
            Ok((
                r.get::<_, Option<i64>>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (hour, weekday_sun0, count) = row?;
            if let Some(slot) = hour
                .and_then(|h| usize::try_from(h).ok())
                .and_then(|h| plays_by_hour.get_mut(h))
            {
                *slot += count;
            }
            // SQLite: 0 = domingo; contrato: 0 = lunes.
            if let Some(slot) = weekday_sun0
                .and_then(|w| usize::try_from((w + 6) % 7).ok())
                .and_then(|w| plays_by_weekday.get_mut(w))
            {
                *slot += count;
            }
        }
    }

    Ok(StatsSummary {
        from: range.from,
        to: range.to,
        total_plays,
        total_listened_ms,
        unique_tracks,
        unique_artists,
        top_tracks: stats_top_tracks(conn, range, SUMMARY_TOP_N)?,
        top_artists: stats_top_artists(conn, range, SUMMARY_TOP_N)?,
        top_genres: stats_top_genres(conn, range, SUMMARY_TOP_N)?,
        plays_by_hour,
        plays_by_weekday,
    })
}

// ---------------------------------------------------------------------------
// Descubrimiento (WP50): Wrapped, "En este día" y similares por co-escucha
// ---------------------------------------------------------------------------

/// Radio (segundos) de la ventana de co-escucha: dos escuchas se consideran vecinas si distan
/// como mucho 30 minutos.
pub const SIMILAR_WINDOW_SECS: i64 = 30 * 60;
/// Límite máximo de `discovery_similar`.
pub const SIMILAR_MAX_LIMIT: i64 = 100;
/// Años admitidos por `wrapped_get`.
const WRAPPED_YEAR_RANGE: std::ops::RangeInclusive<i32> = 1970..=9998;

/// Segundos Unix del instante local `YYYY-01-01 00:00:00` (hora local del sistema).
fn local_year_start(conn: &Connection, year: i32) -> AppResult<i64> {
    let ts: Option<i64> = conn.query_row(
        "SELECT CAST(strftime('%s', printf('%04d-01-01 00:00:00', ?1), 'utc') AS INTEGER);",
        [year],
        |r| r.get(0),
    )?;
    ts.ok_or_else(|| AppError::InvalidInput(format!("Año no válido: {year}")))
}

/// Informe anual "CX Wrapped" (`ipc.md` §2.11). El año se delimita en hora local y solo cuentan
/// las escuchas no saltadas. Un año sin historial devuelve un informe vacío, nunca un error.
pub fn wrapped_get(conn: &Connection, year: i32) -> AppResult<WrappedReport> {
    if !WRAPPED_YEAR_RANGE.contains(&year) {
        return Err(AppError::InvalidInput(format!("Año no válido: {year}")));
    }
    let from = local_year_start(conn, year)?;
    let to = local_year_start(conn, year + 1)?;
    let range = StatsRangeParams {
        from: Some(from),
        to: Some(to),
    };
    let summary = stats_summary(conn, &range)?;

    let top_month: Option<u32> = conn
        .query_row(
            &format!(
                r#"
                SELECT CAST(strftime('%m', pe.played_at, 'unixepoch', 'localtime') AS INTEGER) AS m,
                       COUNT(*) AS plays
                FROM play_event pe
                WHERE {RANGE_WHERE}
                GROUP BY m
                ORDER BY plays DESC, m ASC
                LIMIT 1;
                "#
            ),
            rusqlite::params![from, to],
            |r| r.get::<_, u32>(0),
        )
        .optional()?;

    // Días locales con al menos una escucha, como número de día juliano entero.
    let mut days: Vec<i64> = Vec::new();
    {
        let mut stmt = conn.prepare(&format!(
            r#"
            SELECT DISTINCT CAST(julianday(date(pe.played_at, 'unixepoch', 'localtime')) + 0.5 AS INTEGER) AS d
            FROM play_event pe
            WHERE {RANGE_WHERE}
            ORDER BY d ASC;
            "#
        ))?;
        let rows = stmt.query_map(rusqlite::params![from, to], |r| r.get::<_, i64>(0))?;
        for row in rows {
            days.push(row?);
        }
    }
    let longest_streak_days = longest_streak(&days);

    let new_discoveries: i64 = conn.query_row(
        r#"
        SELECT COUNT(*) FROM (
            SELECT MIN(played_at) AS first_play
            FROM play_event
            WHERE skipped = 0
            GROUP BY track_id
        ) WHERE first_play >= ?1 AND first_play < ?2;
        "#,
        rusqlite::params![from, to],
        |r| r.get(0),
    )?;

    let first_track_id: Option<i64> = conn
        .query_row(
            &format!(
                r#"
                SELECT pe.track_id FROM play_event pe
                WHERE {RANGE_WHERE}
                ORDER BY pe.played_at ASC, pe.id ASC
                LIMIT 1;
                "#
            ),
            rusqlite::params![from, to],
            |r| r.get(0),
        )
        .optional()?;

    Ok(WrappedReport {
        summary,
        year,
        top_month,
        longest_streak_days,
        new_discoveries,
        first_track_id,
    })
}

/// Racha más larga de días consecutivos en una lista ordenada de días únicos.
fn longest_streak(sorted_unique_days: &[i64]) -> i64 {
    let mut best = 0i64;
    let mut run = 0i64;
    let mut previous: Option<i64> = None;
    for &day in sorted_unique_days {
        run = match previous {
            Some(p) if day == p + 1 => run + 1,
            _ => 1,
        };
        best = best.max(run);
        previous = Some(day);
    }
    best
}

/// Actividad diaria (últimos `days` días en hora local) para heatmaps y rachas.
pub fn stats_daily_activity(conn: &Connection, days: i64) -> AppResult<DailyActivityResult> {
    let clamped = days.clamp(1, 730);
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let from_secs = now_secs.saturating_sub(clamped * 86_400);

    let mut stmt = conn.prepare(
        r#"
        SELECT
            date(played_at, 'unixepoch', 'localtime') AS day_str,
            CAST(julianday(date(played_at, 'unixepoch', 'localtime')) AS INTEGER) AS julian_day,
            COUNT(*) AS plays,
            COALESCE(SUM(listened_ms), 0) AS listened_ms
        FROM play_event
        WHERE skipped = 0 AND played_at >= ?1
        GROUP BY day_str
        ORDER BY day_str ASC;
        "#,
    )?;
    let rows = stmt.query_map([from_secs], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;

    let mut points = Vec::new();
    let mut julian_days = Vec::new();
    for row in rows {
        let (day, julian, plays, listened_ms) = row?;
        points.push(DailyActivityPoint {
            day,
            plays,
            listened_ms,
        });
        julian_days.push(julian);
    }

    let today_julian: i64 = conn.query_row(
        "SELECT CAST(julianday(date('now', 'localtime')) AS INTEGER);",
        [],
        |r| r.get(0),
    )?;
    let longest_streak_days = longest_streak(&julian_days);
    let mut current_streak_days = 0i64;
    if let Some(&last_day) = julian_days.last() {
        if last_day == today_julian || last_day == today_julian - 1 {
            current_streak_days = 1;
            let mut cursor = last_day;
            for &prev in julian_days.iter().rev().skip(1) {
                if prev == cursor - 1 {
                    current_streak_days += 1;
                    cursor = prev;
                } else {
                    break;
                }
            }
        }
    }

    let active_days = points.len() as i64;
    Ok(DailyActivityResult {
        days: points,
        current_streak_days,
        longest_streak_days,
        active_days,
    })
}

/// Resumen de almacenamiento, duración y distribución de códecs de la biblioteca activa.
pub fn library_storage_summary(conn: &Connection) -> AppResult<LibraryStorageSummary> {
    let mut stmt = conn.prepare(
        r#"
        SELECT
            UPPER(COALESCE(NULLIF(TRIM(codec), ''), 'OTHER')) AS codec_name,
            COUNT(*) AS cnt,
            COALESCE(SUM(size), 0) AS total_bytes,
            COALESCE(SUM(COALESCE(duration_ms, 0)), 0) AS total_dur
        FROM track
        WHERE missing = 0
        GROUP BY codec_name
        ORDER BY cnt DESC, codec_name ASC;
        "#,
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;

    let mut codecs = Vec::new();
    let mut total_tracks = 0i64;
    let mut total_bytes = 0i64;
    let mut total_duration_ms = 0i64;
    let mut lossless_tracks = 0i64;

    for row in rows {
        let (codec, count, bytes, dur) = row?;
        total_tracks += count;
        total_bytes += bytes;
        total_duration_ms += dur;
        if matches!(
            codec.as_str(),
            "FLAC" | "WAV" | "ALAC" | "AIFF" | "AIF" | "PCM" | "APE" | "WV" | "DSD"
        ) {
            lossless_tracks += count;
        }
        codecs.push(CodecBreakdown {
            codec,
            count,
            bytes,
        });
    }

    let lossless_pct = if total_tracks > 0 {
        ((lossless_tracks as f64 / total_tracks as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    Ok(LibraryStorageSummary {
        total_tracks,
        total_duration_ms,
        total_bytes,
        lossless_tracks,
        lossless_pct,
        codecs,
    })
}

/// "En este día": pistas escuchadas el mismo día y mes (hora local) que `date` en años
/// anteriores, agrupadas por años atrás (el más reciente primero) y ordenadas por número de
/// escuchas ese día. Ignora escuchas saltadas y pistas ausentes del disco.
pub fn on_this_day(conn: &Connection, date: i64) -> AppResult<Vec<OnThisDayGroup>> {
    let mut stmt = conn.prepare(
        r#"
        WITH ref AS (
            SELECT strftime('%m-%d', ?1, 'unixepoch', 'localtime') AS md,
                   CAST(strftime('%Y', ?1, 'unixepoch', 'localtime') AS INTEGER) AS y
        )
        SELECT ref.y - CAST(strftime('%Y', pe.played_at, 'unixepoch', 'localtime') AS INTEGER) AS years_ago,
               pe.track_id,
               COUNT(*) AS plays
        FROM play_event pe
        JOIN track t ON t.id = pe.track_id AND t.missing = 0
        CROSS JOIN ref
        WHERE pe.skipped = 0
          AND strftime('%m-%d', pe.played_at, 'unixepoch', 'localtime') = ref.md
          AND CAST(strftime('%Y', pe.played_at, 'unixepoch', 'localtime') AS INTEGER) < ref.y
        GROUP BY years_ago, pe.track_id
        ORDER BY years_ago ASC, plays DESC, MAX(pe.played_at) DESC, pe.track_id ASC;
        "#,
    )?;
    let rows = stmt.query_map([date], |r| Ok((r.get::<_, i32>(0)?, r.get::<_, i64>(1)?)))?;
    let mut groups: Vec<OnThisDayGroup> = Vec::new();
    for row in rows {
        let (years_ago, track_id) = row?;
        match groups.last_mut() {
            Some(group) if group.years_ago == years_ago => group.track_ids.push(track_id),
            _ => groups.push(OnThisDayGroup {
                years_ago,
                track_ids: vec![track_id],
            }),
        }
    }
    Ok(groups)
}

/// Pistas similares por co-escucha: las más escuchadas dentro de [`SIMILAR_WINDOW_SECS`] de
/// cualquier escucha de `track_id`, ponderadas por frecuencia (número de escuchas vecinas
/// distintas). Excluye la propia pista, las escuchas saltadas (tanto las de la pista como las
/// vecinas) y las pistas ausentes del disco. Sin historial devuelve una lista vacía.
pub fn similar_tracks(conn: &Connection, track_id: i64, limit: i64) -> AppResult<Vec<i64>> {
    let limit = limit.clamp(0, SIMILAR_MAX_LIMIT);
    if limit == 0 {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        r#"
        WITH near AS (
            SELECT DISTINCT o.id AS event_id, o.track_id AS track_id, o.played_at AS played_at
            FROM play_event e
            JOIN play_event o
              ON o.played_at BETWEEN e.played_at - ?2 AND e.played_at + ?2
             AND o.track_id != e.track_id
             AND o.skipped = 0
            WHERE e.track_id = ?1 AND e.skipped = 0
        )
        SELECT near.track_id, COUNT(*) AS score
        FROM near
        JOIN track t ON t.id = near.track_id AND t.missing = 0
        GROUP BY near.track_id
        ORDER BY score DESC, MAX(near.played_at) DESC, near.track_id ASC
        LIMIT ?3;
        "#,
    )?;
    let rows = stmt.query_map(
        rusqlite::params![track_id, SIMILAR_WINDOW_SECS, limit],
        |r| r.get::<_, i64>(0),
    )?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::repo_tracks::{self, TrackUpsert};
    use crate::db::Db;
    use crate::state::RootKind;

    fn new_track(db: &Db, root: i64, name: &str) -> i64 {
        db.write(|c| {
            repo_tracks::upsert_track(
                c,
                &TrackUpsert {
                    root_id: root,
                    path: format!("C:/Music/{name}.mp3"),
                    size: 1000,
                    mtime: 1,
                    ctime: None,
                    title: Some(name.to_string()),
                    artist: Some(format!("Artist {name}")),
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: Some("Rock".to_string()),
                    duration_ms: Some(200_000),
                    sample_rate: None,
                    bitrate: None,
                    codec: Some("mp3".to_string()),
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap()
    }

    fn setup(names: &[&str]) -> (Db, Vec<i64>) {
        let db = Db::open_in_memory().unwrap();
        let root = db
            .write(|c| repo_tracks::add_root(c, "C:/Music", RootKind::Local))
            .unwrap()
            .id;
        let ids = names.iter().map(|n| new_track(&db, root, n)).collect();
        (db, ids)
    }

    /// Segundos Unix de un instante dado en hora local (independiente de la zona horaria).
    fn local(db: &Db, text: &str) -> i64 {
        db.read(|c| {
            Ok(c.query_row(
                "SELECT CAST(strftime('%s', ?1, 'utc') AS INTEGER);",
                [text],
                |r| r.get::<_, i64>(0),
            )?)
        })
        .unwrap()
    }

    fn listen(db: &Db, track: i64, at: i64, skipped: bool) {
        db.write(|c| record_listen(c, track, at, 60_000, skipped))
            .unwrap();
    }

    #[test]
    fn wrapped_empty_year_is_empty_report() {
        let (db, _) = setup(&["a"]);
        let report = db.read(|c| wrapped_get(c, 2023)).unwrap();
        assert_eq!(report.year, 2023);
        assert_eq!(report.summary.total_plays, 0);
        assert_eq!(report.top_month, None);
        assert_eq!(report.longest_streak_days, 0);
        assert_eq!(report.new_discoveries, 0);
        assert_eq!(report.first_track_id, None);
        assert_eq!(report.summary.plays_by_hour.len(), 24);
        assert_eq!(report.summary.plays_by_weekday.len(), 7);
        assert!(db.read(|c| wrapped_get(c, 1900)).is_err());
    }

    #[test]
    fn wrapped_multi_year_synthetic_data() {
        let (db, ids) = setup(&["a", "b", "c"]);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        // 2022: a se escucha por primera vez; el 31/12 a las 23:30 cuenta como 2022 (hora local).
        listen(&db, a, local(&db, "2022-12-31 23:30:00"), false);
        // 2023: a (3 veces en marzo + 1 en enero), b (2 veces en marzo) y c una vez en junio.
        listen(&db, a, local(&db, "2023-01-01 00:10:00"), false); // primera del año
        listen(&db, a, local(&db, "2023-03-10 12:00:00"), false);
        listen(&db, a, local(&db, "2023-03-11 12:00:00"), false);
        listen(&db, a, local(&db, "2023-03-12 12:00:00"), false);
        listen(&db, b, local(&db, "2023-03-12 18:00:00"), false);
        listen(&db, b, local(&db, "2023-03-14 09:00:00"), false);
        listen(&db, c, local(&db, "2023-06-01 20:00:00"), false);
        // Saltadas: no cuentan en nada.
        listen(&db, c, local(&db, "2023-03-13 10:00:00"), true);
        // 2024: no debe colarse en 2023.
        listen(&db, b, local(&db, "2024-01-01 00:00:30"), false);

        let report = db.read(|conn| wrapped_get(conn, 2023)).unwrap();
        assert_eq!(report.year, 2023);
        assert_eq!(report.summary.total_plays, 7);
        assert_eq!(report.summary.unique_tracks, 3);
        assert_eq!(report.summary.top_tracks[0].track_id, a);
        assert_eq!(report.summary.top_tracks[0].plays, 4);
        assert_eq!(report.summary.top_artists[0].artist, "Artist a");
        assert_eq!(report.summary.top_genres[0].genre, "Rock");
        assert_eq!(report.top_month, Some(3));
        // Días 10, 11, 12 y 14 de marzo: el 13 solo tiene una saltada, así que la racha es 3.
        assert_eq!(report.longest_streak_days, 3);
        // `a` ya se había escuchado en 2022; b y c son descubrimientos de 2023.
        assert_eq!(report.new_discoveries, 2);
        assert_eq!(report.first_track_id, Some(a));
        assert_eq!(report.summary.plays_by_hour.iter().sum::<i64>(), 7);
        assert_eq!(report.summary.plays_by_weekday.iter().sum::<i64>(), 7);

        let report_2022 = db.read(|conn| wrapped_get(conn, 2022)).unwrap();
        assert_eq!(report_2022.summary.total_plays, 1);
        assert_eq!(report_2022.new_discoveries, 1);
        assert_eq!(report_2022.longest_streak_days, 1);

        let report_2024 = db.read(|conn| wrapped_get(conn, 2024)).unwrap();
        assert_eq!(report_2024.first_track_id, Some(b));
        assert_eq!(report_2024.new_discoveries, 0);
    }

    #[test]
    fn longest_streak_handles_gaps_and_empty() {
        assert_eq!(longest_streak(&[]), 0);
        assert_eq!(longest_streak(&[5]), 1);
        assert_eq!(longest_streak(&[1, 2, 3, 10, 11, 12, 13, 20]), 4);
    }

    #[test]
    fn on_this_day_groups_previous_years_by_plays() {
        let (db, ids) = setup(&["a", "b", "c", "d"]);
        let (a, b, c, d) = (ids[0], ids[1], ids[2], ids[3]);
        // Hace 1 año (2023-05-20): b dos veces, a una.
        listen(&db, a, local(&db, "2023-05-20 08:00:00"), false);
        listen(&db, b, local(&db, "2023-05-20 09:00:00"), false);
        listen(&db, b, local(&db, "2023-05-20 22:00:00"), false);
        // Hace 3 años (2021-05-20): c; d solo saltada (no cuenta).
        listen(&db, c, local(&db, "2021-05-20 12:00:00"), false);
        listen(&db, d, local(&db, "2021-05-20 13:00:00"), true);
        // Otros días y el mismo día del año de referencia: no cuentan.
        listen(&db, a, local(&db, "2023-05-21 12:00:00"), false);
        listen(&db, a, local(&db, "2024-05-20 12:00:00"), false);

        let today = local(&db, "2024-05-20 15:00:00");
        let groups = db.read(|conn| on_this_day(conn, today)).unwrap();
        assert_eq!(
            groups,
            vec![
                OnThisDayGroup {
                    years_ago: 1,
                    track_ids: vec![b, a]
                },
                OnThisDayGroup {
                    years_ago: 3,
                    track_ids: vec![c]
                },
            ]
        );

        let quiet = local(&db, "2024-07-04 10:00:00");
        assert!(db.read(|conn| on_this_day(conn, quiet)).unwrap().is_empty());
    }

    #[test]
    fn on_this_day_skips_missing_tracks() {
        let (db, ids) = setup(&["a", "b"]);
        listen(&db, ids[0], local(&db, "2022-02-10 10:00:00"), false);
        listen(&db, ids[1], local(&db, "2022-02-10 11:00:00"), false);
        db.write(|c| repo_tracks::set_track_missing(c, ids[1], true))
            .unwrap();
        let today = local(&db, "2023-02-10 10:00:00");
        let groups = db.read(|conn| on_this_day(conn, today)).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].track_ids, vec![ids[0]]);
    }

    #[test]
    fn similar_ranks_by_co_listening_frequency() {
        let (db, ids) = setup(&["a", "b", "c", "d", "e"]);
        let (a, b, c, d, e) = (ids[0], ids[1], ids[2], ids[3], ids[4]);
        let day1 = local(&db, "2024-01-10 10:00:00");
        let day2 = local(&db, "2024-02-10 10:00:00");
        let day3 = local(&db, "2024-03-10 10:00:00");
        // Sesión 1: a, b, c.
        listen(&db, a, day1, false);
        listen(&db, b, day1 + 5 * 60, false);
        listen(&db, c, day1 + 10 * 60, false);
        // Sesión 2: a, b, e (e 25 min antes de a).
        listen(&db, e, day2 - 25 * 60, false);
        listen(&db, a, day2, false);
        listen(&db, b, day2 + 5 * 60, false);
        // Sesión 3: a y d lejos (más de 30 min): no son vecinas; la saltada de c no cuenta.
        listen(&db, a, day3, false);
        listen(&db, d, day3 + 31 * 60, false);
        listen(&db, c, day3 + 60, true);

        let similar = db.read(|conn| similar_tracks(conn, a, 10)).unwrap();
        // b: 2 coescuchas; c: 1 (la saltada no cuenta); e: 1; d fuera de ventana; sin `a`.
        assert_eq!(similar[0], b);
        assert!(!similar.contains(&a));
        assert!(!similar.contains(&d));
        assert_eq!(similar.len(), 3);
        assert!(similar.contains(&c) && similar.contains(&e));

        assert_eq!(db.read(|conn| similar_tracks(conn, a, 1)).unwrap(), vec![b]);
        assert!(db
            .read(|conn| similar_tracks(conn, a, 0))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn similar_ignores_skipped_anchor_events_and_unknown_tracks() {
        let (db, ids) = setup(&["a", "b"]);
        let t = local(&db, "2024-01-10 10:00:00");
        listen(&db, ids[0], t, true); // escucha saltada de `a`: no ancla nada
        listen(&db, ids[1], t + 60, false);
        assert!(db
            .read(|conn| similar_tracks(conn, ids[0], 10))
            .unwrap()
            .is_empty());
        assert!(db
            .read(|conn| similar_tracks(conn, 9_999, 10))
            .unwrap()
            .is_empty());
    }
}
