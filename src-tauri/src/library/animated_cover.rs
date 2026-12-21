//! Resolución y caché LRU de portadas animadas (v6).
//!
//! Prioridad:
//! 1. Archivo local junto al álbum (`cover.mp4`, `cover.webm`, `animated.mp4`, `folder.mp4`).
//! 2. Caché local LRU en `<cache_dir>/animated_covers/<sha1>.mp4` (cuota máx. 250 MB).
//! 3. Búsqueda online opcional (solo si `fetch_online == true`) con descarga acotada a 20 MB.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use sha1::{Digest, Sha1};

use crate::error::AppResult;
use crate::state::AnimatedCoverResult;

const LOCAL_VIDEO_NAMES: &[&str] = &[
    "cover.mp4",
    "cover.webm",
    "animated.mp4",
    "animated.webm",
    "folder.mp4",
    "folder.webm",
];

/// Tamaño máximo de un clip de portada animada (20 MB para descargas online, 36 MB local).
pub const MAX_ONLINE_CLIP_BYTES: u64 = 20 * 1024 * 1024;
pub const MAX_LOCAL_CLIP_BYTES: u64 = 36 * 1024 * 1024;
/// Cuota total de la caché LRU de portadas animadas (250 MB).
pub const MAX_CACHE_TOTAL_BYTES: u64 = 250 * 1024 * 1024;

/// Entrada registrada para el protocolo seguro `cxvideo://` (archivo local o streaming HTTP 720p).
#[derive(Debug, Clone)]
pub enum VideoEntry {
    LocalFile(PathBuf),
    RemoteHttp {
        url: String,
        user_agent: String,
        content_length: Option<u64>,
    },
}

fn video_registry() -> &'static Mutex<HashMap<String, VideoEntry>> {
    static REG: OnceLock<Mutex<HashMap<String, VideoEntry>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Registra un archivo de video aprobado y devuelve su URI `cxvideo://<sha1>.<ext>` segura.
pub fn register_video_file(path: &Path) -> String {
    let ext = match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("webm") => "webm",
        _ => "mp4",
    };
    let mut hasher = Sha1::new();
    hasher.update(path.to_string_lossy().as_bytes());
    let token = format!("{:x}.{ext}", hasher.finalize());
    if let Ok(mut reg) = video_registry().lock() {
        if reg.len() >= 128 {
            reg.clear();
        }
        reg.insert(token.clone(), VideoEntry::LocalFile(path.to_path_buf()));
    }
    format!("cxvideo://{token}")
}

/// Registra un stream remoto de video 720p H.264 para proxy directo por rangos en `cxvideo://`.
pub fn register_remote_video(
    url: String,
    user_agent: String,
    content_length: Option<u64>,
) -> String {
    let mut hasher = Sha1::new();
    hasher.update(b"remote::");
    hasher.update(url.as_bytes());
    let token = format!("{:x}.mp4", hasher.finalize());
    if let Ok(mut reg) = video_registry().lock() {
        if reg.len() >= 128 {
            reg.clear();
        }
        reg.insert(
            token.clone(),
            VideoEntry::RemoteHttp {
                url,
                user_agent,
                content_length,
            },
        );
    }
    format!("cxvideo://{token}")
}

/// Resuelve un token `<sha1>.<ext>` del protocolo `cxvideo://` a su entrada registrada.
pub fn resolve_registered_video(token: &str) -> Option<VideoEntry> {
    let valid_ext = token.ends_with(".mp4") || token.ends_with(".webm");
    let stem = token.split('.').next()?;
    if !valid_ext || stem.len() != 40 || !stem.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    video_registry()
        .lock()
        .ok()
        .and_then(|reg| reg.get(token).cloned())
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("webm") => "video/webm",
        _ => "video/mp4",
    }
}

/// Busca únicamente un videoclip hermano con el mismo nombre de la pista (`<pista>.mp4`/`.webm`).
pub fn find_local_sidecar_video(track_path: &Path) -> Option<(PathBuf, &'static str)> {
    let dir = track_path.parent()?;
    let stem = track_path.file_stem()?.to_str()?;
    for ext in ["mp4", "webm"] {
        let sidecar = dir.join(format!("{stem}.{ext}"));
        if sidecar.is_file() {
            if let Ok(meta) = fs::metadata(&sidecar) {
                if meta.len() > 0 && meta.len() <= MAX_LOCAL_CLIP_BYTES * 4 {
                    return Some((
                        sidecar,
                        if ext == "webm" {
                            "video/webm"
                        } else {
                            "video/mp4"
                        },
                    ));
                }
            }
        }
    }
    None
}

