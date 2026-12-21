//! Cliente nativo InnerTube (YouTube Music) en Rust para búsqueda/exploración rápida (<300 ms)
//! y resolución experimental directa de streams de audio.

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};

use crate::error::{AppError, AppResult};
use crate::state::{OnlineAlbum, OnlineArtist, OnlineSearchResult, OnlineTrack};

const YTM_SEARCH_URL: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
const YTM_SUGGEST_URL: &str =
    "https://music.youtube.com/youtubei/v1/music/get_search_suggestions?prettyPrint=false";
const YTM_BROWSE_URL: &str = "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false";
const YT_PLAYER_URL: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
const YT_VISITOR_URL: &str = "https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false";

pub const VISIONOS_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const IOS_PRODUCER_UA: &str =
    "com.google.ios.youtubeproducer/0.147.945 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)";

const WEB_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";

fn build_client(timeout_secs: u64) -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(WEB_UA)
        .build()
        .map_err(|e| AppError::Network(format!("No se pudo crear cliente HTTP: {e}")))
}

fn web_remix_context() -> Value {
    json!({
        "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": "1.20260707.12.00",
            "hl": "es",
            "gl": "US"
        }
    })
}

fn filter_params(filter: Option<&str>) -> Option<&'static str> {
    match filter
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("songs") => Some("EgWKAQIIAWoMEAMQBBAJEAoQBRAV"),
        Some("albums") => Some("EgWKAQIYAWoMEAMQBBAJEAoQBRAV"),
        Some("artists") => Some("EgWKAQIgAWoMEAMQBBAJEAoQBRAV"),
        _ => None,
    }
}

fn collect_search_suggestions(val: &Value, out: &mut Vec<String>) {
    if out.len() >= 8 {
        return;
    }
    match val {
        Value::Object(map) => {
            if let Some(sug) = map.get("searchSuggestionRenderer") {
                let text = sug
                    .pointer("/navigationEndpoint/searchEndpoint/query")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| {
                        sug.get("suggestion")
                            .map(extract_runs_text)
                            .unwrap_or_default()
                    });
                if !text.is_empty() && !out.iter().any(|s| s.eq_ignore_ascii_case(&text)) {
                    out.push(text);
                }
                return;
            }
            for child in map.values() {
                collect_search_suggestions(child, out);
                if out.len() >= 8 {
                    break;
                }
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_search_suggestions(item, out);
                if out.len() >= 8 {
                    break;
                }
            }
        }
        _ => {}
    }
}

/// Obtiene sugerencias de autocompletado en tiempo real desde YouTube Music InnerTube.
pub async fn get_search_suggestions(query: &str) -> AppResult<OnlineSearchResult> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(OnlineSearchResult {
            query: String::new(),
            songs: Vec::new(),
            albums: Vec::new(),
            artists: Vec::new(),
        });
    }
    let client = build_client(4)?;
    let body = json!({
        "context": web_remix_context(),
        "input": q,
    });
    let mut suggestions: Vec<String> = Vec::new();
    if let Ok(resp) = client
        .post(YTM_SUGGEST_URL)
        .header("Origin", "https://music.youtube.com")
        .header("Referer", "https://music.youtube.com/")
        .json(&body)
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(root) = resp.json::<Value>().await {
                collect_search_suggestions(&root, &mut suggestions);
            }
        }
    }

    let songs = suggestions
        .into_iter()
        .map(|title| OnlineTrack {
            video_id: String::new(),
            title,
            artist: String::new(),
            album: None,
            duration_ms: None,
            thumbnail_url: None,
            url: String::new(),
        })
        .collect();

    Ok(OnlineSearchResult {
        query: q.to_string(),
        songs,
        albums: Vec::new(),
        artists: Vec::new(),
    })
}

