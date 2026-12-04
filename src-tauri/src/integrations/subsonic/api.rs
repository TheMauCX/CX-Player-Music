//! Endpoints de solo lectura de la API Subsonic 1.16 (`ipc.md` §2.13, nota "Subsonic").
//!
//! Identificadores estables: `tr-<id>` (pista), `al-<hash>` (álbum), `ar-<hash>` (artista) y
//! `pl-<id>` (lista). `<hash>` son los 16 primeros dígitos hexadecimales del SHA-1 del nombre.
//! Los identificadores recibidos se validan de forma estricta: cualquier otra forma (incluidas
//! rutas) se rechaza sin tocar el sistema de archivos.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, ToSql};
use sha1::{Digest, Sha1};

use super::auth::{self, AuthResult};
use super::http::{self, Method, Params, RangeSpec, Request};
use super::response::{self, Elem, Format};
use super::{Shared, LIBRARY_TTL};
use crate::db::{repo_playlists, repo_stats, repo_tracks};
use crate::error::AppError;
use crate::library::lyrics;
use crate::state::SmartPlaylistRules;

const UNKNOWN_ARTIST: &str = "Artista desconocido";
const ALBUM_KEY_SQL: &str = "COALESCE(NULLIF(TRIM(t.album), ''), 'Álbum desconocido')";
/// Tamaño máximo de una miniatura de la caché que se sirve.
const MAX_COVER_BYTES: u64 = 16 * 1024 * 1024;
const STREAM_CHUNK: usize = 64 * 1024;
const MAX_LIST_SIZE: i64 = 500;
const MAX_SEARCH_COUNT: i64 = 1000;

// Códigos de error de la API Subsonic.
const ERR_GENERIC: i64 = 0;
const ERR_MISSING: i64 = 10;
const ERR_AUTH: i64 = 40;
const ERR_NOT_FOUND: i64 = 70;

/// Respuesta a una IP bloqueada por fuerza bruta (código 40, sin evaluar credenciales).
pub(crate) const BLOCKED_MESSAGE: &str =
    "Demasiados intentos fallidos desde esta dirección. Espera unos minutos e inténtalo de nuevo.";

