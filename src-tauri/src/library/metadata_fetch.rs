//! Búsqueda de metadatos en línea (v5): Deezer (principal) e iTunes Search (respaldo), ambos
//! gratuitos y sin clave. Devuelve candidatos puntuados por parecido con la pista.
//!
//! Privacidad: las peticiones solo contienen el título y el artista buscados (nunca datos del
//! usuario) y se hacen únicamente cuando el usuario las pide o activa `metadataAutoFetch`.

use std::time::Duration;

use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::library::cover_fetch::{build_http_client, is_allowed_url, MAX_COVER_BYTES};
use crate::state::{TrackDetail, TrackPatch};

/// Raíz de la API pública de Deezer.
pub const DEEZER_BASE: &str = "https://api.deezer.com";
/// Raíz de iTunes Search.
pub const ITUNES_BASE: &str = "https://itunes.apple.com";
/// Puntuación mínima para aplicar un candidato sin confirmación (`tracks_metadata_autofill`).
pub const AUTOFILL_MIN_SCORE: f64 = 0.8;
/// Candidatos devueltos como máximo por `track_metadata_search`.
const MAX_CANDIDATES: usize = 8;
/// Candidatos de Deezer que se completan con año, número de pista y género.
const DEEZER_ENRICH_LIMIT: usize = 4;