/// Parsea una duración tipo `"3:49"` o `"1:02:15"` a milisegundos.
pub fn parse_duration_text(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.contains(':') {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let mut secs: i64 = 0;
    for part in parts {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let n: i64 = part.parse().ok()?;
        secs = secs.checked_mul(60)?.checked_add(n)?;
    }
    secs.checked_mul(1_000)
}

fn extract_runs_text(val: &Value) -> String {
    if let Some(simple) = val.get("simpleText").and_then(Value::as_str) {
        return simple.trim().to_string();
    }
    let Some(runs) = val.get("runs").and_then(Value::as_array) else {
        return String::new();
    };
    runs.iter()
        .filter_map(|r| r.get("text").and_then(Value::as_str))
        .collect::<String>()
        .trim()
        .to_string()
}

fn upgrade_thumbnail_url(url: &str) -> String {
    // 1. Portadas cuadradas de YouTube Music (`=w120-h120-l90-rj`): subir a 1000px HD.
    if url.contains("googleusercontent.com/") || url.contains("ggpht.com/") {
        if let Some(eq_pos) = url.rfind('=') {
            let suffix = &url[eq_pos..];
            if suffix.contains('w') || suffix.contains('s') {
                return format!("{}=w1000-h1000-l90-rj", &url[..eq_pos]);
            }
        }
    }
    // 2. Miniaturas de videos de YouTube (`i.ytimg.com/vi/<id>/hqdefault.jpg`): subir a 720p HD.
    if url.contains("ytimg.com/vi/") || url.contains("img.youtube.com/vi/") {
        for low in ["/default.jpg", "/mqdefault.jpg", "/hqdefault.jpg"] {
            if let Some(pos) = url.find(low) {
                let tail = &url[pos + low.len()..];
                return format!("{}/hq720.jpg{tail}", &url[..pos]);
            }
        }
    }
    url.to_string()
}

fn is_non_album_subtitle_token(tok: &str) -> bool {
    let lower = tok.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "song" | "canción" | "video" | "vídeo" | "episode" | "episodio" | "music video"
    ) || lower.contains("views")
        || lower.contains("vistas")
        || lower.contains("visualizaciones")
        || lower.contains("reproducciones")
        || lower.contains("plays")
        || lower.contains("oyentes")
        || lower.contains("listeners")
}

fn extract_best_thumbnail(node: &Value) -> Option<String> {
    let thumbs = node
        .get("thumbnail")
        .and_then(|t| {
            t.get("musicThumbnailRenderer")
                .unwrap_or(t)
                .get("thumbnail")
        })
        .or_else(|| {
            node.get("thumbnailRenderer")
                .and_then(|t| t.get("musicThumbnailRenderer"))
                .and_then(|t| t.get("thumbnail"))
        })
        .and_then(|t| t.get("thumbnails"))
        .and_then(Value::as_array)?;
    thumbs
        .last()
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .map(upgrade_thumbnail_url)
}

fn parse_responsive_item(item: &Value, out: &mut OnlineSearchResult, default_album: Option<&str>) {
    let thumb = extract_best_thumbnail(item);

    // 1. ¿Es una canción / video? (tiene videoId en overlay, playlistItemData o flexColumns)
    let video_id = item
        .pointer("/playlistItemData/videoId")
        .or_else(|| item.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let browse_id = item
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)
        .map(str::to_string);

    let flex_cols = item.get("flexColumns").and_then(Value::as_array);
    let title = flex_cols
        .and_then(|cols| cols.first())
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"))
        .map(extract_runs_text)
        .unwrap_or_default();

    if title.is_empty() {
        return;
    }

    let subtitle_runs: Vec<String> = flex_cols
        .and_then(|cols| cols.get(1))
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|r| r.get("text").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "•" && *s != "·")
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let fixed_duration = item
        .get("fixedColumns")
        .and_then(Value::as_array)
        .and_then(|cols| cols.first())
        .and_then(|c| c.pointer("/musicResponsiveListItemFixedColumnRenderer/text"))
        .map(extract_runs_text)
        .and_then(|t| parse_duration_text(&t))
        .or_else(|| {
            // Algunas tarjetas de búsqueda colocan la duración en la 3.ª columna flex.
            flex_cols
                .and_then(|cols| cols.get(2))
                .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"))
                .map(extract_runs_text)
                .and_then(|t| parse_duration_text(&t))
        });

    if let Some(vid) = video_id {
        let mut duration_ms = fixed_duration;
        let mut parts: Vec<String> = Vec::new();
        for tok in &subtitle_runs {
            if let Some(d) = parse_duration_text(tok) {
                duration_ms = Some(d);
            } else if !is_non_album_subtitle_token(tok) {
                parts.push(tok.clone());
            }
        }
        let artist = parts
            .first()
            .cloned()
            .unwrap_or_else(|| "Artista desconocido".into());
        let album = parts
            .get(1)
            .cloned()
            .or_else(|| default_album.map(str::to_string));

        if !out.songs.iter().any(|s| s.video_id == vid) {
            out.songs.push(OnlineTrack {
                url: format!("https://music.youtube.com/watch?v={vid}"),
                video_id: vid,
                title,
                artist,
                album,
                duration_ms,
                thumbnail_url: thumb,
            });
        }
        return;
    }

    if let Some(bid) = browse_id {
        if bid.starts_with("UC") {
            let subs = subtitle_runs
                .iter()
                .find(|s| {
                    let l = s.to_ascii_lowercase();
                    l.contains("sub") || l.contains("suscr") || l.contains("oyente")
                })
                .cloned();
            if !out.artists.iter().any(|a| a.browse_id == bid) {
                out.artists.push(OnlineArtist {
                    browse_id: bid,
                    name: title,
                    subscribers: subs,
                    thumbnail_url: thumb,
                });
            }
        } else if bid.starts_with("MPREb_") || bid.starts_with("OLAK5uy_") {
            let year = subtitle_runs
                .iter()
                .find_map(|s| s.parse::<i32>().ok().filter(|y| (1900..=2100).contains(y)));
            let artist = subtitle_runs
                .iter()
                .find(|s| {
                    let l = s.to_ascii_lowercase();
                    !matches!(l.as_str(), "album" | "álbum" | "ep" | "single" | "sencillo")
                        && s.parse::<i32>().is_err()
                })
                .cloned()
                .unwrap_or_else(|| "Varios artistas".into());
            if !out.albums.iter().any(|a| a.browse_id == bid) {
                out.albums.push(OnlineAlbum {
                    browse_id: bid,
                    title,
                    artist,
                    year,
                    thumbnail_url: thumb,
                });
            }
        }
    }
}

