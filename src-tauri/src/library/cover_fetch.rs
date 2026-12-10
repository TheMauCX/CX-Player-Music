//! Descarga opcional de portadas: MusicBrainz (búsqueda de `release`) + Cover Art Archive (imagen
//! *front*). También aloja el cliente HTTP compartido por los servicios opcionales de WP47.
//!
//! Privacidad: las peticiones solo contienen el álbum y el artista buscados (nunca datos del
//! usuario) y se hacen únicamente cuando el usuario las pide o activa `coverAutoFetch`.

use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use reqwest::redirect::Policy;
use reqwest::{Client, Url};
use serde::Deserialize;

use crate::error::{AppError, AppResult};

/// Raíz de la API web de MusicBrainz.
pub const MUSICBRAINZ_BASE: &str = "https://musicbrainz.org/ws/2";
/// Raíz de Cover Art Archive.
pub const COVER_ART_BASE: &str = "https://coverartarchive.org";
/// Separación mínima entre peticiones a MusicBrainz (política: como máximo 1 por segundo).
pub const MUSICBRAINZ_MIN_INTERVAL: Duration = Duration::from_millis(1_050);
/// Tamaño máximo de una portada descargada.
pub const MAX_COVER_BYTES: usize = 10 * 1024 * 1024;
/// Número máximo de `release` candidatos que se prueban en Cover Art Archive.
const MAX_RELEASE_CANDIDATES: usize = 3;

/// `User-Agent` exigido por MusicBrainz: `CXPlayer/<versión> (<contacto>)`.
pub fn user_agent() -> String {
    format!(
        "CXPlayer/{} (https://github.com/TheMauCX/CX-Player-Music)",
        env!("CARGO_PKG_VERSION")
    )
}

static INIT_RUSTLS_PROVIDER: Once = Once::new();

/// `true` si `url` puede consultarse: HTTPS siempre; HTTP solo hacia bucle local en los tests.
pub fn is_allowed_url(url: &Url) -> bool {
    url.scheme().eq_ignore_ascii_case("https") || is_test_loopback(url)
}

/// En los tests se admite HTTP hacia el servidor local de pruebas.
#[cfg(test)]
fn is_test_loopback(url: &Url) -> bool {
    url.scheme().eq_ignore_ascii_case("http")
        && url
            .host_str()
            .is_some_and(|h| h == "127.0.0.1" || h == "localhost" || h == "[::1]")
}

/// Fuera de los tests solo se admite HTTPS.
#[cfg(not(test))]
fn is_test_loopback(_url: &Url) -> bool {
    false
}

/// Cliente HTTP con `User-Agent` de CX Player, redirecciones limitadas a HTTPS y sin cookies.
pub fn build_http_client(timeout: Duration) -> AppResult<Client> {
    INIT_RUSTLS_PROVIDER.call_once(|| {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
    });

    let policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            attempt.error("Demasiadas redirecciones")
        } else if is_allowed_url(attempt.url()) {
            attempt.follow()
        } else {
            attempt.error("Redirección bloqueada: se requiere HTTPS")
        }
    });

    Client::builder()
        .user_agent(user_agent())
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .redirect(policy)
        .build()
        .map_err(|e| AppError::Internal(format!("No se pudo inicializar el cliente HTTP: {e}")))
}

/// Instante a partir del cual se permite la siguiente petición a MusicBrainz.
static NEXT_MUSICBRAINZ_SLOT: Mutex<Option<Instant>> = Mutex::new(None);