// ---------------------------------------------------------------------------
// Tipos IPC (`docs/contracts/ipc.md` §2.16)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MetadataSource {
    Deezer,
    Itunes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataCandidate {
    pub source: MetadataSource,
    pub source_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub track_no: Option<i32>,
    pub disc_no: Option<i32>,
    pub genre: Option<String>,
    pub duration_ms: Option<i64>,
    pub cover_url: Option<String>,
    pub thumb_url: Option<String>,
    pub score: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataApplyOptions {
    pub overwrite: bool,
    pub include_cover: bool,
    pub write_to_file: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataAutofillResult {
    pub updated: usize,
    pub unchanged: usize,
    pub not_found: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataProgressEvent {
    pub done: usize,
    pub total: usize,
    pub track_id: Option<i64>,
}

/// Direcciones de los servicios (sustituibles en los tests por un servidor local).
#[derive(Debug, Clone)]
pub struct MetadataEndpoints {
    pub deezer: String,
    pub itunes: String,
}

impl Default for MetadataEndpoints {
    fn default() -> Self {
        Self {
            deezer: DEEZER_BASE.to_string(),
            itunes: ITUNES_BASE.to_string(),
        }
    }
}

/// Lo que se busca: título y artista ya limpios, duración para desempatar y texto libre opcional.
#[derive(Debug, Clone, Default)]
pub struct MetadataQuery {
    pub title: String,
    pub artist: Option<String>,
    pub duration_ms: Option<i64>,
    /// Búsqueda manual escrita por el usuario (sustituye a título + artista en la petición).
    pub free_text: Option<String>,
}

impl MetadataQuery {
    /// Consulta a partir de la pista (título limpio de sufijos de YouTube, primer artista).
    pub fn from_track(detail: &TrackDetail, free_text: Option<&str>) -> Self {
        let raw_title = detail
            .title
            .clone()
            .or_else(|| {
                std::path::Path::new(&detail.path)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        let artist = detail
            .artist
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty());
        Self {
            title: clean_title(&raw_title, artist),
            artist: artist.map(str::to_string),
            duration_ms: detail.duration_ms,
            free_text: free_text
                .map(str::trim)
                .filter(|q| !q.is_empty())
                .map(str::to_string),
        }
    }

    fn primary_artist(&self) -> Option<String> {
        self.artist
            .as_deref()
            .map(primary_artist)
            .filter(|a| !a.is_empty())
    }

    /// Texto de búsqueda libre: el manual, o "artista título".
    fn plain_term(&self) -> String {
        if let Some(q) = &self.free_text {
            return q.clone();
        }
        match self.primary_artist() {
            Some(a) => format!("{a} {}", self.title),
            None => self.title.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Limpieza y comparación de texto
// ---------------------------------------------------------------------------

/// Palabras que delatan un añadido de YouTube entre paréntesis o corchetes.
const NOISE_WORDS: [&str; 16] = [
    "official",
    "oficial",
    "video",
    "vídeo",
    "audio",
    "lyric",
    "lyrics",
    "letra",
    "visualizer",
    "visualiser",
    "hd",
    "4k",
    "mv",
    "m/v",
    "clip",
    "music",
];

/// Quita de un título de YouTube los añadidos tipo "(Official Video)", "[Lyrics]", "ft. X" y el
/// prefijo "Artista - " si coincide con el artista de la pista.
pub fn clean_title(title: &str, artist: Option<&str>) -> String {
    let mut out = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(start) = rest.find(['(', '[']) {
        let close = if rest[start..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(len) = rest[start..].find(close) else {
            break;
        };
        let inner = rest[start + 1..start + len].to_lowercase();
        out.push_str(&rest[..start]);
        let noisy = inner.starts_with("feat")
            || inner.starts_with("ft.")
            || inner.starts_with("ft ")
            || inner
                .split(|c: char| !c.is_alphanumeric() && c != '/')
                .any(|w| NOISE_WORDS.contains(&w));
        if !noisy {
            out.push_str(&rest[start..=start + len]);
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);

    // "ft. X" / "feat. X" fuera de paréntesis.
    let lower = out.to_lowercase();
    for marker in [" feat. ", " feat ", " ft. ", " ft "] {
        if let Some(pos) = lower.find(marker) {
            out.truncate(pos);
            break;
        }
    }

    // "Artista - Título" → "Título".
    if let Some((left, right)) = out.split_once(" - ") {
        let matches_artist = artist
            .map(primary_artist)
            .is_some_and(|a| fold(left).contains(&fold(&a)) || fold(&a).contains(&fold(left)));
        if matches_artist && !right.trim().is_empty() {
            out = right.to_string();
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Primer artista de una lista "A, B", "A & B", "A feat. B".
fn primary_artist(artist: &str) -> String {
    let lower = artist.to_lowercase();
    let mut cut = artist.len();
    for sep in [",", " & ", " feat", " ft.", " x ", ";", " y "] {
        if let Some(pos) = lower.find(sep) {
            cut = cut.min(pos);
        }
    }
    artist[..cut].trim().to_string()
}

/// Minúsculas, sin acentos y solo letras/dígitos separados por un espacio.
fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.chars().flat_map(char::to_lowercase) {
        let ch = match ch {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            '\'' | '’' => continue,
            c => c,
        };
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim_end().to_string()
}

/// Parecido entre dos textos en `0..1` (igualdad, inclusión o coeficiente de Dice por palabras).
fn similarity(a: &str, b: &str) -> f64 {
    let (a, b) = (fold(a), fold(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    if a.contains(&b) || b.contains(&a) {
        return 0.85;
    }
    let ta: Vec<&str> = a.split(' ').collect();
    let tb: Vec<&str> = b.split(' ').collect();
    let common = ta.iter().filter(|w| tb.contains(w)).count();
    (2 * common) as f64 / (ta.len() + tb.len()) as f64
}

/// "Various Artists", "Varios Artistas"… no son un artista real.
fn is_various(name: &str) -> bool {
    let f = fold(name);
    ["various", "varios", "varias", "divers"]
        .iter()
        .any(|w| f.contains(w))
}

/// Nombres de artista de la pista ("A, B", "A & B", "A feat. B"…), en su grafía local.
pub fn split_artists(artist: &str) -> Vec<String> {
    let mut names = vec![artist.to_string()];
    for sep in [",", ";", " & ", " feat. ", " feat ", " ft. ", " x ", " y "] {
        names = names
            .iter()
            .flat_map(|n| {
                let lower = n.to_lowercase();
                let mut parts = Vec::new();
                let mut start = 0;
                while let Some(pos) = lower[start..].find(sep) {
                    parts.push(n[start..start + pos].to_string());
                    start += pos + sep.len();
                }
                parts.push(n[start..].to_string());
                parts
            })
            .collect();
    }
    names
        .into_iter()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect()
}

/// Si `name` es uno de los artistas de la pista escrito de otra forma ("Bbno$" frente a
/// "bbno$"), devuelve la grafía que ya usa la pista para no duplicar artistas.
fn local_spelling(detail: &TrackDetail, name: &str) -> String {
    detail
        .artist
        .as_deref()
        .map(split_artists)
        .unwrap_or_default()
        .into_iter()
        .chain(detail.album_artist.clone())
        .find(|local| fold(local) == fold(name))
        .unwrap_or_else(|| name.to_string())
}

/// Recopilatorios: se prefieren los álbumes originales.
fn looks_like_compilation(album: &str) -> bool {
    let a = fold(album);
    [
        "hits",
        "greatest",
        "best of",
        "now that",
        "various",
        "compilation",
        "workout",
        "party",
        "top 100",
        "top 50",
        "kids",
        "karaoke",
        "tribute",
        "playlist",
    ]
    .iter()
    .any(|w| a.contains(w))
}

/// Puntuación `0..1` de un candidato frente a la consulta.
pub fn score_candidate(query: &MetadataQuery, c: &MetadataCandidate) -> f64 {
    let title_ref = query.free_text.as_deref().unwrap_or(&query.title);
    let title_sim = similarity(&clean_title(&c.title, Some(&c.artist)), title_ref)
        .max(similarity(&c.title, title_ref));
    let artist_sim = match query.primary_artist() {
        Some(a) => similarity(&a, &c.artist).max(similarity(
            query.artist.as_deref().unwrap_or_default(),
            &c.artist,
        )),
        None => 0.5,
    };
    let duration_sim = match (query.duration_ms, c.duration_ms) {
        (Some(q), Some(d)) => {
            let diff = (q - d).abs() as f64 / 1000.0;
            if diff <= 3.0 {
                1.0
            } else {
                (1.0 - (diff - 3.0) / 27.0).max(0.0)
            }
        }
        _ => 0.5,
    };
    let mut score = 0.55 * title_sim + 0.3 * artist_sim + 0.15 * duration_sim;
    if c.album.as_deref().is_some_and(looks_like_compilation) {
        score -= 0.1;
    }
    // Sencillo (álbum = título): a igualdad, gana el álbum original.
    if c.album
        .as_deref()
        .is_some_and(|a| fold(a) == fold(&c.title))
    {
        score -= 0.05;
    }
    (score.clamp(0.0, 1.0) * 1000.0).round() / 1000.0
}

fn year_from_date(date: &str) -> Option<i32> {
    date.get(..4)
        .and_then(|y| y.parse().ok())
        .filter(|y| (1900..=2100).contains(y))
}

/// "Believer - Single" → "Believer".
fn clean_album(album: &str) -> String {
    album
        .trim_end_matches(" - Single")
        .trim_end_matches(" - EP")
        .trim()
        .to_string()
}

// ---------------------------------------------------------------------------
// Deezer
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct DeezerSearch {
    #[serde(default)]
    data: Vec<DeezerTrack>,
}

#[derive(Deserialize)]
struct DeezerTrack {
    id: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    duration: Option<i64>,
    artist: Option<DeezerArtist>,
    album: Option<DeezerAlbum>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    track_position: Option<i32>,
    #[serde(default)]
    disk_number: Option<i32>,
}

#[derive(Deserialize)]
struct DeezerArtist {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct DeezerAlbum {
    id: Option<i64>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    cover_medium: Option<String>,
    #[serde(default)]
    cover_xl: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    genres: Option<DeezerGenres>,
    artist: Option<DeezerArtist>,
}

#[derive(Deserialize)]
struct DeezerGenres {
    #[serde(default)]
    data: Vec<DeezerArtist>,
}

fn deezer_to_candidate(t: &DeezerTrack) -> Option<MetadataCandidate> {
    let artist = t.artist.as_ref()?.name.trim().to_string();
    if t.title.trim().is_empty() || artist.is_empty() {
        return None;
    }
    let album = t.album.as_ref();
    Some(MetadataCandidate {
        source: MetadataSource::Deezer,
        source_id: t.id.to_string(),
        title: t.title.trim().to_string(),
        artist: artist.clone(),
        album: album
            .and_then(|a| a.title.as_deref())
            .map(clean_album)
            .filter(|a| !a.is_empty()),
        album_artist: None,
        year: t
            .release_date
            .as_deref()
            .or(album.and_then(|a| a.release_date.as_deref()))
            .and_then(year_from_date),
        track_no: t.track_position.filter(|n| *n > 0),
        disc_no: t.disk_number.filter(|n| *n > 0),
        genre: None,
        duration_ms: t.duration.filter(|d| *d > 0).map(|d| d * 1000),
        cover_url: album.and_then(|a| a.cover_xl.clone()),
        thumb_url: album.and_then(|a| a.cover_medium.clone()),
        score: 0.0,
    })
}

async fn get_json<T: for<'de> Deserialize<'de>>(
    client: &Client,
    url: Url,
    service: &str,
) -> AppResult<T> {
    if !is_allowed_url(&url) {
        return Err(AppError::Network(format!("{service} requiere HTTPS")));
    }
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Network(format!("No se pudo consultar {service}: {e}")))?;
    if !response.status().is_success() {
        return Err(AppError::Network(format!(
            "{service} respondió HTTP {}",
            response.status()
        )));
    }
    response
        .json()
        .await
        .map_err(|e| AppError::Network(format!("Respuesta de {service} no válida: {e}")))
}

fn endpoint(base: &str, path: &str) -> AppResult<Url> {
    Url::parse(&format!("{}/{path}", base.trim_end_matches('/')))
        .map_err(|e| AppError::Internal(format!("URL de servicio no válida: {e}")))
}

async fn deezer_search(
    client: &Client,
    endpoints: &MetadataEndpoints,
    query: &MetadataQuery,
) -> AppResult<Vec<MetadataCandidate>> {
    let mut terms = Vec::new();
    if query.free_text.is_none() {
        if let Some(artist) = query.primary_artist() {
            terms.push(format!(
                "artist:\"{}\" track:\"{}\"",
                artist.replace('"', ""),
                query.title.replace('"', "")
            ));
        }
    }
    terms.push(query.plain_term());

    for term in terms {
        let mut url = endpoint(&endpoints.deezer, "search")?;
        url.query_pairs_mut()
            .append_pair("q", &term)
            .append_pair("limit", "10");
        let found: DeezerSearch = get_json(client, url, "Deezer").await?;
        let candidates: Vec<MetadataCandidate> =
            found.data.iter().filter_map(deezer_to_candidate).collect();
        if !candidates.is_empty() {
            return Ok(candidates);
        }
    }
    Ok(Vec::new())
}

/// Completa un candidato de Deezer con año, número de pista/disco y género (2 peticiones).
async fn deezer_enrich(client: &Client, endpoints: &MetadataEndpoints, c: &mut MetadataCandidate) {
    let Ok(url) = endpoint(&endpoints.deezer, &format!("track/{}", c.source_id)) else {
        return;
    };
    let Ok(track) = get_json::<DeezerTrack>(client, url, "Deezer").await else {
        return;
    };
    if let Some(full) = deezer_to_candidate(&track) {
        c.year = full.year.or(c.year);
        c.track_no = full.track_no.or(c.track_no);
        c.disc_no = full.disc_no.or(c.disc_no);
    }
    let Some(album_id) = track.album.as_ref().and_then(|a| a.id) else {
        return;
    };
    let Ok(url) = endpoint(&endpoints.deezer, &format!("album/{album_id}")) else {
        return;
    };
    if let Ok(album) = get_json::<DeezerAlbum>(client, url, "Deezer").await {
        c.genre = album
            .genres
            .and_then(|g| g.data.into_iter().next())
            .map(|g| g.name)
            .filter(|g| !g.trim().is_empty());
        c.album_artist = album
            .artist
            .map(|a| a.name)
            .filter(|a| !a.trim().is_empty() && !is_various(a));
        // El año del álbum es el de publicación original; el de la pista puede ser de reedición.
        if let Some(year) = album.release_date.as_deref().and_then(year_from_date) {
            c.year = Some(year);
        }
    }
}

// ---------------------------------------------------------------------------
// iTunes Search
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ItunesSearch {
    #[serde(default)]
    results: Vec<ItunesTrack>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItunesTrack {
    track_id: Option<i64>,
    #[serde(default)]
    track_name: Option<String>,
    #[serde(default)]
    artist_name: Option<String>,
    #[serde(default)]
    collection_name: Option<String>,
    #[serde(default)]
    collection_artist_name: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    track_number: Option<i32>,
    #[serde(default)]
    disc_number: Option<i32>,
    #[serde(default)]
    primary_genre_name: Option<String>,
    #[serde(default)]
    track_time_millis: Option<i64>,
    #[serde(default)]
    artwork_url100: Option<String>,
}

fn itunes_to_candidate(t: &ItunesTrack) -> Option<MetadataCandidate> {
    let title = t.track_name.as_deref()?.trim().to_string();
    let artist = t.artist_name.as_deref()?.trim().to_string();
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    let art = t.artwork_url100.as_deref();
    Some(MetadataCandidate {
        source: MetadataSource::Itunes,
        source_id: t.track_id?.to_string(),
        title,
        artist: artist.clone(),
        album: t
            .collection_name
            .as_deref()
            .map(clean_album)
            .filter(|a| !a.is_empty()),
        album_artist: t
            .collection_artist_name
            .clone()
            .filter(|a| !is_various(a))
            .or(Some(artist)),
        year: t.release_date.as_deref().and_then(year_from_date),
        track_no: t.track_number.filter(|n| *n > 0),
        disc_no: t.disc_number.filter(|n| *n > 0),
        genre: t.primary_genre_name.clone().filter(|g| !g.is_empty()),
        duration_ms: t.track_time_millis.filter(|d| *d > 0),
        cover_url: art.map(|u| u.replace("100x100bb", "1000x1000bb")),
        thumb_url: art.map(|u| u.replace("100x100bb", "200x200bb")),
        score: 0.0,
    })
}

async fn itunes_search(
    client: &Client,
    endpoints: &MetadataEndpoints,
    query: &MetadataQuery,
) -> AppResult<Vec<MetadataCandidate>> {
    let mut url = endpoint(&endpoints.itunes, "search")?;
    url.query_pairs_mut()
        .append_pair("term", &query.plain_term())
        .append_pair("media", "music")
        .append_pair("entity", "song")
        .append_pair("limit", "10");
    let found: ItunesSearch = get_json(client, url, "iTunes").await?;
    Ok(found
        .results
        .iter()
        .filter_map(itunes_to_candidate)
        .collect())
}

// ---------------------------------------------------------------------------
// Búsqueda combinada
// ---------------------------------------------------------------------------

/// Cómo se busca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    /// Búsqueda manual: las dos fuentes y varios candidatos completados.
    Interactive,
    /// Autocompletado: iTunes solo si Deezer no da una coincidencia segura (iTunes limita a
    /// ~20 peticiones por minuto) y solo se completa el mejor candidato.
    Autofill,
}

/// Busca en Deezer e iTunes, puntúa y ordena. Solo falla si fallan todas las fuentes usadas.
pub async fn search_candidates(
    endpoints: &MetadataEndpoints,
    query: &MetadataQuery,
    mode: SearchMode,
) -> AppResult<Vec<MetadataCandidate>> {
    if query.title.trim().is_empty() && query.free_text.is_none() {
        return Err(AppError::InvalidInput(
            "La pista no tiene título que buscar".into(),
        ));
    }
    let client = build_http_client(Duration::from_secs(15))?;

    let mut all = Vec::new();
    let mut errors = Vec::new();
    match deezer_search(&client, endpoints, query).await {
        Ok(list) => all.extend(list),
        Err(e) => errors.push(e),
    }
    for c in &mut all {
        c.score = score_candidate(query, c);
    }
    let deezer_is_enough = all.iter().any(|c| c.score >= AUTOFILL_MIN_SCORE);
    if mode == SearchMode::Interactive || !deezer_is_enough {
        match itunes_search(&client, endpoints, query).await {
            Ok(list) => all.extend(list.into_iter().map(|mut c| {
                c.score = score_candidate(query, &c);
                c
            })),
            Err(e) => errors.push(e),
        }
    }
    if all.is_empty() {
        if let Some(e) = errors.into_iter().next() {
            return Err(e);
        }
        return Ok(Vec::new());
    }

    sort_candidates(&mut all);
    all.truncate(MAX_CANDIDATES);

    let enrich = match mode {
        SearchMode::Interactive => DEEZER_ENRICH_LIMIT,
        SearchMode::Autofill => 1,
    };
    let mut enriched = 0;
    for c in all.iter_mut() {
        if enriched >= enrich {
            break;
        }
        if c.source == MetadataSource::Deezer {
            deezer_enrich(&client, endpoints, c).await;
            enriched += 1;
        }
    }
    Ok(all)
}

/// Orden: puntuación desc.; a igualdad, el que trae más datos.
fn sort_candidates(list: &mut [MetadataCandidate]) {
    let richness = |c: &MetadataCandidate| {
        [
            c.album.is_some(),
            c.year.is_some(),
            c.cover_url.is_some(),
            c.genre.is_some(),
        ]
        .iter()
        .filter(|b| **b)
        .count()
    };
    list.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| richness(b).cmp(&richness(a)))
    });
}

// ---------------------------------------------------------------------------
// Aplicación
// ---------------------------------------------------------------------------

fn is_blank(v: Option<&str>) -> bool {
    v.is_none_or(|s| s.trim().is_empty())
}

/// Parche con los campos del candidato que se pueden aplicar: sin `overwrite` solo los vacíos,
/// y título/artista nunca. `None` si no hay nada que cambiar.
pub fn build_patch(
    detail: &TrackDetail,
    c: &MetadataCandidate,
    overwrite: bool,
) -> Option<TrackPatch> {
    let mut patch = TrackPatch::default();
    let mut changed = false;

    let mut text = |current: Option<&str>, new: Option<&String>| -> Option<Option<String>> {
        let new = new.map(|s| s.trim()).filter(|s| !s.is_empty())?;
        if (overwrite || is_blank(current)) && current != Some(new) {
            changed = true;
            return Some(Some(new.to_string()));
        }
        None
    };
    if overwrite {
        patch.title = text(detail.title.as_deref(), Some(&c.title));
        patch.artist = text(detail.artist.as_deref(), Some(&c.artist));
    }
    patch.album = text(detail.album.as_deref(), c.album.as_ref());
    let album_artist = c.album_artist.as_deref().map(|a| local_spelling(detail, a));
    patch.album_artist = text(detail.album_artist.as_deref(), album_artist.as_ref());
    patch.genre = text(detail.genre.as_deref(), c.genre.as_ref());

    let mut number = |current: Option<i32>, new: Option<i32>| -> Option<Option<i32>> {
        let new = new?;
        if (overwrite || current.is_none()) && current != Some(new) {
            changed = true;
            return Some(Some(new));
        }
        None
    };
    patch.year = number(detail.year, c.year);
    patch.track_no = number(detail.track_no, c.track_no);
    patch.disc_no = number(detail.disc_no, c.disc_no);

    changed.then_some(patch)
}

/// `true` si la portada puede descargarse: HTTPS de las CDN de Deezer o Apple (o bucle local en tests).
pub fn is_allowed_cover_url(url: &Url) -> bool {
    if !is_allowed_url(url) {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    #[cfg(test)]
    if host == "127.0.0.1" || host == "localhost" {
        return true;
    }
    let host = host.to_ascii_lowercase();
    ["dzcdn.net", "mzstatic.com"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// Descarga la portada del candidato (máx. 10 MB).
pub async fn download_cover(cover_url: &str) -> AppResult<Vec<u8>> {
    let url = Url::parse(cover_url)
        .map_err(|_| AppError::InvalidInput("URL de portada no válida".into()))?;
    if !is_allowed_cover_url(&url) {
        return Err(AppError::InvalidInput(
            "La portada debe venir de Deezer o iTunes por HTTPS".into(),
        ));
    }
    let client = build_http_client(Duration::from_secs(20))?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Network(format!("No se pudo descargar la portada: {e}")))?;
    if !response.status().is_success() {
        return Err(AppError::Network(format!(
            "La portada respondió HTTP {}",
            response.status()
        )));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AppError::Network(format!("Descarga de portada incompleta: {e}")))?;
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return Err(AppError::Network("Portada vacía o demasiado grande".into()));
    }
    Ok(bytes.to_vec())
}

// ---------------------------------------------------------------------------
// Imagen de artista (Deezer)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct DeezerArtistSearch {
    #[serde(default)]
    data: Vec<DeezerArtistHit>,
}

#[derive(Deserialize)]
struct DeezerArtistHit {
    #[serde(default)]
    name: String,
    #[serde(default)]
    picture_xl: Option<String>,
}

/// URL de la foto del artista en Deezer si el nombre coincide exactamente (sin mayúsculas ni
/// acentos). Deezer devuelve una imagen genérica (`/artist//`) para artistas sin foto: se ignora.
pub async fn artist_picture_url(
    endpoints: &MetadataEndpoints,
    artist: &str,
) -> AppResult<Option<String>> {
    let artist = artist.trim();
    if artist.is_empty() || is_various(artist) {
        return Ok(None);
    }
    let client = build_http_client(Duration::from_secs(15))?;
    let mut url = endpoint(&endpoints.deezer, "search/artist")?;
    url.query_pairs_mut()
        .append_pair("q", artist)
        .append_pair("limit", "5");
    let found: DeezerArtistSearch = get_json(&client, url, "Deezer").await?;
    Ok(found
        .data
        .into_iter()
        .find(|a| fold(&a.name) == fold(artist))
        .and_then(|a| a.picture_xl)
        .filter(|u| !u.is_empty() && !u.contains("/artist//")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn cand(title: &str, artist: &str, album: Option<&str>, dur: Option<i64>) -> MetadataCandidate {
        MetadataCandidate {
            source: MetadataSource::Deezer,
            source_id: "1".into(),
            title: title.into(),
            artist: artist.into(),
            album: album.map(str::to_string),
            album_artist: None,
            year: None,
            track_no: None,
            disc_no: None,
            genre: None,
            duration_ms: dur,
            cover_url: None,
            thumb_url: None,
            score: 0.0,
        }
    }

    fn query(title: &str, artist: Option<&str>, dur: Option<i64>) -> MetadataQuery {
        MetadataQuery {
            title: clean_title(title, artist),
            artist: artist.map(str::to_string),
            duration_ms: dur,
            free_text: None,
        }
    }

    #[test]
    fn clean_title_removes_youtube_noise() {
        assert_eq!(
            clean_title("Believer (Official Music Video)", None),
            "Believer"
        );
        assert_eq!(
            clean_title("Imagine Dragons - Bones [Lyrics]", Some("Imagine Dragons")),
            "Bones"
        );
        assert_eq!(
            clean_title("Bang Bang (feat. Adam Levine)", None),
            "Bang Bang"
        );
        assert_eq!(
            clean_title("Cake By The Ocean ft. X", None),
            "Cake By The Ocean"
        );
        assert_eq!(clean_title("Song (Acoustic)", None), "Song (Acoustic)");
        assert_eq!(clean_title("Other - Song", Some("Someone")), "Other - Song");
    }

    #[test]
    fn primary_artist_takes_first_name() {
        assert_eq!(primary_artist("K'NAAN, Adam Levine"), "K'NAAN");
        assert_eq!(primary_artist("Ado"), "Ado");
        assert_eq!(primary_artist("A & B"), "A");
    }

    #[test]
    fn exact_match_scores_high_and_compilation_lower() {
        let q = query("Believer", Some("Imagine Dragons"), Some(204_000));
        let exact = cand("Believer", "Imagine Dragons", Some("Evolve"), Some(204_000));
        let comp = cand(
            "Believer",
            "Imagine Dragons",
            Some("Pop Hits 2017"),
            Some(204_000),
        );
        let other = cand("Believe", "Cher", Some("Believe"), Some(239_000));
        let s_exact = score_candidate(&q, &exact);
        assert!(s_exact >= AUTOFILL_MIN_SCORE, "{s_exact}");
        assert!(score_candidate(&q, &comp) < s_exact);
        assert!(score_candidate(&q, &other) < AUTOFILL_MIN_SCORE);
    }

    #[test]
    fn album_version_beats_single() {
        let q = query("As It Was", Some("Harry Styles"), Some(167_000));
        let single = cand(
            "As It Was",
            "Harry Styles",
            Some("As It Was"),
            Some(167_000),
        );
        let album = cand(
            "As It Was",
            "Harry Styles",
            Some("Harry's House"),
            Some(167_000),
        );
        let s_single = score_candidate(&q, &single);
        assert!(score_candidate(&q, &album) > s_single);
        assert!(s_single >= AUTOFILL_MIN_SCORE);
    }

    #[test]
    fn accents_and_case_do_not_matter() {
        assert_eq!(similarity("Canción ÁRBOL", "cancion arbol"), 1.0);
    }

    fn detail() -> TrackDetail {
        serde_json::from_value(serde_json::json!({
            "id": 1, "rootId": 1, "path": "C:/a.m4a", "title": "Believer",
            "artist": "Imagine Dragons", "album": null, "albumArtist": null,
            "trackNo": null, "discNo": null, "year": 2020, "genre": null,
            "durationMs": 204000, "artworkPath": null, "dominantColor": null,
            "favorite": false, "playCount": 0, "lastPlayedAt": null, "addedAt": 0,
            "missing": false, "size": 1, "mtime": 0, "ctime": null, "sampleRate": null,
            "bitrate": null, "codec": null, "replaygainDb": null, "rootKind": "local",
            "links": []
        }))
        .expect("TrackDetail de prueba")
    }

    #[test]
    fn patch_fills_only_empty_fields_unless_overwrite() {
        let mut c = cand("Believer!", "Imagine Dragons", Some("Evolve"), None);
        c.year = Some(2017);
        c.genre = Some("Rock".into());
        let d = detail();

        let p = build_patch(&d, &c, false).expect("hay cambios");
        assert_eq!(p.album, Some(Some("Evolve".into())));
        assert_eq!(p.genre, Some(Some("Rock".into())));
        assert_eq!(p.year, None, "el año existente se conserva");
        assert_eq!(p.title, None, "el título nunca se toca sin overwrite");

        let p = build_patch(&d, &c, true).expect("hay cambios");
        assert_eq!(p.year, Some(Some(2017)));
        assert_eq!(p.title, Some(Some("Believer!".into())));

        let empty = cand("Believer", "Imagine Dragons", None, None);
        assert!(build_patch(&d, &empty, false).is_none());
    }

    #[test]
    fn album_artist_keeps_local_spelling_and_skips_various() {
        let mut d = detail();
        d.artist = Some("bbno$, Rich Brian".into());
        let mut c = cand("x", "Bbno$", Some("Album"), None);
        c.album_artist = Some("Bbno$".into());
        let p = build_patch(&d, &c, false).expect("hay cambios");
        assert_eq!(p.album_artist, Some(Some("bbno$".into())));
        assert!(is_various("Varios Artistas"));
        assert!(is_various("Various Artists"));
        assert!(!is_various("Imagine Dragons"));
        assert_eq!(
            split_artists("Gorillaz, Shaun Ryder & Roses Gabor"),
            ["Gorillaz", "Shaun Ryder", "Roses Gabor"]
        );
    }

    #[test]
    fn cover_urls_are_restricted_to_known_cdns() {
        let ok = |s: &str| is_allowed_cover_url(&Url::parse(s).unwrap());
        assert!(ok(
            "https://e-cdns-images.dzcdn.net/images/cover/x/1000x1000.jpg"
        ));
        assert!(ok(
            "https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg"
        ));
        assert!(!ok("https://evil.com/dzcdn.net.jpg"));
        assert!(!ok("http://e-cdns-images.dzcdn.net/x.jpg"));
        assert!(!ok("https://notdzcdn.net/x.jpg"));
    }

    /// Servidor HTTP local que responde por prefijo de ruta.
    fn start_server(routes: HashMap<&'static str, String>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                loop {
                    let mut h = String::new();
                    match reader.read_line(&mut h) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if h == "\r\n" || h == "\n" => break,
                        Ok(_) => {}
                    }
                }
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let body = routes
                    .iter()
                    .filter(|(p, _)| path.starts_with(*p))
                    .max_by_key(|(p, _)| p.len())
                    .map(|(_, b)| b.clone());
                let (status, body) = match body {
                    Some(b) => ("200 OK", b),
                    None => ("404 Not Found", String::new()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    #[test]
    fn search_combines_sources_and_enriches_best_deezer_hit() {
        let mut routes = HashMap::new();
        routes.insert(
            "/dz/search",
            serde_json::json!({"data": [
                {"id": 7, "title": "Believer", "duration": 204,
                 "artist": {"name": "Imagine Dragons"},
                 "album": {"id": 70, "title": "Evolve", "cover_medium": "https://e-cdns-images.dzcdn.net/m.jpg",
                           "cover_xl": "https://e-cdns-images.dzcdn.net/xl.jpg"}},
                {"id": 8, "title": "Believe", "duration": 239,
                 "artist": {"name": "Cher"}, "album": {"id": 80, "title": "Believe"}}
            ]})
            .to_string(),
        );
        routes.insert(
            "/dz/track/7",
            serde_json::json!({"id": 7, "title": "Believer", "release_date": "2017-02-01",
                "track_position": 3, "disk_number": 1, "artist": {"name": "Imagine Dragons"},
                "album": {"id": 70, "title": "Evolve"}})
            .to_string(),
        );
        routes.insert(
            "/dz/album/70",
            serde_json::json!({"id": 70, "title": "Evolve", "genres": {"data": [{"name": "Rock"}]},
                "artist": {"name": "Imagine Dragons"}})
            .to_string(),
        );
        routes.insert(
            "/it/search",
            serde_json::json!({"results": [
                {"trackId": 99, "trackName": "Believer", "artistName": "Imagine Dragons",
                 "collectionName": "Evolve", "releaseDate": "2017-06-23T07:00:00Z",
                 "trackNumber": 3, "discNumber": 1, "primaryGenreName": "Alternative",
                 "trackTimeMillis": 204347,
                 "artworkUrl100": "https://is1-ssl.mzstatic.com/a/100x100bb.jpg"}
            ]})
            .to_string(),
        );
        routes.insert(
            "/dz/search/artist",
            serde_json::json!({"data": [
                {"name": "Imagine Dragons", "picture_xl": "https://e-cdns-images.dzcdn.net/images/artist/abc/1000x1000.jpg"},
                {"name": "Sin Foto", "picture_xl": "https://e-cdns-images.dzcdn.net/images/artist//1000x1000.jpg"}
            ]})
            .to_string(),
        );
        let base = start_server(routes);
        let endpoints = MetadataEndpoints {
            deezer: format!("{base}/dz"),
            itunes: format!("{base}/it"),
        };
        let q = query(
            "Believer (Official Video)",
            Some("Imagine Dragons"),
            Some(204_383),
        );

        let list = tauri::async_runtime::block_on(search_candidates(
            &endpoints,
            &q,
            SearchMode::Interactive,
        ))
        .expect("búsqueda");

        // En autocompletado Deezer basta: iTunes no se consulta.
        let auto =
            tauri::async_runtime::block_on(search_candidates(&endpoints, &q, SearchMode::Autofill))
                .expect("búsqueda");
        assert!(auto.iter().all(|c| c.source == MetadataSource::Deezer));
        assert_eq!(auto[0].genre.as_deref(), Some("Rock"));

        assert_eq!(list.len(), 3);
        assert!(list[0].score >= AUTOFILL_MIN_SCORE);
        let dz = list
            .iter()
            .find(|c| c.source == MetadataSource::Deezer && c.source_id == "7")
            .unwrap();
        assert_eq!(dz.year, Some(2017));
        assert_eq!(dz.track_no, Some(3));
        assert_eq!(dz.genre.as_deref(), Some("Rock"));
        assert_eq!(dz.album_artist.as_deref(), Some("Imagine Dragons"));
        let it = list
            .iter()
            .find(|c| c.source == MetadataSource::Itunes)
            .unwrap();
        assert_eq!(
            it.cover_url.as_deref(),
            Some("https://is1-ssl.mzstatic.com/a/1000x1000bb.jpg")
        );
        assert_eq!(list.last().unwrap().artist, "Cher");

        let pic = tauri::async_runtime::block_on(artist_picture_url(&endpoints, "imagine dragons"))
            .expect("artista");
        assert_eq!(
            pic.as_deref(),
            Some("https://e-cdns-images.dzcdn.net/images/artist/abc/1000x1000.jpg")
        );
        let none = tauri::async_runtime::block_on(artist_picture_url(&endpoints, "Sin Foto"))
            .expect("artista");
        assert_eq!(none, None);
    }
}