fn parse_two_row_item(item: &Value, out: &mut OnlineSearchResult) {
    let title = item.get("title").map(extract_runs_text).unwrap_or_default();
    if title.is_empty() {
        return;
    }
    let thumb = extract_best_thumbnail(item);
    let subtitle = item
        .get("subtitle")
        .map(extract_runs_text)
        .unwrap_or_default();

    if let Some(vid) = item
        .pointer("/navigationEndpoint/watchEndpoint/videoId")
        .and_then(Value::as_str)
    {
        if !out.songs.iter().any(|s| s.video_id == vid) {
            out.songs.push(OnlineTrack {
                url: format!("https://music.youtube.com/watch?v={vid}"),
                video_id: vid.to_string(),
                title,
                artist: if subtitle.is_empty() {
                    "Artista desconocido".into()
                } else {
                    subtitle
                },
                album: None,
                duration_ms: None,
                thumbnail_url: thumb,
            });
        }
        return;
    }

    if let Some(bid) = item
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)
    {
        if bid.starts_with("MPREb_") || bid.starts_with("OLAK5uy_") {
            let year = subtitle.split(['•', '·']).find_map(|s| {
                s.trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|y| (1900..=2100).contains(y))
            });
            let artist = subtitle
                .split(['•', '·'])
                .map(str::trim)
                .find(|s| {
                    let l = s.to_ascii_lowercase();
                    !s.is_empty()
                        && !matches!(l.as_str(), "album" | "álbum" | "ep" | "single" | "sencillo")
                        && s.parse::<i32>().is_err()
                })
                .unwrap_or("Artista")
                .to_string();
            if !out.albums.iter().any(|a| a.browse_id == bid) {
                out.albums.push(OnlineAlbum {
                    browse_id: bid.to_string(),
                    title,
                    artist,
                    year,
                    thumbnail_url: thumb,
                });
            }
        } else if bid.starts_with("UC") && !out.artists.iter().any(|a| a.browse_id == bid) {
            out.artists.push(OnlineArtist {
                browse_id: bid.to_string(),
                name: title,
                subscribers: (!subtitle.is_empty()).then_some(subtitle),
                thumbnail_url: thumb,
            });
        }
    }
}

