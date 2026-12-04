//! Normalización v3 (Fase 7): separación de artistas y géneros, y orden natural.
//!
//! - [`split_artists`] y [`split_genres`] aplican los separadores de `Settings`
//!   (`artistSeparators`, `genreSeparators`) y rellenan `track_artist` / `track_genre`
//!   mediante [`replace_track_artists_genres`], reutilizable por el escáner (WP41).
//! - [`natural_cmp`] implementa la *collation* `NATURAL` ("Track 2" < "Track 10"),
//!   registrada en cada conexión por [`register_natural_collation`].

use std::cmp::Ordering;

use rusqlite::Connection;

use crate::error::{AppError, AppResult};
use crate::state::{ArtistRole, Settings, TrackArtist};

// ---------------------------------------------------------------------------
// Separación de artistas y géneros
// ---------------------------------------------------------------------------

/// Marcadores de artista invitado reconocidos (sin distinguir mayúsculas).
const FEAT_MARKERS: [&str; 3] = ["featuring", "feat.", "ft."];

/// Busca `needle` (ASCII, en minúsculas) dentro de `hay` sin distinguir mayúsculas ASCII.
fn starts_with_ci(hay: &[u8], needle: &[u8]) -> bool {
    hay.len() >= needle.len()
        && hay
            .iter()
            .zip(needle.iter())
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// Divide `s` por cualquiera de los separadores (sin distinguir mayúsculas ASCII).
/// Los separadores vacíos se ignoran; ante varios candidatos gana el más largo.
fn split_ci<'a>(s: &'a str, separators: &[&str]) -> Vec<&'a str> {
    let bytes = s.as_bytes();
    let mut seps: Vec<&[u8]> = separators
        .iter()
        .map(|sep| sep.as_bytes())
        .filter(|sep| !sep.is_empty())
        .collect();
    seps.sort_by_key(|sep| std::cmp::Reverse(sep.len()));

    let mut parts = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if !s.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &bytes[i..];
        if let Some(sep) = seps.iter().find(|sep| starts_with_ci(rest, sep)) {
            parts.push(&s[start..i]);
            i += sep.len();
            start = i;
        } else {
            i += 1;
        }
    }
    parts.push(&s[start..]);
    parts
}

/// Posición del primer marcador `feat.`/`ft.`/`featuring` con límite de palabra delante.
/// Devuelve `(inicio_marcador, fin_marcador)`.
fn find_feat_marker(s: &str) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if !s.is_char_boundary(i) {
            continue;
        }
        let boundary_before = i == 0 || matches!(bytes[i - 1], b' ' | b'(' | b'[' | b',' | b';');
        if !boundary_before {
            continue;
        }
        for marker in FEAT_MARKERS {
            if starts_with_ci(&bytes[i..], marker.as_bytes()) {
                let end = i + marker.len();
                // "featuring" exige espacio o fin detrás para no cortar palabras más largas.
                let boundary_after = marker.ends_with('.')
                    || end == bytes.len()
                    || matches!(bytes.get(end), Some(b' '));
                if boundary_after {
                    return Some((i, end));
                }
            }
        }
    }
    None
}

/// Separa la parte principal y la parte de invitados (`feat.`) de un campo de artista.
fn extract_feat(raw: &str) -> (String, Option<String>) {
    let Some((m_start, m_end)) = find_feat_marker(raw) else {
        return (raw.to_string(), None);
    };
    let before = &raw[..m_start];
    let trimmed_before = before.trim_end();
    let opener = trimmed_before.chars().last();
    match opener {
        Some(open @ ('(' | '[')) => {
            let close = if open == '(' { ')' } else { ']' };
            let main_head = &trimmed_before[..trimmed_before.len() - 1];
            let after = &raw[m_end..];
            let (feat_part, tail) = match after.find(close) {
                Some(pos) => (&after[..pos], &after[pos + 1..]),
                None => (after, ""),
            };
            let main = format!("{} {}", main_head.trim(), tail.trim());
            (main.trim().to_string(), Some(feat_part.trim().to_string()))
        }
        _ => (
            trimmed_before.to_string(),
            Some(raw[m_end..].trim().to_string()),
        ),
    }
}

fn push_unique(out: &mut Vec<TrackArtist>, name: &str, role: ArtistRole, scope: &[ArtistRole]) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    let lower = name.to_lowercase();
    let duplicate = out
        .iter()
        .any(|a| scope.contains(&a.role) && a.name.to_lowercase() == lower);
    if !duplicate {
        out.push(TrackArtist {
            name: name.to_string(),
            role,
        });
    }
}