/// Reserva un hueco de petición y espera hasta que llegue (sin retener el cerrojo al dormir).
async fn throttle_musicbrainz(min_interval: Duration) {
    let wait = {
        let Ok(mut slot) = NEXT_MUSICBRAINZ_SLOT.lock() else {
            return;
        };
        let now = Instant::now();
        let start = slot.map_or(now, |next| next.max(now));
        *slot = Some(start + min_interval);
        start.saturating_duration_since(now)
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

/// Direcciones de los servicios (sustituibles en los tests por un servidor local).
#[derive(Debug, Clone)]
pub struct CoverEndpoints {
    pub musicbrainz: String,
    pub cover_art: String,
    pub musicbrainz_min_interval: Duration,
}

impl Default for CoverEndpoints {
    fn default() -> Self {
        Self {
            musicbrainz: MUSICBRAINZ_BASE.to_string(),
            cover_art: COVER_ART_BASE.to_string(),
            musicbrainz_min_interval: MUSICBRAINZ_MIN_INTERVAL,
        }
    }
}

#[derive(Deserialize)]
struct ReleaseSearch {
    #[serde(default)]
    releases: Vec<ReleaseHit>,
}

#[derive(Deserialize)]
struct ReleaseHit {
    id: String,
}

/// Escapa un valor para ir entre comillas dentro de una consulta Lucene de MusicBrainz.
fn lucene_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        if ch == '"' || ch == '\\' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

/// `true` si `id` tiene forma de MBID (UUID): evita construir URLs con contenido arbitrario.
fn is_mbid(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Busca el álbum en MusicBrainz y descarga la portada *front* de Cover Art Archive.
/// `Ok(None)` si no hay coincidencias o ninguna tiene portada.
pub async fn fetch_front_cover(
    endpoints: &CoverEndpoints,
    album: &str,
    artist: Option<&str>,
) -> AppResult<Option<Vec<u8>>> {
    let album = album.trim();
    if album.is_empty() {
        return Err(AppError::InvalidInput(
            "El álbum no puede estar vacío".into(),
        ));
    }
    let artist = artist.map(str::trim).filter(|a| !a.is_empty());

    let mut query = format!("release:{}", lucene_quote(album));
    if let Some(artist) = artist {
        query.push_str(" AND artist:");
        query.push_str(&lucene_quote(artist));
    }
    let mut search_url = Url::parse(&format!(
        "{}/release/",
        endpoints.musicbrainz.trim_end_matches('/')
    ))
    .map_err(|e| AppError::Internal(format!("URL de MusicBrainz no válida: {e}")))?;
    if !is_allowed_url(&search_url) {
        return Err(AppError::Network("MusicBrainz requiere HTTPS".into()));
    }
    search_url
        .query_pairs_mut()
        .append_pair("query", &query)
        .append_pair("fmt", "json")
        .append_pair("limit", "5");

    let client = build_http_client(Duration::from_secs(20))?;

    throttle_musicbrainz(endpoints.musicbrainz_min_interval).await;
    let response = client
        .get(search_url)
        .send()
        .await
        .map_err(|e| AppError::Network(format!("No se pudo consultar MusicBrainz: {e}")))?;
    if !response.status().is_success() {
        return Err(AppError::Network(format!(
            "MusicBrainz respondió HTTP {}",
            response.status()
        )));
    }
    let search: ReleaseSearch = response
        .json()
        .await
        .map_err(|e| AppError::Network(format!("Respuesta de MusicBrainz no válida: {e}")))?;

    for hit in search
        .releases
        .iter()
        .filter(|r| is_mbid(&r.id))
        .take(MAX_RELEASE_CANDIDATES)
    {
        let image_url = Url::parse(&format!(
            "{}/release/{}/front-500",
            endpoints.cover_art.trim_end_matches('/'),
            hit.id
        ))
        .map_err(|e| AppError::Internal(format!("URL de Cover Art Archive no válida: {e}")))?;
        if !is_allowed_url(&image_url) {
            return Err(AppError::Network("Cover Art Archive requiere HTTPS".into()));
        }
        let image = client.get(image_url).send().await.map_err(|e| {
            AppError::Network(format!("No se pudo consultar Cover Art Archive: {e}"))
        })?;
        let status = image.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        if !status.is_success() {
            return Err(AppError::Network(format!(
                "Cover Art Archive respondió HTTP {status}"
            )));
        }
        let bytes = image
            .bytes()
            .await
            .map_err(|e| AppError::Network(format!("Descarga de portada incompleta: {e}")))?;
        if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
            continue;
        }
        return Ok(Some(bytes.to_vec()));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex as StdMutex};

    /// Servidor HTTP local: responde según el prefijo de la ruta y registra las peticiones.
    struct LocalServer {
        base_url: String,
        requests: Arc<StdMutex<Vec<String>>>,
    }

    fn start_server(routes: HashMap<String, (u16, Vec<u8>)>) -> LocalServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let requests = Arc::new(StdMutex::new(Vec::new()));
        let log = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    continue;
                }
                loop {
                    let mut header = String::new();
                    match reader.read_line(&mut header) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if header == "\r\n" || header == "\n" => break,
                        Ok(_) => {}
                    }
                }
                let path = request_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .to_string();
                log.lock().unwrap().push(path.clone());
                let found = routes
                    .iter()
                    .find(|(prefix, _)| path.starts_with(prefix.as_str()));
                let (status, body) = match found {
                    Some((_, (status, body))) => (*status, body.clone()),
                    None => (404, b"not found".to_vec()),
                };
                let reason = if status == 200 { "OK" } else { "Not Found" };
                let head = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        LocalServer {
            base_url: format!("http://127.0.0.1:{}", addr.port()),
            requests,
        }
    }

    #[test]
    fn test_user_agent_matches_musicbrainz_policy() {
        let ua = user_agent();
        assert!(ua.starts_with("CXPlayer/"));
        assert!(ua.ends_with("(https://github.com/TheMauCX/CX-Player-Music)"));
    }

    #[test]
    fn test_lucene_quote_and_mbid_validation() {
        assert_eq!(lucene_quote(r#"A "B" \C"#), r#""A \"B\" \\C""#);
        assert!(is_mbid("76df3287-6cda-33eb-8e9a-044b5e15ffdd"));
        assert!(!is_mbid("../../etc/passwd"));
        assert!(!is_mbid("76df3287-6cda-33eb-8e9a-044b5e15ffd"));
    }

    #[test]
    fn test_plain_http_to_remote_host_is_blocked() {
        let remote = Url::parse("http://example.com/x").unwrap();
        assert!(!is_allowed_url(&remote));
        let https = Url::parse("https://example.com/x").unwrap();
        assert!(is_allowed_url(&https));
    }

    #[test]
    fn test_fetch_front_cover_uses_first_release_with_cover() {
        let mbid_no_cover = "11111111-1111-1111-1111-111111111111";
        let mbid_cover = "22222222-2222-2222-2222-222222222222";
        let search = format!(
            r#"{{"releases":[{{"id":"{mbid_no_cover}"}},{{"id":"../evil"}},{{"id":"{mbid_cover}"}}]}}"#
        );
        let image = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        let mut routes = HashMap::new();
        routes.insert("/ws/2/release/".to_string(), (200, search.into_bytes()));
        routes.insert(
            format!("/cover/release/{mbid_cover}/front-500"),
            (200, image.clone()),
        );
        let server = start_server(routes);
        let endpoints = CoverEndpoints {
            musicbrainz: format!("{}/ws/2", server.base_url),
            cover_art: format!("{}/cover", server.base_url),
            musicbrainz_min_interval: Duration::ZERO,
        };

        let bytes = tauri::async_runtime::block_on(fetch_front_cover(
            &endpoints,
            "Kind of Blue",
            Some("Miles Davis"),
        ))
        .expect("fetch");
        assert_eq!(bytes, Some(image));

        let log = server.requests.lock().unwrap().clone();
        assert!(log[0].contains("query="));
        assert!(log[0].contains("fmt=json"));
        // El MBID inválido nunca se usa para construir una URL.
        assert!(log.iter().all(|p| !p.contains("evil")));
        assert_eq!(
            log.len(),
            3,
            "búsqueda + front sin portada + front con portada"
        );
    }

    #[test]
    fn test_fetch_front_cover_none_when_no_releases_and_error_on_http_failure() {
        let mut routes = HashMap::new();
        routes.insert(
            "/ws/2/release/".to_string(),
            (200, br#"{"releases":[]}"#.to_vec()),
        );
        let server = start_server(routes);
        let endpoints = CoverEndpoints {
            musicbrainz: format!("{}/ws/2", server.base_url),
            cover_art: format!("{}/cover", server.base_url),
            musicbrainz_min_interval: Duration::ZERO,
        };
        let none = tauri::async_runtime::block_on(fetch_front_cover(&endpoints, "Nada", None))
            .expect("fetch");
        assert!(none.is_none());

        let failing = CoverEndpoints {
            musicbrainz: "http://127.0.0.1:1/ws/2".to_string(),
            cover_art: format!("{}/cover", server.base_url),
            musicbrainz_min_interval: Duration::ZERO,
        };
        let err = tauri::async_runtime::block_on(fetch_front_cover(&failing, "Nada", None))
            .expect_err("network error");
        assert_eq!(err.code().as_str(), "NETWORK_ERROR");
    }

    #[test]
    fn test_throttle_spaces_requests() {
        let interval = Duration::from_millis(120);
        let started = Instant::now();
        tauri::async_runtime::block_on(async {
            throttle_musicbrainz(interval).await;
            throttle_musicbrainz(interval).await;
        });
        // La segunda llamada espera como mínimo un intervalo desde la reserva de la primera.
        assert!(started.elapsed() >= interval);
    }
}