fn walk_renderers(node: &Value, out: &mut OnlineSearchResult, default_album: Option<&str>) {
    match node {
        Value::Object(map) => {
            if let Some(item) = map.get("musicResponsiveListItemRenderer") {
                parse_responsive_item(item, out, default_album);
            }
            if let Some(item) = map.get("musicTwoRowItemRenderer") {
                parse_two_row_item(item, out);
            }
            for v in map.values() {
                walk_renderers(v, out, default_album);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                walk_renderers(v, out, default_album);
            }
        }
        _ => {}
    }
}

/// Parsea la respuesta JSON de `/youtubei/v1/search` o `/browse`.
pub fn parse_search_response(
    query: &str,
    root: &Value,
    default_album: Option<&str>,
) -> OnlineSearchResult {
    let mut out = OnlineSearchResult {
        query: query.to_string(),
        songs: Vec::new(),
        albums: Vec::new(),
        artists: Vec::new(),
    };
    walk_renderers(root, &mut out, default_album);
    out.songs.truncate(30);
    out.albums.truncate(20);
    out.artists.truncate(15);
    out
}

/// Búsqueda rápida vía InnerTube `WEB_REMIX` (metadatos: canciones, álbumes y artistas).
pub async fn search(query: &str, filter: Option<&str>) -> AppResult<OnlineSearchResult> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(OnlineSearchResult::default());
    }
    let client = build_client(12)?;
    let mut body = json!({
        "context": web_remix_context(),
        "query": q
    });
    if let Some(params) = filter_params(filter) {
        body["params"] = json!(params);
    }

    let resp = client
        .post(YTM_SEARCH_URL)
        .header("Origin", "https://music.youtube.com")
        .header("Referer", "https://music.youtube.com/")
        .json(&body)
        .send()
        .await
        .map_err(|e| AppError::Network(format!("Error buscando en InnerTube: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "InnerTube respondió HTTP {}",
            resp.status()
        )));
    }
    let root: Value = resp
        .json()
        .await
        .map_err(|e| AppError::Network(format!("JSON inválido de InnerTube: {e}")))?;

    Ok(parse_search_response(q, &root, None))
}

/// Obtiene canciones y álbumes de un artista vía `/browse`.
pub async fn get_artist(browse_id: &str) -> AppResult<OnlineSearchResult> {
    let bid = browse_id.trim();
    if bid.is_empty() {
        return Err(AppError::InvalidInput("browseId vacío".into()));
    }
    let client = build_client(12)?;
    let body = json!({
        "context": web_remix_context(),
        "browseId": bid
    });
    let resp = client
        .post(YTM_BROWSE_URL)
        .header("Origin", "https://music.youtube.com")
        .header("Referer", "https://music.youtube.com/")
        .json(&body)
        .send()
        .await
        .map_err(|e| AppError::Network(format!("Error consultando artista: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "InnerTube browse artista HTTP {}",
            resp.status()
        )));
    }
    let root: Value = resp
        .json()
        .await
        .map_err(|e| AppError::Network(format!("JSON inválido de artista: {e}")))?;
    Ok(parse_search_response(bid, &root, None))
}

/// Obtiene la lista de pistas de un álbum vía `/browse`.
pub async fn get_album(browse_id: &str) -> AppResult<Vec<OnlineTrack>> {
    let bid = browse_id.trim();
    if bid.is_empty() {
        return Err(AppError::InvalidInput("browseId vacío".into()));
    }
    let client = build_client(12)?;
    let body = json!({
        "context": web_remix_context(),
        "browseId": bid
    });
    let resp = client
        .post(YTM_BROWSE_URL)
        .header("Origin", "https://music.youtube.com")
        .header("Referer", "https://music.youtube.com/")
        .json(&body)
        .send()
        .await
        .map_err(|e| AppError::Network(format!("Error consultando álbum: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "InnerTube browse álbum HTTP {}",
            resp.status()
        )));
    }
    let root: Value = resp
        .json()
        .await
        .map_err(|e| AppError::Network(format!("JSON inválido de álbum: {e}")))?;
    let album_title = root
        .pointer("/header/musicDetailHeaderRenderer/title")
        .or_else(|| root.pointer("/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicResponsiveHeaderRenderer/title"))
        .map(extract_runs_text)
        .filter(|s| !s.is_empty());
    let parsed = parse_search_response(bid, &root, album_title.as_deref());
    Ok(parsed.songs)
}