/// Separa un campo de artista en artistas normalizados.
///
/// - Extrae `feat.`/`ft.`/`featuring` (también entre paréntesis o corchetes) con rol `feat`.
/// - Divide la parte principal por `separators` (rol `main`) y `album_artist` (rol `album`).
/// - Recorta espacios y elimina duplicados sin distinguir mayúsculas (`main`+`feat` comparten
///   ámbito; `album` es independiente). El orden devuelto es `main`, `feat`, `album`.
pub fn split_artists(
    raw: Option<&str>,
    album_artist: Option<&str>,
    separators: &[String],
) -> Vec<TrackArtist> {
    let seps: Vec<&str> = separators.iter().map(String::as_str).collect();
    let mut feat_seps = seps.clone();
    feat_seps.extend([" feat. ", " ft. ", " featuring "]);

    let mut mains = Vec::new();
    let mut feats = Vec::new();
    if let Some(raw) = raw.map(str::trim).filter(|r| !r.is_empty()) {
        let (main, feat) = extract_feat(raw);
        mains.extend(split_ci(&main, &seps).into_iter().map(str::to_string));
        if let Some(feat) = feat {
            feats.extend(split_ci(&feat, &feat_seps).into_iter().map(str::to_string));
        }
    }

    let artist_scope = [ArtistRole::Main, ArtistRole::Feat];
    let mut out = Vec::new();
    for name in &mains {
        push_unique(&mut out, name, ArtistRole::Main, &artist_scope);
    }
    for name in &feats {
        push_unique(&mut out, name, ArtistRole::Feat, &artist_scope);
    }
    if let Some(aa) = album_artist.map(str::trim).filter(|a| !a.is_empty()) {
        for name in split_ci(aa, &seps) {
            push_unique(&mut out, name, ArtistRole::Album, &[ArtistRole::Album]);
        }
    }
    out
}

/// Separa un campo de género por `separators`, recortando y sin duplicados (sin distinguir mayúsculas).
pub fn split_genres(raw: Option<&str>, separators: &[String]) -> Vec<String> {
    let Some(raw) = raw.map(str::trim).filter(|r| !r.is_empty()) else {
        return Vec::new();
    };
    let seps: Vec<&str> = separators.iter().map(String::as_str).collect();
    let mut out: Vec<String> = Vec::new();
    for part in split_ci(raw, &seps) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let lower = part.to_lowercase();
        if !out.iter().any(|g| g.to_lowercase() == lower) {
            out.push(part.to_string());
        }
    }
    out
}

const fn role_to_str(role: ArtistRole) -> &'static str {
    match role {
        ArtistRole::Main => "main",
        ArtistRole::Feat => "feat",
        ArtistRole::Album => "album",
    }
}

/// Convierte `track_artist.role` en [`ArtistRole`].
pub fn parse_role(s: &str) -> AppResult<ArtistRole> {
    match s {
        "main" => Ok(ArtistRole::Main),
        "feat" => Ok(ArtistRole::Feat),
        "album" => Ok(ArtistRole::Album),
        other => Err(AppError::Db(format!(
            "Invalid artist role in database: {other}"
        ))),
    }
}

/// Reemplaza las filas de `track_artist` y `track_genre` de una pista.
pub fn replace_track_artists_genres(
    conn: &Connection,
    track_id: i64,
    artist: Option<&str>,
    album_artist: Option<&str>,
    genre: Option<&str>,
    artist_separators: &[String],
    genre_separators: &[String],
) -> AppResult<()> {
    conn.prepare_cached("DELETE FROM track_artist WHERE track_id = ?1;")?
        .execute([track_id])?;
    conn.prepare_cached("DELETE FROM track_genre WHERE track_id = ?1;")?
        .execute([track_id])?;

    let artists = split_artists(artist, album_artist, artist_separators);
    {
        let mut stmt = conn.prepare_cached(
            "INSERT OR IGNORE INTO track_artist (track_id, name, role, position) VALUES (?1, ?2, ?3, ?4);",
        )?;
        let mut positions = [0i64; 3];
        for a in &artists {
            let slot = match a.role {
                ArtistRole::Main => 0,
                ArtistRole::Feat => 1,
                ArtistRole::Album => 2,
            };
            stmt.execute(rusqlite::params![
                track_id,
                a.name,
                role_to_str(a.role),
                positions[slot]
            ])?;
            positions[slot] += 1;
        }
    }

    let genres = split_genres(genre, genre_separators);
    {
        let mut stmt = conn.prepare_cached(
            "INSERT OR IGNORE INTO track_genre (track_id, name) VALUES (?1, ?2);",
        )?;
        for g in &genres {
            stmt.execute(rusqlite::params![track_id, g])?;
        }
    }
    Ok(())
}

/// Recalcula `track_artist`/`track_genre` de una pista a partir de sus columnas actuales.
pub fn refresh_track_artists_genres(
    conn: &Connection,
    track_id: i64,
    settings: &Settings,
) -> AppResult<()> {
    let row: Option<(Option<String>, Option<String>, Option<String>)> = conn
        .prepare_cached("SELECT artist, album_artist, genre FROM track WHERE id = ?1;")?
        .query_row([track_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })?;
    if let Some((artist, album_artist, genre)) = row {
        replace_track_artists_genres(
            conn,
            track_id,
            artist.as_deref(),
            album_artist.as_deref(),
            genre.as_deref(),
            &settings.artist_separators,
            &settings.genre_separators,
        )?;
    }
    Ok(())
}