enum ApiError {
    Missing(&'static str),
    NotFound,
    Generic(String),
}

impl ApiError {
    fn to_response(&self) -> Elem {
        match self {
            Self::Missing(p) => response::failed(
                ERR_MISSING,
                &format!("Falta el parámetro obligatorio «{p}»."),
            ),
            Self::NotFound => response::failed(ERR_NOT_FOUND, "No se encontró el recurso pedido."),
            Self::Generic(m) => response::failed(ERR_GENERIC, m),
        }
    }
}

impl From<AppError> for ApiError {
    fn from(err: AppError) -> Self {
        match err {
            AppError::NotFound(_) => Self::NotFound,
            // No se filtran detalles internos (rutas, SQL) al cliente.
            _ => Self::Generic("Error interno del servidor.".to_string()),
        }
    }
}

type ApiResult<T> = Result<T, ApiError>;
type Body = Option<(&'static str, Elem)>;

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

fn name_hash(name: &str) -> String {
    let digest = Sha1::digest(name.as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn album_id(name: &str) -> String {
    format!("al-{}", name_hash(name))
}

pub(crate) fn artist_id(name: &str) -> String {
    format!("ar-{}", name_hash(name))
}

fn parse_num_id(raw: &str, prefix: &str) -> Option<i64> {
    let digits = raw.strip_prefix(prefix)?;
    if digits.is_empty() || digits.len() > 18 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `tr-<id>` → id de pista.
pub(crate) fn parse_track_id(raw: &str) -> Option<i64> {
    parse_num_id(raw, "tr-")
}

fn parse_playlist_id(raw: &str) -> Option<i64> {
    parse_num_id(raw, "pl-")
}

/// Valida `al-<16 hex>` / `ar-<16 hex>` y devuelve el identificador tal cual.
fn parse_hash_id<'a>(raw: &'a str, prefix: &str) -> Option<&'a str> {
    let hex = raw.strip_prefix(prefix)?;
    (hex.len() == 16 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then_some(raw)
}

fn required<'a>(params: &'a Params, key: &'static str) -> ApiResult<&'a str> {
    params
        .get(key)
        .filter(|v| !v.is_empty())
        .ok_or(ApiError::Missing(key))
}

fn int_param(params: &Params, key: &str, default: i64, min: i64, max: i64) -> i64 {
    params
        .get(key)
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(default)
        .clamp(min, max)
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

/// Fecha ISO 8601 UTC (`2024-01-31T12:00:00.000Z`) a partir de segundos Unix.
pub(crate) fn iso8601(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Algoritmo `civil_from_days` (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn suffix_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

fn content_type_for(suffix: &str) -> &'static str {
    match suffix {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/ogg",
        "m4a" | "m4b" | "mp4" | "aac" | "alac" => "audio/mp4",
        "wav" => "audio/wav",
        "aif" | "aiff" => "audio/aiff",
        "wma" => "audio/x-ms-wma",
        "ape" => "audio/x-ape",
        "wv" => "audio/x-wavpack",
        _ => "application/octet-stream",
    }
}

fn non_empty(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|s| !s.is_empty())
}

/// Generador pseudoaleatorio simple (splitmix64) para `getAlbumList2?type=random`.
fn shuffle<T>(items: &mut [T]) {
    let mut state = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    for i in (1..items.len()).rev() {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let j = (z % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

// ---------------------------------------------------------------------------
// Instantánea de álbumes y artistas
// ---------------------------------------------------------------------------

pub(crate) struct AlbumInfo {
    name: String,
    id: String,
    artist: String,
    artist_id: String,
    year: Option<i64>,
    genre: Option<String>,
    song_count: i64,
    duration_ms: i64,
    created: i64,
    newest: i64,
    play_count: i64,
    last_played: Option<i64>,
    starred: bool,
    rating: Option<f64>,
    /// `artwork.id` de la portada (propia del álbum o de sus pistas).
    cover: Option<i64>,
}

pub(crate) struct ArtistInfo {
    name: String,
    id: String,
    albums: Vec<usize>,
    /// `artwork.id` de la imagen propia del artista.
    cover: Option<i64>,
}

pub(crate) struct Library {
    albums: Vec<AlbumInfo>,
    artists: Vec<ArtistInfo>,
    album_by_id: HashMap<String, usize>,
    album_by_name: HashMap<String, usize>,
    artist_by_id: HashMap<String, usize>,
}

impl Library {
    fn album(&self, id: &str) -> Option<&AlbumInfo> {
        self.album_by_id.get(id).map(|&i| &self.albums[i])
    }

    fn artist(&self, id: &str) -> Option<&ArtistInfo> {
        self.artist_by_id.get(id).map(|&i| &self.artists[i])
    }

    fn artist_cover(&self, artist: &ArtistInfo) -> Option<i64> {
        artist
            .cover
            .or_else(|| artist.albums.iter().find_map(|&i| self.albums[i].cover))
    }
}

fn build_library(conn: &Connection, root: Option<i64>) -> Result<Library, AppError> {
    let sql = format!(
        r#"
        SELECT
            {ALBUM_KEY_SQL} AS album_name,
            COALESCE(MAX(NULLIF(TRIM(t.album_artist), '')), MAX(NULLIF(TRIM(t.artist), '')),
                     'Artista desconocido') AS album_artist,
            MAX(t.year), MAX(NULLIF(TRIM(t.genre), '')), COUNT(t.id),
            COALESCE(SUM(t.duration_ms), 0), MIN(t.added_at), MAX(t.added_at),
            COALESCE(SUM(t.play_count), 0), MAX(t.last_played_at), MAX(t.favorite),
            AVG(t.rating), COALESCE(MAX(ac.artwork_id), MAX(t.artwork_id))
        FROM track t
        LEFT JOIN album_cover ac ON ac.album = {ALBUM_KEY_SQL}
        WHERE t.missing = 0 AND (?1 IS NULL OR t.root_id = ?1)
        GROUP BY album_name
        ORDER BY album_name COLLATE NOCASE ASC;
        "#
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([root], |r| {
        let name: String = r.get(0)?;
        let artist: String = r.get(1)?;
        Ok(AlbumInfo {
            id: album_id(&name),
            artist_id: artist_id(&artist),
            name,
            artist,
            year: r.get(2)?,
            genre: r.get(3)?,
            song_count: r.get(4)?,
            duration_ms: r.get(5)?,
            created: r.get::<_, Option<i64>>(6)?.unwrap_or(0),
            newest: r.get::<_, Option<i64>>(7)?.unwrap_or(0),
            play_count: r.get(8)?,
            last_played: r.get(9)?,
            starred: r.get::<_, Option<i64>>(10)?.unwrap_or(0) != 0,
            rating: r.get(11)?,
            cover: r.get(12)?,
        })
    })?;
    let mut albums = Vec::new();
    for row in rows {
        albums.push(row?);
    }

    let mut covers: HashMap<String, i64> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT artist, artwork_id FROM artist_cover;")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (artist, id) = row?;
            covers.insert(artist, id);
        }
    }

    let mut artists: Vec<ArtistInfo> = Vec::new();
    let mut artist_by_id: HashMap<String, usize> = HashMap::new();
    for (i, album) in albums.iter().enumerate() {
        let idx = *artist_by_id
            .entry(album.artist_id.clone())
            .or_insert_with(|| {
                artists.push(ArtistInfo {
                    name: album.artist.clone(),
                    id: album.artist_id.clone(),
                    albums: Vec::new(),
                    cover: covers.get(&album.artist).copied(),
                });
                artists.len() - 1
            });
        artists[idx].albums.push(i);
    }
    artists.sort_by_key(|a| a.name.to_lowercase());
    let artist_by_id = artists
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.clone(), i))
        .collect();
    let album_by_id = albums
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.clone(), i))
        .collect();
    let album_by_name = albums
        .iter()
        .enumerate()
        .map(|(i, a)| (a.name.clone(), i))
        .collect();
    Ok(Library {
        albums,
        artists,
        album_by_id,
        album_by_name,
        artist_by_id,
    })
}

/// Instantánea global (sin filtro de carpeta), cacheada [`LIBRARY_TTL`].
fn library(shared: &Shared) -> ApiResult<Arc<Library>> {
    if let Ok(cache) = shared.library.lock() {
        if let Some((at, lib)) = cache.as_ref() {
            if at.elapsed() < LIBRARY_TTL {
                return Ok(Arc::clone(lib));
            }
        }
    }
    let lib = Arc::new(shared.db.read(|conn| build_library(conn, None))?);
    if let Ok(mut cache) = shared.library.lock() {
        *cache = Some((Instant::now(), Arc::clone(&lib)));
    }
    Ok(lib)
}

/// Instantánea filtrada por `musicFolderId` (si llega) o la global.
fn library_for(shared: &Shared, params: &Params) -> ApiResult<Arc<Library>> {
    match params.get("musicFolderId").map(|v| v.trim().parse::<i64>()) {
        Some(Ok(root)) => Ok(Arc::new(
            shared.db.read(|conn| build_library(conn, Some(root)))?,
        )),
        Some(Err(_)) => Err(ApiError::NotFound),
        None => library(shared),
    }
}

// ---------------------------------------------------------------------------
// Elementos
// ---------------------------------------------------------------------------

fn album_elem(a: &AlbumInfo) -> Elem {
    let mut e = Elem::new()
        .str("id", &a.id)
        .str("name", &a.name)
        .str("artist", &a.artist)
        .str("artistId", &a.artist_id);
    if a.cover.is_some() {
        e = e.str("coverArt", &a.id);
    }
    e = e
        .int("songCount", a.song_count)
        .int("duration", a.duration_ms / 1000)
        .int("playCount", a.play_count)
        .str("created", iso8601(a.created))
        .opt_int("year", a.year)
        .opt_str("genre", a.genre.as_deref());
    if a.starred {
        e = e.str("starred", iso8601(a.created));
    }
    e
}

fn artist_elem(lib: &Library, a: &ArtistInfo) -> Elem {
    let mut e = Elem::new()
        .str("id", &a.id)
        .str("name", &a.name)
        .int("albumCount", a.albums.len() as i64);
    if lib.artist_cover(a).is_some() {
        e = e.str("coverArt", &a.id);
    }
    e
}

struct SongRow {
    id: i64,
    title: Option<String>,
    artist: Option<String>,
    album_artist: Option<String>,
    album: String,
    track_no: Option<i64>,
    disc_no: Option<i64>,
    year: Option<i64>,
    genre: Option<String>,
    duration_ms: Option<i64>,
    size: i64,
    bitrate: Option<i64>,
    path: String,
    added_at: i64,
    play_count: i64,
    favorite: bool,
    rating: Option<i64>,
    artwork_id: Option<i64>,
}

const SONG_COLUMNS: &str = "t.id, t.title, t.artist, t.album_artist, \
    COALESCE(NULLIF(TRIM(t.album), ''), 'Álbum desconocido'), t.track_no, t.disc_no, t.year, \
    t.genre, t.duration_ms, t.size, t.bitrate, t.path, t.added_at, t.play_count, t.favorite, \
    t.rating, t.artwork_id";

fn map_song(r: &rusqlite::Row<'_>) -> rusqlite::Result<SongRow> {
    Ok(SongRow {
        id: r.get(0)?,
        title: r.get(1)?,
        artist: r.get(2)?,
        album_artist: r.get(3)?,
        album: r.get(4)?,
        track_no: r.get(5)?,
        disc_no: r.get(6)?,
        year: r.get(7)?,
        genre: r.get(8)?,
        duration_ms: r.get(9)?,
        size: r.get(10)?,
        bitrate: r.get(11)?,
        path: r.get(12)?,
        added_at: r.get(13)?,
        play_count: r.get(14)?,
        favorite: r.get::<_, i64>(15)? != 0,
        rating: r.get(16)?,
        artwork_id: r.get(17)?,
    })
}

/// Pistas disponibles que cumplen `filter` (SQL con parámetros posicionales).
fn query_songs(
    conn: &Connection,
    filter: &str,
    tail: &str,
    params: &[&dyn ToSql],
) -> Result<Vec<SongRow>, AppError> {
    let sql =
        format!("SELECT {SONG_COLUMNS} FROM track t WHERE t.missing = 0 AND ({filter}) {tail};");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params, map_song)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn songs_by_ids(conn: &Connection, ids: &[i64]) -> Result<Vec<SongRow>, AppError> {
    let sql = format!("SELECT {SONG_COLUMNS} FROM track t WHERE t.missing = 0 AND t.id = ?1;");
    let mut stmt = conn.prepare(&sql)?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(song) = stmt.query_row([id], map_song).optional()? {
            out.push(song);
        }
    }
    Ok(out)
}

fn song_elem(lib: &Library, s: &SongRow) -> Elem {
    let title = non_empty(s.title.as_deref()).map_or_else(
        || {
            Path::new(&s.path)
                .file_stem()
                .and_then(|f| f.to_str())
                .unwrap_or("Pista sin título")
                .to_string()
        },
        str::to_string,
    );
    let artist = non_empty(s.artist.as_deref())
        .or_else(|| non_empty(s.album_artist.as_deref()))
        .unwrap_or(UNKNOWN_ARTIST);
    let album = lib.album_by_name.get(&s.album).map(|&i| &lib.albums[i]);
    let al_id = album_id(&s.album);
    let ar_id = album.map_or_else(|| artist_id(artist), |a| a.artist_id.clone());
    let suffix = suffix_of(&s.path);
    let mut e = Elem::new()
        .str("id", format!("tr-{}", s.id))
        .str("parent", &al_id)
        .bool("isDir", false)
        .str("title", title)
        .str("album", &s.album)
        .str("artist", artist)
        .opt_int("track", s.track_no)
        .opt_int("discNumber", s.disc_no)
        .opt_int("year", s.year)
        .opt_str("genre", non_empty(s.genre.as_deref()));
    if s.artwork_id.is_some() {
        e = e.str("coverArt", format!("tr-{}", s.id));
    } else if album.is_some_and(|a| a.cover.is_some()) {
        e = e.str("coverArt", &al_id);
    }
    e = e
        .int("size", s.size)
        .str("contentType", content_type_for(&suffix))
        .str("suffix", suffix)
        .opt_int("duration", s.duration_ms.map(|d| d / 1000))
        .opt_int("bitRate", s.bitrate)
        .int("playCount", s.play_count)
        .str("created", iso8601(s.added_at))
        .str("albumId", &al_id)
        .str("artistId", ar_id)
        .str("type", "music")
        .bool("isVideo", false)
        .opt_int("userRating", s.rating);
    if s.favorite {
        e = e.str("starred", iso8601(s.added_at));
    }
    e
}

fn songs_elems(lib: &Library, songs: &[SongRow]) -> Vec<Elem> {
    songs.iter().map(|s| song_elem(lib, s)).collect()
}

// ---------------------------------------------------------------------------
// Endpoints
// ---------------------------------------------------------------------------

fn music_folders(shared: &Shared) -> ApiResult<Body> {
    let roots = shared.db.read(repo_tracks::list_roots)?;
    let folders = roots
        .iter()
        .map(|r| {
            let name = Path::new(&r.path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Música")
                .to_string();
            Elem::new().int("id", r.id).str("name", name)
        })
        .collect();
    Ok(Some((
        "musicFolders",
        Elem::new().list("musicFolder", folders),
    )))
}

fn index_letter(name: &str) -> String {
    match name.chars().next() {
        Some(c) if c.is_alphabetic() => c.to_uppercase().collect(),
        _ => "#".to_string(),
    }
}

fn artist_indexes(lib: &Library) -> Vec<Elem> {
    let mut groups: Vec<(String, Vec<Elem>)> = Vec::new();
    for artist in &lib.artists {
        let letter = index_letter(&artist.name);
        let elem = artist_elem(lib, artist);
        match groups.iter_mut().find(|(l, _)| *l == letter) {
            Some((_, list)) => list.push(elem),
            None => groups.push((letter, vec![elem])),
        }
    }
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    groups
        .into_iter()
        .map(|(letter, list)| Elem::new().str("name", letter).list("artist", list))
        .collect()
}

fn indexes(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let lib = library_for(shared, params)?;
    Ok(Some((
        "indexes",
        Elem::new()
            .int("lastModified", now_secs() * 1000)
            .str("ignoredArticles", "")
            .list("index", artist_indexes(&lib)),
    )))
}

fn artists(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let lib = library_for(shared, params)?;
    Ok(Some((
        "artists",
        Elem::new()
            .str("ignoredArticles", "")
            .list("index", artist_indexes(&lib)),
    )))
}

fn artist(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let id = parse_hash_id(required(params, "id")?, "ar-").ok_or(ApiError::NotFound)?;
    let lib = library(shared)?;
    let artist = lib.artist(id).ok_or(ApiError::NotFound)?;
    let albums = artist
        .albums
        .iter()
        .map(|&i| album_elem(&lib.albums[i]))
        .collect();
    Ok(Some((
        "artist",
        artist_elem(&lib, artist).list("album", albums),
    )))
}

fn album(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let id = parse_hash_id(required(params, "id")?, "al-").ok_or(ApiError::NotFound)?;
    let lib = library(shared)?;
    let album = lib.album(id).ok_or(ApiError::NotFound)?;
    let name = album.name.clone();
    let songs = shared.db.read(|conn| {
        query_songs(
            conn,
            &format!("{ALBUM_KEY_SQL} = ?1"),
            "ORDER BY COALESCE(t.disc_no, 0), COALESCE(t.track_no, 0), t.title COLLATE NOCASE",
            &[&name],
        )
    })?;
    Ok(Some((
        "album",
        album_elem(album).list("song", songs_elems(&lib, &songs)),
    )))
}

fn song(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let id = parse_track_id(required(params, "id")?).ok_or(ApiError::NotFound)?;
    let lib = library(shared)?;
    let songs = shared.db.read(|conn| songs_by_ids(conn, &[id]))?;
    let song = songs.first().ok_or(ApiError::NotFound)?;
    Ok(Some(("song", song_elem(&lib, song))))
}

fn album_list2(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let kind = required(params, "type")?;
    let size = int_param(params, "size", 10, 0, MAX_LIST_SIZE) as usize;
    let offset = int_param(params, "offset", 0, 0, i64::MAX) as usize;
    let lib = library_for(shared, params)?;
    let mut list: Vec<&AlbumInfo> = lib.albums.iter().collect();
    let by_name =
        |a: &&AlbumInfo, b: &&AlbumInfo| a.name.to_lowercase().cmp(&b.name.to_lowercase());
    match kind {
        "random" => shuffle(&mut list),
        "newest" => list.sort_by(|a, b| b.newest.cmp(&a.newest).then_with(|| by_name(a, b))),
        "frequent" => {
            list.retain(|a| a.play_count > 0);
            list.sort_by(|a, b| b.play_count.cmp(&a.play_count).then_with(|| by_name(a, b)));
        }
        "recent" => {
            list.retain(|a| a.last_played.is_some());
            list.sort_by_key(|a| std::cmp::Reverse(a.last_played));
        }
        "alphabeticalByName" => list.sort_by(by_name),
        "alphabeticalByArtist" => list.sort_by(|a, b| {
            a.artist
                .to_lowercase()
                .cmp(&b.artist.to_lowercase())
                .then_with(|| by_name(a, b))
        }),
        "starred" => list.retain(|a| a.starred),
        "highest" => {
            list.retain(|a| a.rating.is_some());
            list.sort_by(|a, b| {
                b.rating
                    .unwrap_or(0.0)
                    .total_cmp(&a.rating.unwrap_or(0.0))
                    .then_with(|| by_name(a, b))
            });
        }
        "byYear" => {
            let from = required(params, "fromYear")?
                .trim()
                .parse::<i64>()
                .map_err(|_| ApiError::Missing("fromYear"))?;
            let to = required(params, "toYear")?
                .trim()
                .parse::<i64>()
                .map_err(|_| ApiError::Missing("toYear"))?;
            let (lo, hi) = (from.min(to), from.max(to));
            list.retain(|a| a.year.is_some_and(|y| y >= lo && y <= hi));
            if from <= to {
                list.sort_by(|a, b| a.year.cmp(&b.year).then_with(|| by_name(a, b)));
            } else {
                list.sort_by(|a, b| b.year.cmp(&a.year).then_with(|| by_name(a, b)));
            }
        }
        "byGenre" => {
            let genre = required(params, "genre")?.to_lowercase();
            list.retain(|a| {
                a.genre
                    .as_deref()
                    .is_some_and(|g| g.to_lowercase() == genre)
            });
        }
        _ => {
            return Err(ApiError::Generic(format!(
                "Tipo de lista no admitido: {kind}."
            )))
        }
    }
    let albums = list
        .into_iter()
        .skip(offset)
        .take(size)
        .map(album_elem)
        .collect();
    Ok(Some(("albumList2", Elem::new().list("album", albums))))
}

fn matches_terms(haystack: &str, terms: &[String]) -> bool {
    let hay = haystack.to_lowercase();
    terms.iter().all(|t| hay.contains(t.as_str()))
}

fn search3(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let raw = params.get("query").unwrap_or_default().trim();
    // Symfonium y otros sincronizan con `query=""`: se trata como "todo".
    let query = raw.trim_matches('"').trim();
    let artist_count = int_param(params, "artistCount", 20, 0, MAX_SEARCH_COUNT) as usize;
    let artist_offset = int_param(params, "artistOffset", 0, 0, i64::MAX) as usize;
    let album_count = int_param(params, "albumCount", 20, 0, MAX_SEARCH_COUNT) as usize;
    let album_offset = int_param(params, "albumOffset", 0, 0, i64::MAX) as usize;
    let song_count = int_param(params, "songCount", 20, 0, MAX_SEARCH_COUNT);
    let song_offset = int_param(params, "songOffset", 0, 0, i64::MAX / 2);
    let root: Option<i64> = match params.get("musicFolderId") {
        Some(v) => Some(v.trim().parse().map_err(|_| ApiError::NotFound)?),
        None => None,
    };

    let lib = library_for(shared, params)?;
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();

    let artists: Vec<Elem> = lib
        .artists
        .iter()
        .filter(|a| matches_terms(&a.name, &terms))
        .skip(artist_offset)
        .take(artist_count)
        .map(|a| artist_elem(&lib, a))
        .collect();
    let albums: Vec<Elem> = lib
        .albums
        .iter()
        .filter(|a| matches_terms(&format!("{} {}", a.name, a.artist), &terms))
        .skip(album_offset)
        .take(album_count)
        .map(album_elem)
        .collect();

    let songs = if song_count == 0 {
        Vec::new()
    } else if terms.is_empty() {
        shared.db.read(|conn| {
            query_songs(
                conn,
                "?1 IS NULL OR t.root_id = ?1",
                "ORDER BY t.id ASC LIMIT ?2 OFFSET ?3",
                &[&root, &song_count, &song_offset],
            )
        })?
    } else {
        match repo_tracks::escape_fts5_query(query) {
            Some(fts) => shared.db.read(|conn| {
                query_songs(
                    conn,
                    "t.id IN (SELECT rowid FROM track_fts WHERE track_fts MATCH ?1) \
                     AND (?2 IS NULL OR t.root_id = ?2)",
                    "ORDER BY t.title COLLATE NOCASE ASC, t.id ASC LIMIT ?3 OFFSET ?4",
                    &[&fts, &root, &song_count, &song_offset],
                )
            })?,
            None => Vec::new(),
        }
    };
    let global = library(shared)?;
    Ok(Some((
        "searchResult3",
        Elem::new()
            .list("artist", artists)
            .list("album", albums)
            .list("song", songs_elems(&global, &songs)),
    )))
}

/// Pistas de una lista (normal o inteligente), en orden.
fn playlist_songs(
    conn: &Connection,
    rules_json: Option<&str>,
    id: i64,
) -> Result<Vec<SongRow>, AppError> {
    if let Some(rules) = rules_json.and_then(|r| serde_json::from_str::<SmartPlaylistRules>(r).ok())
    {
        let ids: Vec<i64> = repo_tracks::evaluate_smart_playlist_tracks(conn, &rules)?
            .into_iter()
            .map(|t| t.id)
            .collect();
        return songs_by_ids(conn, &ids);
    }
    let sql = format!(
        "SELECT {SONG_COLUMNS} FROM playlist_track pt JOIN track t ON t.id = pt.track_id \
         WHERE pt.playlist_id = ?1 AND t.missing = 0 ORDER BY pt.position ASC;"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([id], map_song)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn playlist_elem(shared: &Shared, p: &crate::state::Playlist, songs: &[SongRow]) -> Elem {
    let duration: i64 = songs.iter().filter_map(|s| s.duration_ms).sum::<i64>() / 1000;
    let mut e = Elem::new()
        .str("id", format!("pl-{}", p.id))
        .str("name", &p.name)
        .str("owner", &shared.creds.username)
        .bool("public", false)
        .int("songCount", songs.len() as i64)
        .int("duration", duration)
        .str("created", iso8601(p.created_at))
        .str("changed", iso8601(p.created_at));
    if songs.iter().any(|s| s.artwork_id.is_some()) {
        e = e.str("coverArt", format!("pl-{}", p.id));
    }
    e
}

fn playlists(shared: &Shared) -> ApiResult<Body> {
    let items = shared.db.read(|conn| {
        let mut out = Vec::new();
        for p in repo_playlists::list_playlists(conn)? {
            let songs = playlist_songs(conn, p.rules_json.as_deref(), p.id)?;
            out.push(playlist_elem(shared, &p, &songs));
        }
        Ok(out)
    })?;
    Ok(Some(("playlists", Elem::new().list("playlist", items))))
}

fn playlist(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let id = parse_playlist_id(required(params, "id")?).ok_or(ApiError::NotFound)?;
    let lib = library(shared)?;
    let (p, songs) = shared.db.read(|conn| {
        let p = repo_playlists::get_playlist(conn, id)?;
        let songs = playlist_songs(conn, p.rules_json.as_deref(), p.id)?;
        Ok((p, songs))
    })?;
    Ok(Some((
        "playlist",
        playlist_elem(shared, &p, &songs).list("entry", songs_elems(&lib, &songs)),
    )))
}

fn lyrics_for(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let artist = non_empty(params.get("artist"));
    let title = non_empty(params.get("title"));
    let mut elem = Elem::new()
        .opt_str("artist", artist)
        .opt_str("title", title);
    let Some(title) = title else {
        return Ok(Some(("lyrics", elem)));
    };
    // Solo rutas de la base de datos: el cliente nunca indica archivos.
    let found = shared.db.read(|conn| {
        Ok(conn
            .query_row(
                "SELECT id, path, lyrics_lrc, lyrics_txt FROM track t
                 WHERE t.missing = 0 AND t.title = ?1 COLLATE NOCASE
                   AND (?2 IS NULL OR t.artist = ?2 COLLATE NOCASE
                        OR t.album_artist = ?2 COLLATE NOCASE)
                 ORDER BY t.id ASC LIMIT 1;",
                rusqlite::params![title, artist],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()?)
    })?;
    if let Some((id, path, lrc, txt)) = found {
        let data = lyrics::resolve_track_lyrics(id, Path::new(&path), lrc, txt);
        let text = data
            .plain_text
            .filter(|t| !t.trim().is_empty())
            .or_else(|| data.synced_lrc.map(|l| lyrics::plain_text_from_lrc(&l)));
        if let Some(text) = text {
            elem = elem.text(text);
        }
    }
    Ok(Some(("lyrics", elem)))
}

/// `scrobble`: única escritura del servidor (`record_listen`). `submission=false` ("ahora
/// suena") no escribe nada.
fn scrobble(shared: &Shared, params: &Params) -> ApiResult<Body> {
    let ids = params.all("id");
    if ids.is_empty() {
        return Err(ApiError::Missing("id"));
    }
    let submission = params
        .get("submission")
        .is_none_or(|v| !v.eq_ignore_ascii_case("false"));
    let parsed: Vec<i64> = ids
        .iter()
        .map(|raw| parse_track_id(raw).ok_or(ApiError::NotFound))
        .collect::<ApiResult<_>>()?;
    if !submission {
        return Ok(None);
    }
    let times = params.all("time");
    for (i, track_id) in parsed.iter().enumerate() {
        let played_at = times
            .get(i)
            .and_then(|t| t.trim().parse::<i64>().ok())
            .map_or_else(now_secs, |ms| ms / 1000);
        shared.db.write(|conn| {
            let duration: Option<i64> = conn
                .query_row(
                    "SELECT duration_ms FROM track WHERE id = ?1 AND missing = 0;",
                    [track_id],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or_else(|| AppError::NotFound(format!("Track {track_id} not found")))?;
            repo_stats::record_listen(conn, *track_id, played_at, duration.unwrap_or(0), false)
        })?;
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// Binarios: stream y portadas
// ---------------------------------------------------------------------------

/// Ruta del audio de una pista, **solo** si sale de la base de datos y queda dentro de su raíz.
fn track_file(shared: &Shared, id: i64) -> ApiResult<std::path::PathBuf> {
    let (path, root) = shared
        .db
        .read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT t.path, ro.path FROM track t JOIN root ro ON ro.id = t.root_id
                     WHERE t.id = ?1 AND t.missing = 0;",
                    [id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?)
        })?
        .ok_or(ApiError::NotFound)?;
    let path = Path::new(&path);
    if !path.is_absolute() {
        return Err(ApiError::NotFound);
    }
    let canon = path.canonicalize().map_err(|_| ApiError::NotFound)?;
    let canon_root = Path::new(&root)
        .canonicalize()
        .map_err(|_| ApiError::NotFound)?;
    if !canon.starts_with(&canon_root) || !canon.is_file() {
        return Err(ApiError::NotFound);
    }
    Ok(canon)
}

fn send_api(
    stream: &mut TcpStream,
    format: Format,
    root: &Elem,
    keep_alive: bool,
    head_only: bool,
) -> io::Result<bool> {
    let body = response::render(root, format);
    http::write_full(
        stream,
        200,
        format.content_type(),
        &body,
        keep_alive,
        head_only,
        &[("Cache-Control", "no-store".to_string())],
    )?;
    Ok(keep_alive)
}

fn stream_track(
    shared: &Shared,
    stream: &mut TcpStream,
    req: &Request,
    format: Format,
    keep_alive: bool,
    head_only: bool,
) -> io::Result<bool> {
    let resolved = required(&req.params, "id")
        .and_then(|raw| parse_track_id(raw).ok_or(ApiError::NotFound))
        .and_then(|id| track_file(shared, id));
    let path = match resolved {
        Ok(p) => p,
        Err(e) => return send_api(stream, format, &e.to_response(), keep_alive, head_only),
    };
    let Ok(mut file) = File::open(&path) else {
        return send_api(
            stream,
            format,
            &ApiError::NotFound.to_response(),
            keep_alive,
            head_only,
        );
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let content_type = content_type_for(&suffix_of(&path.to_string_lossy()));
    let accept = ("Accept-Ranges", "bytes".to_string());

    let (status, start, count, extra) = match http::parse_range(req.range.as_deref(), len) {
        RangeSpec::Full => (200, 0, len, vec![accept]),
        RangeSpec::Partial { start, end } => (
            206,
            start,
            end - start + 1,
            vec![
                accept,
                ("Content-Range", format!("bytes {start}-{end}/{len}")),
            ],
        ),
        RangeSpec::Unsatisfiable => {
            http::write_full(
                stream,
                416,
                "text/plain; charset=utf-8",
                b"",
                keep_alive,
                head_only,
                &[accept, ("Content-Range", format!("bytes */{len}"))],
            )?;
            return Ok(keep_alive);
        }
    };

    if head_only {
        http::write_head(stream, status, content_type, count, keep_alive, &extra)?;
        stream.flush()?;
        return Ok(keep_alive);
    }

    let Some(_slot) = shared.acquire_stream() else {
        http::write_full(
            stream,
            503,
            "text/plain; charset=utf-8",
            b"Demasiadas reproducciones simultaneas",
            false,
            false,
            &[("Retry-After", "5".to_string())],
        )?;
        return Ok(false);
    };

    file.seek(SeekFrom::Start(start))?;
    http::write_head(stream, status, content_type, count, keep_alive, &extra)?;
    let mut buf = vec![0u8; STREAM_CHUNK];
    let mut remaining = count;
    while remaining > 0 {
        if shared.is_shutdown() {
            return Ok(false);
        }
        let want = usize::try_from(remaining.min(STREAM_CHUNK as u64)).unwrap_or(STREAM_CHUNK);
        let n = file.read(&mut buf[..want])?;
        if n == 0 {
            // El archivo se acortó mientras se servía: se corta la conexión.
            return Ok(false);
        }
        stream.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    stream.flush()?;
    Ok(keep_alive)
}

/// `artwork.id` de la portada pedida (siempre resuelta desde la base de datos).
fn cover_artwork_id(shared: &Shared, raw: &str) -> ApiResult<i64> {
    if let Some(track_id) = parse_track_id(raw) {
        return shared
            .db
            .read(|conn| {
                Ok(conn
                    .query_row(
                        "SELECT artwork_id FROM track WHERE id = ?1 AND missing = 0;",
                        [track_id],
                        |r| r.get::<_, Option<i64>>(0),
                    )
                    .optional()?
                    .flatten())
            })?
            .ok_or(ApiError::NotFound);
    }
    if let Some(playlist_id) = parse_playlist_id(raw) {
        return shared
            .db
            .read(|conn| {
                let p = repo_playlists::get_playlist(conn, playlist_id)?;
                let songs = playlist_songs(conn, p.rules_json.as_deref(), p.id)?;
                Ok(songs.iter().find_map(|s| s.artwork_id))
            })?
            .ok_or(ApiError::NotFound);
    }
    if let Some(id) = parse_hash_id(raw, "al-") {
        let lib = library(shared)?;
        return lib
            .album(id)
            .and_then(|a| a.cover)
            .ok_or(ApiError::NotFound);
    }
    if let Some(id) = parse_hash_id(raw, "ar-") {
        let lib = library(shared)?;
        return lib
            .artist(id)
            .and_then(|a| lib.artist_cover(a))
            .ok_or(ApiError::NotFound);
    }
    Err(ApiError::NotFound)
}

/// Miniatura de la caché `cxcover`: solo `<40 hex>.jpg` dentro de la carpeta de portadas.
fn cover_file(shared: &Shared, artwork_id: i64) -> ApiResult<std::path::PathBuf> {
    let cache_path: String = shared
        .db
        .read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT cache_path FROM artwork WHERE id = ?1;",
                    [artwork_id],
                    |r| r.get(0),
                )
                .optional()?)
        })?
        .ok_or(ApiError::NotFound)?;
    let name = Path::new(&cache_path)
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(ApiError::NotFound)?;
    let valid = name.len() == 44
        && name.ends_with(".jpg")
        && name[..40].bytes().all(|b| b.is_ascii_hexdigit());
    if !valid {
        return Err(ApiError::NotFound);
    }
    Ok(shared.covers_dir.join(name))
}

fn cover_art(
    shared: &Shared,
    stream: &mut TcpStream,
    req: &Request,
    format: Format,
    keep_alive: bool,
    head_only: bool,
) -> io::Result<bool> {
    let bytes = required(&req.params, "id")
        .and_then(|raw| cover_artwork_id(shared, raw))
        .and_then(|id| cover_file(shared, id))
        .and_then(|path| {
            let file = File::open(&path).map_err(|_| ApiError::NotFound)?;
            let mut bytes = Vec::new();
            file.take(MAX_COVER_BYTES)
                .read_to_end(&mut bytes)
                .map_err(|_| ApiError::NotFound)?;
            Ok(bytes)
        });
    match bytes {
        Ok(bytes) => {
            http::write_full(
                stream,
                200,
                "image/jpeg",
                &bytes,
                keep_alive,
                head_only,
                &[("Cache-Control", "private, max-age=86400".to_string())],
            )?;
            Ok(keep_alive)
        }
        Err(e) => send_api(stream, format, &e.to_response(), keep_alive, head_only),
    }
}

// ---------------------------------------------------------------------------
// Despacho
// ---------------------------------------------------------------------------

/// Nombre del método a partir de `/rest/<método>[.view]` (solo alfanumérico).
fn endpoint_name(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("/rest/")?;
    let name = rest.strip_suffix(".view").unwrap_or(rest);
    (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(name)
}

/// Atiende una petición. Devuelve si la conexión puede seguir abierta.
pub(crate) fn dispatch(
    shared: &Shared,
    stream: &mut TcpStream,
    peer: IpAddr,
    req: &Request,
    keep_alive: bool,
) -> io::Result<bool> {
    if req.method == Method::Options {
        http::write_full(
            stream,
            204,
            "text/plain; charset=utf-8",
            b"",
            keep_alive,
            false,
            &[
                (
                    "Access-Control-Allow-Methods",
                    "GET, HEAD, POST, OPTIONS".to_string(),
                ),
                (
                    "Access-Control-Allow-Headers",
                    "Content-Type, Range".to_string(),
                ),
                ("Access-Control-Max-Age", "600".to_string()),
            ],
        )?;
        return Ok(keep_alive);
    }
    let head_only = req.method == Method::Head;
    let Some(name) = endpoint_name(&req.path) else {
        http::write_full(
            stream,
            404,
            "text/plain; charset=utf-8",
            b"Not Found",
            keep_alive,
            head_only,
            &[],
        )?;
        return Ok(keep_alive);
    };
    let format = Format::from_param(req.params.get("f"));

    // `ping` no evalúa credenciales, así que no sirve para probar contraseñas ni para saltarse
    // el bloqueo (tampoco lo reinicia).
    if name != "ping" {
        let now = Instant::now();
        let denied = if shared.guard.is_blocked(peer, now) {
            // Bloqueada: se rechaza sin evaluar credenciales y sin dormir el hilo.
            Some(response::failed(ERR_AUTH, BLOCKED_MESSAGE))
        } else {
            match auth::check(&shared.creds, &req.params) {
                AuthResult::Ok => {
                    shared.guard.record_success(peer);
                    None
                }
                AuthResult::Missing => Some(response::failed(
                    ERR_MISSING,
                    "Faltan parámetros de autenticación (u, t y s).",
                )),
                AuthResult::Wrong => {
                    if let Some(block) = shared.guard.record_failure(peer, now) {
                        // Solo la IP: nunca la contraseña ni el token.
                        eprintln!(
                            "[subsonic] {peer} bloqueada {} s tras varios fallos de autenticación",
                            block.as_secs()
                        );
                    }
                    Some(response::failed(
                        ERR_AUTH,
                        "Usuario o contraseña incorrectos.",
                    ))
                }
            }
        };
        if let Some(root) = denied {
            return send_api(stream, format, &root, keep_alive, head_only);
        }
    }

    match name {
        "stream" => return stream_track(shared, stream, req, format, keep_alive, head_only),
        "getCoverArt" => return cover_art(shared, stream, req, format, keep_alive, head_only),
        _ => {}
    }

    let p = &req.params;
    let result = match name {
        "ping" => Ok(None),
        "getLicense" => Ok(Some(("license", Elem::new().bool("valid", true)))),
        "getMusicFolders" => music_folders(shared),
        "getIndexes" => indexes(shared, p),
        "getArtists" => artists(shared, p),
        "getArtist" => artist(shared, p),
        "getAlbum" => album(shared, p),
        "getSong" => song(shared, p),
        "getAlbumList2" => album_list2(shared, p),
        "search3" => search3(shared, p),
        "getPlaylists" => playlists(shared),
        "getPlaylist" => playlist(shared, p),
        "getLyrics" => lyrics_for(shared, p),
        "scrobble" => scrobble(shared, p),
        _ => Err(ApiError::Generic(
            "Método no disponible en este servidor (solo lectura).".to_string(),
        )),
    };
    let root = match result {
        Ok(body) => response::ok(body),
        Err(e) => e.to_response(),
    };
    send_api(stream, format, &root, keep_alive, head_only)
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn ids_are_strict() {
        assert_eq!(parse_track_id("tr-12"), Some(12));
        assert_eq!(parse_track_id("tr-"), None);
        assert_eq!(parse_track_id("tr-1/../2"), None);
        assert_eq!(parse_track_id("../../etc/passwd"), None);
        assert_eq!(parse_track_id("tr--1"), None);
        assert_eq!(parse_playlist_id("pl-3"), Some(3));
        let al = album_id("Álbum");
        assert_eq!(parse_hash_id(&al, "al-"), Some(al.as_str()));
        assert_eq!(parse_hash_id("al-../../x", "al-"), None);
        assert_eq!(parse_hash_id("al-ABCDEF0123456789", "al-"), None);
        assert_eq!(album_id("x"), album_id("x"));
        assert_ne!(album_id("x"), album_id("y"));
    }

    #[test]
    fn endpoint_names() {
        assert_eq!(endpoint_name("/rest/ping.view"), Some("ping"));
        assert_eq!(endpoint_name("/rest/getAlbumList2"), Some("getAlbumList2"));
        assert_eq!(endpoint_name("/rest/../secret"), None);
        assert_eq!(endpoint_name("/rest/a/b"), None);
        assert_eq!(endpoint_name("/other/ping"), None);
    }

    #[test]
    fn iso_dates() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso8601(1_700_000_000), "2023-11-14T22:13:20.000Z");
    }
}