/// Obtiene el feed inicial de Explorar / Tendencias de YouTube Music (`FEmusic_explore` → `FEmusic_home`).
pub async fn get_explore_feed() -> AppResult<OnlineSearchResult> {
    let client = build_client(12)?;
    for browse_id in ["FEmusic_explore", "FEmusic_home"] {
        let body = json!({
            "context": web_remix_context(),
            "browseId": browse_id
        });
        let Ok(resp) = client
            .post(YTM_BROWSE_URL)
            .header("Origin", "https://music.youtube.com")
            .header("Referer", "https://music.youtube.com/")
            .json(&body)
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(root) = resp.json::<Value>().await else {
            continue;
        };
        let parsed = parse_search_response("", &root, None);
        if !parsed.songs.is_empty() || !parsed.albums.is_empty() || !parsed.artists.is_empty() {
            return Ok(parsed);
        }
    }
    Ok(OnlineSearchResult::default())
}

/// Metadatos de un stream directo de audio resuelto por InnerTube `/player`.
#[derive(Debug, Clone)]
pub struct ResolvedOnlineStream {
    pub url: String,
    pub ext: String,
    pub user_agent: String,
    pub itag: Option<u32>,
    pub content_length: Option<u64>,
    pub duration_ms: Option<i64>,
    /// `true` para clientes (`VISIONOS`, `IOS_PRODUCER`) que sirven rangos completos sin corte a 1 MiB.
    pub supports_full_ranges: bool,
    pub client_name: String,
}

/// Metadatos de un stream directo de video 720p H.264 (`video/mp4; codecs="avc1..."`).
#[derive(Debug, Clone)]
pub struct ResolvedVideoStream {
    pub url: String,
    pub user_agent: String,
    pub content_length: Option<u64>,
    pub width: u32,
    pub height: u32,
}

struct PlayerClientProfile {
    name: &'static str,
    id: &'static str,
    version: &'static str,
    ua: &'static str,
    device_make: &'static str,
    device_model: &'static str,
    os_name: &'static str,
    os_version: &'static str,
    supports_full_ranges: bool,
}

const PLAYER_PROFILES: &[PlayerClientProfile] = &[
    PlayerClientProfile {
        name: "VISIONOS",
        id: "101",
        version: "1.02",
        ua: VISIONOS_UA,
        device_make: "Apple",
        device_model: "RealityDevice17,1",
        os_name: "visionOS",
        os_version: "26.5.23O471",
        supports_full_ranges: true,
    },
    PlayerClientProfile {
        name: "IOS_PRODUCER",
        id: "92",
        version: "0.147.945",
        ua: IOS_PRODUCER_UA,
        device_make: "Apple",
        device_model: "iPhone16,2",
        os_name: "iPhone",
        os_version: "18.3.2.22D82",
        supports_full_ranges: true,
    },
    PlayerClientProfile {
        name: "ANDROID",
        id: "3",
        version: "20.10.38",
        ua: "com.google.android.youtube/20.10.38 (Linux; U; Android 14) gzip",
        device_make: "Google",
        device_model: "Pixel 8",
        os_name: "Android",
        os_version: "14",
        supports_full_ranges: false,
    },
    PlayerClientProfile {
        name: "IOS",
        id: "5",
        version: "20.03.02",
        ua: "com.google.ios.youtube/20.03.02 (iPhone16,2; U; CPU iOS 18_2_1 like Mac OS X;)",
        device_make: "Apple",
        device_model: "iPhone16,2",
        os_name: "iOS",
        os_version: "18.2.1.22C161",
        supports_full_ranges: false,
    },
];

fn visitor_cache() -> &'static Mutex<Option<String>> {
    static VISITOR: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    VISITOR.get_or_init(|| Mutex::new(None))
}