/// Rellena `track_artist`/`track_genre` para todas las pistas (migración v4 → v5).
pub fn backfill_all(conn: &Connection, settings: &Settings) -> AppResult<usize> {
    let mut stmt = conn.prepare("SELECT id, artist, album_artist, genre FROM track;")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })?;
    let mut all = Vec::new();
    for row in rows {
        all.push(row?);
    }
    drop(stmt);
    for (id, artist, album_artist, genre) in &all {
        replace_track_artists_genres(
            conn,
            *id,
            artist.as_deref(),
            album_artist.as_deref(),
            genre.as_deref(),
            &settings.artist_separators,
            &settings.genre_separators,
        )?;
    }
    Ok(all.len())
}

// ---------------------------------------------------------------------------
// Orden natural (collation NATURAL)
// ---------------------------------------------------------------------------

/// Comparación natural sin distinguir mayúsculas ASCII: las secuencias de dígitos se comparan
/// por valor numérico ("Track 2" < "Track 10"; "01" == "1"). El resto de bytes UTF-8 se compara
/// en orden binario (equivale al orden de puntos de código), igual que `NOCASE`.
pub fn natural_cmp(a: &[u8], b: &[u8]) -> Ordering {
    // Atajo: cadenas idénticas (`memcmp`), frecuente al ordenar columnas con valores repetidos.
    if a == b {
        return Ordering::Equal;
    }
    let (la, lb) = (a.len(), b.len());
    // Prefijo común idéntico (búsqueda binaria con `memcmp`): se salta sin comparar byte a byte,
    // retrocediendo al inicio de la secuencia de dígitos en curso si el prefijo acaba en una.
    let (mut lo, mut hi) = (0usize, la.min(lb));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if a[..mid] == b[..mid] {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    while lo > 0 && a[lo - 1].is_ascii_digit() {
        lo -= 1;
    }
    let (mut i, mut j) = (lo, lo);
    while i < la && j < lb {
        let (ca, cb) = (a[i], b[j]);
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            // Saltar ceros a la izquierda (conservando al menos un dígito).
            while i + 1 < la && a[i] == b'0' && a[i + 1].is_ascii_digit() {
                i += 1;
            }
            while j + 1 < lb && b[j] == b'0' && b[j + 1].is_ascii_digit() {
                j += 1;
            }
            let mut ea = i;
            while ea < la && a[ea].is_ascii_digit() {
                ea += 1;
            }
            let mut eb = j;
            while eb < lb && b[eb].is_ascii_digit() {
                eb += 1;
            }
            let ord = (ea - i)
                .cmp(&(eb - j))
                .then_with(|| a[i..ea].cmp(&b[j..eb]));
            if ord != Ordering::Equal {
                return ord;
            }
            i = ea;
            j = eb;
            continue;
        }
        if ca != cb {
            let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
            if ord != Ordering::Equal {
                return ord;
            }
        }
        i += 1;
        j += 1;
    }
    // Una de las dos cadenas terminó: la más corta va primero.
    (la - i).cmp(&(lb - j))
}

/// Registra la *collation* `NATURAL` en la conexión (feature `collation` de `rusqlite`).
///
/// El comparador no tiene estado; las cadenas llegan como UTF-8 y se comparan por bytes con
/// [`natural_cmp`].
pub fn register_natural_collation(conn: &Connection) -> AppResult<()> {
    conn.create_collation("NATURAL", |a: &str, b: &str| {
        natural_cmp(a.as_bytes(), b.as_bytes())
    })
    .map_err(|e| AppError::Db(format!("No se pudo registrar la collation NATURAL: {e}")))
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    fn seps() -> Vec<String> {
        Settings::default().artist_separators
    }

    #[test]
    fn natural_cmp_orders_numbers_by_value() {
        assert_eq!(natural_cmp(b"Track 2", b"Track 10"), Ordering::Less);
        assert_eq!(natural_cmp(b"track 10", b"Track 9"), Ordering::Greater);
        assert_eq!(natural_cmp(b"abc", b"ABC"), Ordering::Equal);
        assert_eq!(natural_cmp(b"a01", b"a1"), Ordering::Equal);
        assert_eq!(natural_cmp(b"a", b"ab"), Ordering::Less);
    }

    #[test]
    fn split_feat_inside_parentheses() {
        let out = split_artists(Some("A (feat. B & C)"), None, &seps());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "A");
        assert_eq!(out[0].role, ArtistRole::Main);
        assert_eq!(out[1].name, "B & C");
        assert_eq!(out[1].role, ArtistRole::Feat);
    }

    #[test]
    fn split_does_not_cut_words() {
        let out = split_artists(Some("Daft Punk"), None, &seps());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "Daft Punk");
    }
}