/// Busca un archivo de portada animada o videoclip local junto a `track_path` (sin red).
///
/// Prioridad:
/// 1. Videoclip hermano con el mismo nombre de la pista (`<pista>.mp4` / `<pista>.webm`).
/// 2. Portada animada de álbum (`cover.mp4`, `cover.webm`, `animated.mp4`, `folder.mp4`).
pub fn find_local_animated_cover(track_path: &Path) -> Option<(PathBuf, &'static str)> {
    if let Some(sidecar) = find_local_sidecar_video(track_path) {
        return Some(sidecar);
    }
    let dir = track_path.parent()?;
    let entries = fs::read_dir(dir).ok()?;
    let mut found: Vec<(usize, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if let Some(rank) = LOCAL_VIDEO_NAMES.iter().position(|c| *c == lower) {
            if let Ok(meta) = fs::metadata(&path) {
                if meta.len() > 0 && meta.len() <= MAX_LOCAL_CLIP_BYTES {
                    found.push((rank, path));
                }
            }
        }
    }

    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().next().map(|(_, path)| {
        let mime = mime_for_path(&path);
        (path, mime)
    })
}

/// Clave determinista SHA-1 para la caché de portadas animadas.
pub fn cache_key_for_album(artist: &str, album_or_title: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(artist.trim().to_ascii_lowercase().as_bytes());
    hasher.update(b"::");
    hasher.update(album_or_title.trim().to_ascii_lowercase().as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Aplica política LRU en `cache_dir` para no superar `max_bytes`.
pub fn prune_lru_cache(cache_dir: &Path, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Ok(meta) = fs::metadata(&path) {
            let len = meta.len();
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total = total.saturating_add(len);
            files.push((path, len, modified));
        }
    }

    if total <= max_bytes {
        return;
    }

    // Más antiguos primero
    files.sort_by_key(|(_, _, m)| *m);
    for (path, len, _) in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Extrae una URL HTTPS directa a un clip `.mp4` de portada animada desde el HTML de Apple Music
/// (si el álbum dispone de video editorial progresivo).
fn extract_direct_mp4_url(html: &str) -> Option<String> {
    // Busca URLs https://mvod.itunes.apple.com/.../*.mp4 o similares de mzstatic
    for needle in [
        "https://mvod.itunes.apple.com/",
        "https://audio-ssl.itunes.apple.com/",
    ] {
        let mut rest = html;
        while let Some(pos) = rest.find(needle) {
            let slice = &rest[pos..];
            let end = slice
                .find(['"', '\'', '<', '>', ' ', '\\', '\n', '\r'])
                .unwrap_or(slice.len());
            let candidate = &slice[..end];
            if candidate.ends_with(".mp4") && candidate.len() < 512 {
                return Some(candidate.to_string());
            }
            rest = &slice[needle.len()..];
        }
    }
    None
}

/// Intenta resolver y cachear una portada animada online (iTunes Search → Apple Music editorial MP4).
pub async fn fetch_online_animated_cover(
    cache_root: &Path,
    artist: &str,
    album_or_title: &str,
) -> Option<PathBuf> {
    let artist = artist.trim();
    let album_or_title = album_or_title.trim();
    if artist.is_empty() || album_or_title.is_empty() {
        return None;
    }

    let dir = cache_root.join("animated_covers");
    fs::create_dir_all(&dir).ok()?;
    let key = cache_key_for_album(artist, album_or_title);
    let target = dir.join(format!("{key}.mp4"));
    if target.is_file() {
        return Some(target);
    }

    let client = super::cover_fetch::build_http_client(std::time::Duration::from_secs(10)).ok()?;
    let mut search_url = reqwest::Url::parse("https://itunes.apple.com/search").ok()?;
    search_url
        .query_pairs_mut()
        .append_pair("term", &format!("{artist} {album_or_title}"))
        .append_pair("entity", "album")
        .append_pair("limit", "3");

    let resp = client.get(search_url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    let page_url = json
        .get("results")?
        .as_array()?
        .iter()
        .find_map(|item| item.get("collectionViewUrl").and_then(|v| v.as_str()))?;

    let parsed_page = reqwest::Url::parse(page_url).ok()?;
    if !super::cover_fetch::is_allowed_url(&parsed_page) {
        return None;
    }
    let html_resp = client.get(parsed_page).send().await.ok()?;
    if !html_resp.status().is_success() {
        return None;
    }
    let html = html_resp.text().await.ok()?;
    let mp4_url = extract_direct_mp4_url(&html)?;
    let parsed_mp4 = reqwest::Url::parse(&mp4_url).ok()?;
    if !super::cover_fetch::is_allowed_url(&parsed_mp4) {
        return None;
    }

    let video_resp = client.get(parsed_mp4).send().await.ok()?;
    if !video_resp.status().is_success() {
        return None;
    }
    if let Some(len) = video_resp.content_length() {
        if len > MAX_ONLINE_CLIP_BYTES {
            return None;
        }
    }
    let bytes = video_resp.bytes().await.ok()?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_ONLINE_CLIP_BYTES {
        return None;
    }

    let tmp = dir.join(format!("{key}.tmp"));
    fs::write(&tmp, &bytes).ok()?;
    fs::rename(&tmp, &target).ok()?;
    prune_lru_cache(&dir, MAX_CACHE_TOTAL_BYTES);
    Some(target)
}

/// Resuelve portada animada para una pista (local → caché LRU → online opcional).
pub async fn resolve_animated_cover(
    track_id: i64,
    track_path: &Path,
    cache_root: &Path,
    artist: Option<&str>,
    album_or_title: Option<&str>,
    fetch_online: bool,
) -> AppResult<AnimatedCoverResult> {
    if let Some((path, mime)) = find_local_animated_cover(track_path) {
        return Ok(AnimatedCoverResult {
            track_id,
            source: "local".into(),
            video_path: Some(path.to_string_lossy().to_string()),
            mime: Some(mime.into()),
        });
    }

    let artist_str = artist.unwrap_or_default();
    let album_str = album_or_title.unwrap_or_default();
    if !artist_str.trim().is_empty() && !album_str.trim().is_empty() {
        let dir = cache_root.join("animated_covers");
        let cached = dir.join(format!(
            "{}.mp4",
            cache_key_for_album(artist_str, album_str)
        ));
        if cached.is_file() {
            return Ok(AnimatedCoverResult {
                track_id,
                source: "online".into(),
                video_path: Some(cached.to_string_lossy().to_string()),
                mime: Some("video/mp4".into()),
            });
        }
        if fetch_online {
            if let Some(downloaded) =
                fetch_online_animated_cover(cache_root, artist_str, album_str).await
            {
                return Ok(AnimatedCoverResult {
                    track_id,
                    source: "online".into(),
                    video_path: Some(downloaded.to_string_lossy().to_string()),
                    mime: Some("video/mp4".into()),
                });
            }
        }
    }

    Ok(AnimatedCoverResult {
        track_id,
        source: "none".into(),
        video_path: None,
        mime: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn test_find_local_animated_cover_and_lru_prune() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("cx_anim_cover_test_{nanos}"));
        let _ = fs::create_dir_all(&dir);

        let track = dir.join("01 - Song.flac");
        fs::write(&track, b"audio").unwrap();
        let cover = dir.join("cover.mp4");
        fs::write(&cover, b"fake-mp4-bytes").unwrap();

        let found = find_local_animated_cover(&track).expect("debe detectar cover.mp4 local");
        assert_eq!(found.0, cover);
        assert_eq!(found.1, "video/mp4");

        // Un videoclip hermano (<nombre_pista>.mp4) tiene prioridad sobre cover.mp4
        let sidecar = dir.join("01 - Song.mp4");
        fs::write(&sidecar, b"fake-sidecar-video").unwrap();
        let found_sidecar =
            find_local_animated_cover(&track).expect("debe priorizar videoclip hermano");
        assert_eq!(found_sidecar.0, sidecar);

        // Probar poda LRU
        let cache = dir.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("a.mp4"), vec![1u8; 60]).unwrap();
        fs::write(cache.join("b.mp4"), vec![2u8; 60]).unwrap();
        prune_lru_cache(&cache, 80);
        let remaining = fs::read_dir(&cache).unwrap().count();
        assert_eq!(remaining, 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