async fn get_visitor_data(client: &reqwest::Client) -> String {
    if let Ok(guard) = visitor_cache().lock() {
        if let Some(cached) = guard.as_ref() {
            return cached.clone();
        }
    }
    // 1) `sw.js_data` (mismo origen que `ytm-rs`): devuelve visitorData fresco sin sesión.
    let mut fetched = String::new();
    if let Ok(resp) = client
        .get("https://www.youtube.com/sw.js_data")
        .header("User-Agent", VISIONOS_UA)
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(raw) = resp.text().await {
                if let Some(idx) = raw.find('[') {
                    if let Ok(v) = serde_json::from_str::<Value>(&raw[idx..]) {
                        if let Some(s) = v.pointer("/0/2/0/0/13").and_then(Value::as_str) {
                            if !s.is_empty() {
                                fetched = s.to_string();
                            }
                        }
                    }
                }
            }
        }
    }
    // 2) Respaldo `/youtubei/v1/visitor_id`.
    if fetched.is_empty() {
        let body = json!({
            "context": {
                "client": {
                    "clientName": "WEB",
                    "clientVersion": "2.20260707.01.00",
                    "hl": "en",
                    "gl": "US"
                }
            }
        });
        if let Ok(resp) = client
            .post(YT_VISITOR_URL)
            .header("Origin", "https://www.youtube.com")
            .json(&body)
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(v) = resp.json::<Value>().await {
                    if let Some(s) = v
                        .pointer("/responseContext/visitorData")
                        .and_then(Value::as_str)
                    {
                        fetched = s.to_string();
                    }
                }
            }
        }
    }
    if !fetched.is_empty() {
        if let Ok(mut guard) = visitor_cache().lock() {
            *guard = Some(fetched.clone());
        }
    }
    fetched
}

async fn fetch_player_json(
    client: &reqwest::Client,
    vid: &str,
    visitor_data: &str,
    profile: &PlayerClientProfile,
) -> Option<Value> {
    let mut client_obj = json!({
        "clientName": profile.name,
        "clientVersion": profile.version,
        "deviceMake": profile.device_make,
        "deviceModel": profile.device_model,
        "osName": profile.os_name,
        "osVersion": profile.os_version,
        "hl": "en",
        "gl": "US"
    });
    if !visitor_data.is_empty() {
        client_obj["visitorData"] = json!(visitor_data);
    }
    let body = json!({
        "context": { "client": client_obj },
        "videoId": vid,
        "contentCheckOk": true,
        "racyCheckOk": true
    });
    let mut req = client
        .post(YT_PLAYER_URL)
        .header("User-Agent", profile.ua)
        .header("X-YouTube-Client-Name", profile.id)
        .header("X-YouTube-Client-Version", profile.version)
        .json(&body);
    if !visitor_data.is_empty() {
        req = req.header("X-Goog-Visitor-Id", visitor_data);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let root = resp.json::<Value>().await.ok()?;
    if root
        .pointer("/playabilityStatus/status")
        .and_then(Value::as_str)
        != Some("OK")
    {
        return None;
    }
    Some(root)
}

/// Resuelve todos los candidatos directos de audio AAC-MP4 (`mp4a`, priorizando `itag 140` AAC-LC
/// no-DRC) en orden de perfil (`VISIONOS` → `IOS_PRODUCER` → `ANDROID` → `IOS`), permitiendo
/// fallback inmediato al siguiente perfil si el primero devuelve HTTP 403 en `Range`.
pub async fn resolve_stream_candidates(video_id: &str) -> AppResult<Vec<ResolvedOnlineStream>> {
    let vid = video_id.trim();
    if vid.is_empty() {
        return Err(AppError::InvalidInput("videoId vacío".into()));
    }
    let client = build_client(10)?;
    let visitor = get_visitor_data(&client).await;
    let mut out = Vec::new();

    for profile in PLAYER_PROFILES {
        let Some(root) = fetch_player_json(&client, vid, &visitor, profile).await else {
            continue;
        };
        let duration_ms = root
            .pointer("/videoDetails/lengthSeconds")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<i64>().ok())
                    .or_else(|| v.as_i64())
            })
            .filter(|s| *s > 0)
            .map(|s| s.saturating_mul(1_000));

        let Some(formats) = root
            .pointer("/streamingData/adaptiveFormats")
            .and_then(Value::as_array)
        else {
            continue;
        };

        // Solo audio/mp4 con códec AAC (`mp4a`, jamás `ac-3`/`ec-3` ni opus-en-mp4 que Symphonia
        // no decodifica). Prioriza itag 140 (AAC-LC 128k) no-DRC > otros mp4a.40.2 > mp4a.
        let mut best_mp4: Option<((bool, bool, bool, u64), ResolvedOnlineStream)> = None;
        for fmt in formats {
            let Some(mime) = fmt.get("mimeType").and_then(Value::as_str) else {
                continue;
            };
            if !mime.starts_with("audio/") || !mime.contains("mp4") || !mime.contains("mp4a") {
                continue;
            }
            let Some(url) = fmt.get("url").and_then(Value::as_str) else {
                continue;
            };
            let itag = fmt
                .get("itag")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let is_140 = itag == Some(140);
            let is_aac_lc = mime.contains("mp4a.40.2");
            let is_non_drc = !fmt
                .get("xtags")
                .and_then(Value::as_str)
                .is_some_and(|x| x.contains("drc=1"));
            let bitrate = fmt.get("bitrate").and_then(Value::as_u64).unwrap_or(0);
            let content_length = fmt
                .get("contentLength")
                .and_then(|v| {
                    v.as_str()
                        .and_then(|s| s.parse::<u64>().ok())
                        .or_else(|| v.as_u64())
                })
                .filter(|n| *n > 0);
            let approx_ms = fmt
                .get("approxDurationMs")
                .and_then(|v| {
                    v.as_str()
                        .and_then(|s| s.parse::<i64>().ok())
                        .or_else(|| v.as_i64())
                })
                .filter(|ms| *ms > 0);

            let candidate = ResolvedOnlineStream {
                url: url.to_string(),
                ext: "m4a".into(),
                user_agent: profile.ua.to_string(),
                itag,
                content_length,
                duration_ms: approx_ms.or(duration_ms),
                supports_full_ranges: profile.supports_full_ranges,
                client_name: profile.name.to_string(),
            };
            let rank = (is_140, is_aac_lc, is_non_drc, bitrate);
            let replace = match &best_mp4 {
                None => true,
                Some((prev_rank, _)) => rank > *prev_rank,
            };
            if replace {
                best_mp4 = Some((rank, candidate));
            }
        }
        if let Some((_, stream)) = best_mp4 {
            out.push(stream);
            // Con dos perfiles de rango completo o al menos uno + respaldo ya tenemos suficiente.
            if out.len() >= 2 && out.iter().any(|s| s.supports_full_ranges) {
                break;
            }
        }
    }

    if out.is_empty() {
        return Err(AppError::Network(
            "InnerTube no devolvió un stream AAC compatible; usando yt-dlp como respaldo.".into(),
        ));
    }
    Ok(out)
}

/// Resuelve la URL directa principal de audio (`audio/mp4` AAC) vía InnerTube `/player`.
pub async fn resolve_stream_url_experimental(video_id: &str) -> AppResult<ResolvedOnlineStream> {
    resolve_stream_candidates(video_id)
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::Network("InnerTube no devolvió un stream directo".into()))
}

/// Resuelve un stream directo de video H.264 MP4 hasta 720p (`avc1`) vía `VISIONOS` / `IOS_PRODUCER`
/// para streaming instantáneo en WebView2 (<1 s, sin descargar el archivo entero antes).
pub async fn resolve_video_stream_720p(video_id: &str) -> Option<ResolvedVideoStream> {
    let vid = video_id.trim();
    if vid.is_empty() {
        return None;
    }
    let client = build_client(8).ok()?;
    let visitor = get_visitor_data(&client).await;

    for profile in PLAYER_PROFILES.iter().filter(|p| p.supports_full_ranges) {
        let Some(root) = fetch_player_json(&client, vid, &visitor, profile).await else {
            continue;
        };
        let Some(formats) = root
            .pointer("/streamingData/adaptiveFormats")
            .and_then(Value::as_array)
        else {
            continue;
        };

        let mut best: Option<(u32, std::cmp::Reverse<u64>, ResolvedVideoStream)> = None;
        for fmt in formats {
            let Some(mime) = fmt.get("mimeType").and_then(Value::as_str) else {
                continue;
            };
            if !mime.starts_with("video/mp4") || !mime.contains("avc1") {
                continue;
            }
            let height = fmt.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
            let width = fmt.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
            if height == 0 || height > 720 {
                continue;
            }
            let Some(url) = fmt.get("url").and_then(Value::as_str) else {
                continue;
            };
            let fps = fmt.get("fps").and_then(Value::as_u64).unwrap_or(30);
            let content_length = fmt
                .get("contentLength")
                .and_then(|v| {
                    v.as_str()
                        .and_then(|s| s.parse::<u64>().ok())
                        .or_else(|| v.as_u64())
                })
                .filter(|n| *n > 0);
            let key = (height, std::cmp::Reverse(fps));
            let replace = match &best {
                None => true,
                Some((bh, bfps, _)) => key > (*bh, *bfps),
            };
            if replace {
                best = Some((
                    height,
                    std::cmp::Reverse(fps),
                    ResolvedVideoStream {
                        url: url.to_string(),
                        user_agent: profile.ua.to_string(),
                        content_length,
                        width,
                        height,
                    },
                ));
            }
        }
        if let Some((_, _, mut stream)) = best {
            // Sondea los primeros 64 bytes con cabecera HTTP Range para descartar URLs con 403
            // y completar `content_length` desde `Content-Range` si faltaba en el JSON.
            if let Ok(probe) = client
                .get(&stream.url)
                .header(reqwest::header::USER_AGENT, &stream.user_agent)
                .header(reqwest::header::RANGE, "bytes=0-63")
                .send()
                .await
            {
                let st = probe.status();
                if st.is_success() || st == reqwest::StatusCode::PARTIAL_CONTENT {
                    if stream.content_length.is_none() {
                        stream.content_length = probe
                            .headers()
                            .get(reqwest::header::CONTENT_RANGE)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|cr| cr.rsplit('/').next())
                            .and_then(|tot| tot.trim().parse::<u64>().ok())
                            .filter(|n| *n > 0);
                    }
                    return Some(stream);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_duration_and_search_fixture() {
        assert_eq!(parse_duration_text("3:49"), Some(229_000));
        assert_eq!(parse_duration_text("1:02:05"), Some(3_725_000));
        assert_eq!(parse_duration_text("invalid"), None);

        let fixture = json!({
            "contents": [{
                "musicResponsiveListItemRenderer": {
                    "playlistItemData": { "videoId": "u5CVsCnxyXg" },
                    "flexColumns": [
                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "No Surprises" }] } } },
                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                            { "text": "Radiohead" }, { "text": " • " }, { "text": "OK Computer" }, { "text": " • " }, { "text": "3:49" }
                        ] } } }
                    ]
                }
            }]
        });
        let parsed = parse_search_response("no surprises", &fixture, None);
        assert_eq!(parsed.songs.len(), 1);
        assert_eq!(parsed.songs[0].video_id, "u5CVsCnxyXg");
        assert_eq!(parsed.songs[0].title, "No Surprises");
        assert_eq!(parsed.songs[0].artist, "Radiohead");
        assert_eq!(parsed.songs[0].album.as_deref(), Some("OK Computer"));
        assert_eq!(parsed.songs[0].duration_ms, Some(229_000));
    }

    #[test]
    fn test_filters_spanish_views_from_album_and_upgrades_thumbnails_hd() {
        assert!(is_non_album_subtitle_token("6,6 M de visualizaciones"));
        assert!(is_non_album_subtitle_token("12 M de reproducciones"));
        assert!(!is_non_album_subtitle_token("HIT ME HARD AND SOFT"));

        assert_eq!(
            upgrade_thumbnail_url("https://lh3.googleusercontent.com/abc=w120-h120-l90-rj"),
            "https://lh3.googleusercontent.com/abc=w1000-h1000-l90-rj"
        );
        assert_eq!(
            upgrade_thumbnail_url("https://i.ytimg.com/vi/BY_XwvKogC8/hqdefault.jpg?sqp=123"),
            "https://i.ytimg.com/vi/BY_XwvKogC8/hq720.jpg?sqp=123"
        );

        let fixture = json!({
            "contents": [{
                "musicResponsiveListItemRenderer": {
                    "playlistItemData": { "videoId": "BY_XwvKogC8" },
                    "flexColumns": [
                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "CHIHIRO" }] } } },
                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                            { "text": "Billie Eilish" }, { "text": " · " }, { "text": "6,6 M de visualizaciones" }, { "text": " · " }, { "text": "5:03" }
                        ] } } }
                    ]
                }
            }]
        });
        let parsed = parse_search_response("chihiro", &fixture, None);
        assert_eq!(parsed.songs.len(), 1);
        assert_eq!(parsed.songs[0].artist, "Billie Eilish");
        assert_eq!(parsed.songs[0].album, None);
        assert_eq!(parsed.songs[0].duration_ms, Some(303_000));
    }
}
