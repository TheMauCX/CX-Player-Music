//! Scrobbling a ListenBrainz y Last.fm (WP48, `docs/contracts/ipc.md` §2.13).
//!
//! * Todo está **desactivado por defecto**: con `Settings` por defecto no se hace ninguna petición.
//! * Las credenciales de usuario viven solo en `keyring` ([`super::secrets`]); la cola
//!   `scrobble_queue` guarda únicamente metadatos de la pista, nunca tokens.
//! * La API key y el secreto de Last.fm se inyectan en compilación con `option_env!`
//!   (`CX_LASTFM_API_KEY`, `CX_LASTFM_SECRET`); si faltan, Last.fm queda deshabilitado.
//! * Las peticiones de red nunca se hacen en el hilo de audio: el trabajo lo ejecuta el hilo
//!   `cx-scrobble` (ver `super`) y los comandos de conexión son `async`.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use md5::{Digest, Md5};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::secrets::{
    load_credential, save_credential, SecretStore, StoredCredential, ACCOUNT_LASTFM,
    ACCOUNT_LISTENBRAINZ,
};
use crate::db::repo_extras::scrobble_queue;
use crate::db::{repo_tracks, Db};
use crate::error::{AppError, AppResult};
use crate::state::{ScrobbleAuthStart, ScrobbleService, ScrobbleStatus, Settings, TrackDetail};

/// Máximo de envíos por lote (contrato WP48).
pub const MAX_BATCH: usize = 50;

const LISTENBRAINZ_BASE: &str = "https://api.listenbrainz.org";
const LASTFM_API: &str = "https://ws.audioscrobbler.com/2.0/";
const LASTFM_AUTH_URL: &str = "https://www.last.fm/api/auth/";
const CLIENT_NAME: &str = "CX Player";

/// Mensaje (estable) del estado de Last.fm cuando la compilación no incluye la API key.
pub const LASTFM_UNAVAILABLE: &str =
    "Last.fm no está disponible en esta compilación (falta la clave de la aplicación).";

/// Espera base y tope del reintento exponencial de una cola con envíos fallidos.
const BACKOFF_BASE: Duration = Duration::from_secs(15);
const BACKOFF_MAX: Duration = Duration::from_secs(30 * 60);

// ---------------------------------------------------------------------------
// Credenciales de aplicación (compilación)
// ---------------------------------------------------------------------------

/// API key y secreto de Last.fm de la aplicación.
#[derive(Clone)]
pub struct LastfmApp {
    pub api_key: String,
    pub secret: String,
}

impl std::fmt::Debug for LastfmApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LastfmApp").finish_non_exhaustive()
    }
}

/// Credenciales de Last.fm inyectadas en compilación, si existen y no están vacías.
pub fn lastfm_app_from_build() -> Option<LastfmApp> {
    match (
        option_env!("CX_LASTFM_API_KEY"),
        option_env!("CX_LASTFM_SECRET"),
    ) {
        (Some(key), Some(secret)) if !key.trim().is_empty() && !secret.trim().is_empty() => {
            Some(LastfmApp {
                api_key: key.trim().to_string(),
                secret: secret.trim().to_string(),
            })
        }
        _ => None,
    }
}

/// URLs base de los servicios (sustituibles en tests por un servidor HTTP local).
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub listenbrainz_base: String,
    pub lastfm_api: String,
    pub lastfm_auth: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            listenbrainz_base: LISTENBRAINZ_BASE.to_string(),
            lastfm_api: LASTFM_API.to_string(),
            lastfm_auth: LASTFM_AUTH_URL.to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Modelo de la cola
// ---------------------------------------------------------------------------

/// Metadatos de una escucha. Es el contenido (`payload_json`) de `scrobble_queue`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrobbleTrack {
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    pub duration_s: Option<i64>,
    /// Segundos Unix del inicio de la escucha (`None` en "ahora suena").
    pub listened_at: Option<i64>,
}

impl ScrobbleTrack {
    /// Construye los metadatos desde la ficha de la pista. Sin artista o sin título no se
    /// puede scrobblear (ambos servicios los exigen).
    pub fn from_detail(detail: &TrackDetail, listened_at: Option<i64>) -> Option<Self> {
        Self::from_parts(
            &TrackParts {
                path: &detail.path,
                title: detail.title.as_deref(),
                artist: detail.artist.as_deref(),
                album_artist: detail.album_artist.as_deref(),
                album: detail.album.as_deref(),
                duration_ms: detail.duration_ms,
            },
            listened_at,
        )
    }

    fn from_parts(parts: &TrackParts<'_>, listened_at: Option<i64>) -> Option<Self> {
        let clean = |s: Option<&str>| {
            s.map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        let title = clean(parts.title).or_else(|| {
            std::path::Path::new(parts.path)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        })?;
        let artist = clean(parts.artist).or_else(|| clean(parts.album_artist))?;
        Some(Self {
            artist,
            title,
            album: clean(parts.album),
            duration_s: parts.duration_ms.map(|ms| ms / 1000).filter(|s| *s > 0),
            listened_at,
        })
    }
}

/// Campos de la ficha de pista que intervienen en el scrobble.
struct TrackParts<'a> {
    path: &'a str,
    title: Option<&'a str>,
    artist: Option<&'a str>,
    album_artist: Option<&'a str>,
    album: Option<&'a str>,
    duration_ms: Option<i64>,
}

/// Espera antes del siguiente intento tras `failures` fallos seguidos (0 = sin espera).
pub fn backoff_delay(failures: u32) -> Duration {
    if failures == 0 {
        return Duration::ZERO;
    }
    let exp = failures.saturating_sub(1).min(16);
    BACKOFF_BASE.saturating_mul(1u32 << exp).min(BACKOFF_MAX)
}

// ---------------------------------------------------------------------------
// Firma y construcción de peticiones
// ---------------------------------------------------------------------------

/// Firma `api_sig` de Last.fm: MD5 (hex en minúsculas) de los parámetros ordenados por nombre
/// y concatenados como `nombrevalor`, seguidos del secreto. `format` y `callback` no se firman.
pub fn lastfm_sign(params: &[(String, String)], secret: &str) -> String {
    let mut sorted: Vec<&(String, String)> = params
        .iter()
        .filter(|(k, _)| k != "format" && k != "callback")
        .collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Md5::new();
    for (k, v) in sorted {
        hasher.update(k.as_bytes());
        hasher.update(v.as_bytes());
    }
    hasher.update(secret.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn param(k: &str, v: impl Into<String>) -> (String, String) {
    (k.to_string(), v.into())
}

/// Añade `api_sig` y `format=json` a los parámetros de una llamada firmada.
fn lastfm_finalize(mut params: Vec<(String, String)>, secret: &str) -> Vec<(String, String)> {
    let sig = lastfm_sign(&params, secret);
    params.push(param("api_sig", sig));
    params.push(param("format", "json"));
    params
}

/// Parámetros (sin firmar) de `track.scrobble` para un lote de hasta [`MAX_BATCH`] escuchas.
pub fn lastfm_scrobble_params(
    tracks: &[ScrobbleTrack],
    session_key: &str,
    api_key: &str,
) -> Vec<(String, String)> {
    let mut params = vec![
        param("method", "track.scrobble"),
        param("api_key", api_key),
        param("sk", session_key),
    ];
    for (i, t) in tracks.iter().enumerate() {
        params.push(param(&format!("artist[{i}]"), t.artist.clone()));
        params.push(param(&format!("track[{i}]"), t.title.clone()));
        params.push(param(
            &format!("timestamp[{i}]"),
            t.listened_at.unwrap_or(0).to_string(),
        ));
        if let Some(album) = &t.album {
            params.push(param(&format!("album[{i}]"), album.clone()));
        }
        if let Some(d) = t.duration_s {
            params.push(param(&format!("duration[{i}]"), d.to_string()));
        }
    }
    params
}

/// Parámetros (sin firmar) de `track.updateNowPlaying`.
pub fn lastfm_now_playing_params(
    track: &ScrobbleTrack,
    session_key: &str,
    api_key: &str,
) -> Vec<(String, String)> {
    let mut params = vec![
        param("method", "track.updateNowPlaying"),
        param("api_key", api_key),
        param("sk", session_key),
        param("artist", track.artist.clone()),
        param("track", track.title.clone()),
    ];
    if let Some(album) = &track.album {
        params.push(param("album", album.clone()));
    }
    if let Some(d) = track.duration_s {
        params.push(param("duration", d.to_string()));
    }
    params
}

fn lb_track_metadata(track: &ScrobbleTrack) -> Value {
    let mut info = json!({
        "media_player": CLIENT_NAME,
        "submission_client": CLIENT_NAME,
        "submission_client_version": env!("CARGO_PKG_VERSION"),
    });
    if let Some(d) = track.duration_s {
        info["duration_ms"] = json!(d * 1000);
    }
    let mut meta = json!({
        "artist_name": track.artist,
        "track_name": track.title,
        "additional_info": info,
    });
    if let Some(album) = &track.album {
        meta["release_name"] = json!(album);
    }
    meta
}

/// Cuerpo de `submit-listens`. `playing_now` no lleva `listened_at`; con más de una escucha
/// el tipo debe ser `import` (`single` admite exactamente una).
pub fn listenbrainz_body(listen_type: &str, tracks: &[ScrobbleTrack]) -> Value {
    let payload: Vec<Value> = tracks
        .iter()
        .map(|t| {
            let mut item = json!({ "track_metadata": lb_track_metadata(t) });
            if listen_type != "playing_now" {
                item["listened_at"] = json!(t.listened_at.unwrap_or(0));
            }
            item
        })
        .collect();
    json!({ "listen_type": listen_type, "payload": payload })
}

fn form_encode(params: &[(String, String)]) -> String {
    let mut url = Url::parse("http://localhost/").expect("URL base válida");
    url.query_pairs_mut()
        .extend_pairs(params.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    url.query().unwrap_or_default().to_string()
}

// ---------------------------------------------------------------------------
// Resultado de un envío
// ---------------------------------------------------------------------------

/// Resultado de una petición a un servicio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    Ok,
    /// Fallo temporal (red, 5xx, límite de peticiones): se reintenta con espera exponencial.
    Transient(String),
    /// Credencial rechazada o revocada: hay que volver a conectar.
    Auth(String),
    /// El servicio rechaza ese contenido: reintentar no sirve.
    Rejected(String),
}

/// Resumen de un intento de vaciar la cola de un servicio.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlushReport {
    pub sent: usize,
    pub dropped: usize,
    pub error: Option<String>,
    /// `true` si el fallo es recuperable y conviene reintentar más tarde.
    pub retry: bool,
}

/// Planificador de reintentos por servicio (espera exponencial; sin red no se pierde nada).
#[derive(Debug, Default, Clone)]
pub struct RetrySchedule {
    failures: u32,
    next_try: Option<std::time::Instant>,
}

impl RetrySchedule {
    pub fn due(&self, now: std::time::Instant) -> bool {
        self.next_try.is_none_or(|t| now >= t)
    }

    pub fn on_success(&mut self) {
        self.failures = 0;
        self.next_try = None;
    }

    pub fn on_failure(&mut self, now: std::time::Instant) {
        self.failures = self.failures.saturating_add(1);
        self.next_try = Some(now + backoff_delay(self.failures));
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }
}

// ---------------------------------------------------------------------------
// Núcleo
// ---------------------------------------------------------------------------

const fn account(service: ScrobbleService) -> &'static str {
    match service {
        ScrobbleService::Listenbrainz => ACCOUNT_LISTENBRAINZ,
        ScrobbleService::Lastfm => ACCOUNT_LASTFM,
    }
}

const fn slot(service: ScrobbleService) -> usize {
    match service {
        ScrobbleService::Listenbrainz => 0,
        ScrobbleService::Lastfm => 1,
    }
}

/// Todos los servicios, en orden estable.
pub const SERVICES: [ScrobbleService; 2] = [ScrobbleService::Listenbrainz, ScrobbleService::Lastfm];

static INIT_RUSTLS_PROVIDER: std::sync::Once = std::sync::Once::new();

type StatusCallback = Box<dyn Fn(&ScrobbleStatus) + Send + Sync>;

/// Lógica de scrobbling independiente de Tauri (testable con servidor HTTP local).
pub struct ScrobbleCore {
    db: Arc<Db>,
    secrets: Arc<dyn SecretStore>,
    endpoints: Endpoints,
    lastfm: Option<LastfmApp>,
    client: OnceLock<Client>,
    last_error: Mutex<[Option<String>; 2]>,
    pending_lastfm_token: Mutex<Option<String>>,
    on_status: StatusCallback,
}

impl ScrobbleCore {
    pub fn new(
        db: Arc<Db>,
        secrets: Arc<dyn SecretStore>,
        endpoints: Endpoints,
        lastfm: Option<LastfmApp>,
        on_status: StatusCallback,
    ) -> Self {
        Self {
            db,
            secrets,
            endpoints,
            lastfm,
            client: OnceLock::new(),
            last_error: Mutex::new([None, None]),
            pending_lastfm_token: Mutex::new(None),
            on_status,
        }
    }

    fn client(&self) -> AppResult<&Client> {
        if let Some(c) = self.client.get() {
            return Ok(c);
        }
        INIT_RUSTLS_PROVIDER.call_once(|| {
            if rustls::crypto::CryptoProvider::get_default().is_none() {
                let _ = rustls::crypto::ring::default_provider().install_default();
            }
        });
        let built = Client::builder()
            .user_agent(concat!("CX-Player/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| {
                AppError::Internal(format!("No se pudo inicializar el cliente HTTP: {e}"))
            })?;
        let _ = self.client.set(built);
        self.client
            .get()
            .ok_or_else(|| AppError::Internal("Cliente HTTP no disponible".to_string()))
    }

    fn settings(&self) -> Settings {
        self.db.read(repo_tracks::get_settings).unwrap_or_default()
    }

    fn set_error(&self, service: ScrobbleService, error: Option<String>) {
        if let Ok(mut errors) = self.last_error.lock() {
            errors[slot(service)] = error;
        }
    }

    fn get_error(&self, service: ScrobbleService) -> Option<String> {
        self.last_error
            .lock()
            .ok()
            .and_then(|e| e[slot(service)].clone())
    }

    fn available(&self, service: ScrobbleService) -> bool {
        match service {
            ScrobbleService::Listenbrainz => true,
            ScrobbleService::Lastfm => self.lastfm.is_some(),
        }
    }

    fn lastfm_app(&self) -> AppResult<&LastfmApp> {
        self.lastfm
            .as_ref()
            .ok_or_else(|| AppError::Auth(LASTFM_UNAVAILABLE.to_string()))
    }

    fn credential(&self, service: ScrobbleService) -> AppResult<Option<StoredCredential>> {
        load_credential(self.secrets.as_ref(), account(service))
    }

    /// Estado actual de un servicio (lee ajustes, credencial y cola).
    pub fn status(&self, service: ScrobbleService) -> ScrobbleStatus {
        let settings = self.settings();
        let flag = match service {
            ScrobbleService::Listenbrainz => settings.scrobble_listenbrainz,
            ScrobbleService::Lastfm => settings.scrobble_lastfm,
        };
        let (connected, username, store_error) = match self.credential(service) {
            Ok(Some(c)) => (true, Some(c.username), None),
            Ok(None) => (false, None, None),
            Err(e) => (false, None, Some(e.to_string())),
        };
        let pending = self.pending(service);
        let last_error = if self.available(service) {
            store_error.or_else(|| self.get_error(service))
        } else {
            Some(LASTFM_UNAVAILABLE.to_string())
        };
        ScrobbleStatus {
            service,
            enabled: flag && self.available(service),
            connected,
            username,
            pending,
            last_error,
        }
    }

    pub fn all_status(&self) -> Vec<ScrobbleStatus> {
        SERVICES.iter().map(|s| self.status(*s)).collect()
    }

    fn emit_status(&self, service: ScrobbleService) -> ScrobbleStatus {
        let status = self.status(service);
        (self.on_status)(&status);
        status
    }

    /// Escuchas pendientes de envío del servicio.
    pub fn pending(&self, service: ScrobbleService) -> i64 {
        self.db
            .read(|conn| scrobble_queue::count_pending(conn, service))
            .unwrap_or(0)
    }

    /// `true` si el servicio está activado en `Settings` **y** conectado.
    pub fn is_active(&self, service: ScrobbleService) -> bool {
        let status = self.status(service);
        status.enabled && status.connected
    }

    /// `true` si algún servicio está activado en `Settings` (sin leer el almacén de credenciales).
    pub fn any_enabled(&self) -> bool {
        let s = self.settings();
        s.scrobble_listenbrainz || (s.scrobble_lastfm && self.lastfm.is_some())
    }

    // --- Conexión ---------------------------------------------------------

    /// Inicia la autenticación. Last.fm: pide un token y devuelve la URL de autorización;
    /// ListenBrainz: no hace nada (el usuario pega su token).
    pub async fn begin_auth(&self, service: ScrobbleService) -> AppResult<ScrobbleAuthStart> {
        match service {
            ScrobbleService::Listenbrainz => Ok(ScrobbleAuthStart {
                service,
                auth_url: None,
            }),
            ScrobbleService::Lastfm => {
                let app = self.lastfm_app()?;
                let value = self
                    .lastfm_call(app, vec![param("method", "auth.getToken")])
                    .await?;
                let token = value
                    .get("token")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| {
                        AppError::Network("Last.fm no devolvió un token de autorización".into())
                    })?
                    .to_string();
                let mut url = Url::parse(&self.endpoints.lastfm_auth).map_err(|e| {
                    AppError::Internal(format!("URL de autorización no válida: {e}"))
                })?;
                url.query_pairs_mut()
                    .append_pair("api_key", &app.api_key)
                    .append_pair("token", &token);
                if let Ok(mut pending) = self.pending_lastfm_token.lock() {
                    *pending = Some(token);
                }
                Ok(ScrobbleAuthStart {
                    service,
                    auth_url: Some(url.to_string()),
                })
            }
        }
    }

    /// Completa la conexión. ListenBrainz: `token` pegado por el usuario (se valida).
    /// Last.fm: intercambia el token pendiente de [`begin_auth`](Self::begin_auth) por una sesión.
    pub async fn connect(
        &self,
        service: ScrobbleService,
        token: Option<String>,
    ) -> AppResult<ScrobbleStatus> {
        let credential = match service {
            ScrobbleService::Listenbrainz => {
                let token = token
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| {
                        AppError::InvalidInput("Pega tu token de ListenBrainz.".to_string())
                    })?;
                self.listenbrainz_validate(token).await?
            }
            ScrobbleService::Lastfm => {
                let app = self.lastfm_app()?;
                let pending = self
                    .pending_lastfm_token
                    .lock()
                    .ok()
                    .and_then(|t| t.clone());
                let token = token
                    .filter(|t| !t.trim().is_empty())
                    .or(pending)
                    .ok_or_else(|| {
                        AppError::InvalidInput(
                            "Primero inicia la autorización de Last.fm.".to_string(),
                        )
                    })?;
                let value = self
                    .lastfm_call(
                        app,
                        vec![param("method", "auth.getSession"), param("token", token)],
                    )
                    .await?;
                let session = value
                    .get("session")
                    .ok_or_else(|| AppError::Auth("Last.fm no devolvió la sesión.".to_string()))?;
                let key = session
                    .get("key")
                    .and_then(Value::as_str)
                    .filter(|k| !k.is_empty())
                    .ok_or_else(|| AppError::Auth("Last.fm no devolvió la sesión.".to_string()))?;
                let name = session
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Last.fm")
                    .to_string();
                if let Ok(mut pending) = self.pending_lastfm_token.lock() {
                    *pending = None;
                }
                StoredCredential {
                    username: name,
                    secret: key.to_string(),
                }
            }
        };
        save_credential(self.secrets.as_ref(), account(service), &credential)?;
        self.set_error(service, None);
        Ok(self.emit_status(service))
    }

    /// Olvida la credencial del servicio (la cola pendiente se conserva).
    pub fn disconnect(&self, service: ScrobbleService) -> AppResult<ScrobbleStatus> {
        self.secrets.delete(account(service))?;
        if service == ScrobbleService::Lastfm {
            if let Ok(mut pending) = self.pending_lastfm_token.lock() {
                *pending = None;
            }
        }
        self.set_error(service, None);
        Ok(self.emit_status(service))
    }

    // --- Escuchas ---------------------------------------------------------

    /// Encola una escucha para cada servicio activo. Devuelve los servicios que la recibieron.
    pub fn enqueue_listen(&self, track: &ScrobbleTrack) -> Vec<ScrobbleService> {
        let Ok(payload) = serde_json::to_string(track) else {
            return Vec::new();
        };
        let mut queued = Vec::new();
        for service in SERVICES {
            if !self.is_active(service) {
                continue;
            }
            if self
                .db
                .write(|conn| scrobble_queue::enqueue(conn, service, &payload))
                .is_ok()
            {
                queued.push(service);
                self.emit_status(service);
            }
        }
        queued
    }

    /// Avisa de "ahora suena" a los servicios activos. Los fallos se ignoran (es efímero).
    pub async fn now_playing(&self, track: &ScrobbleTrack) {
        for service in SERVICES {
            if !self.is_active(service) {
                continue;
            }
            let Ok(Some(cred)) = self.credential(service) else {
                continue;
            };
            let _ = match service {
                ScrobbleService::Listenbrainz => {
                    self.listenbrainz_submit(&cred, "playing_now", std::slice::from_ref(track))
                        .await
                }
                ScrobbleService::Lastfm => match &self.lastfm {
                    Some(app) => {
                        let params = lastfm_now_playing_params(track, &cred.secret, &app.api_key);
                        self.lastfm_send(app, params).await
                    }
                    None => SendOutcome::Ok,
                },
            };
        }
    }

    /// Envía hasta [`MAX_BATCH`] escuchas pendientes del servicio.
    pub async fn flush(&self, service: ScrobbleService) -> FlushReport {
        let report = self.flush_inner(service).await;
        match &report.error {
            Some(e) => self.set_error(service, Some(e.clone())),
            None => self.set_error(service, None),
        }
        if report.sent > 0 || report.dropped > 0 || report.error.is_some() {
            self.emit_status(service);
        }
        report
    }

    async fn flush_inner(&self, service: ScrobbleService) -> FlushReport {
        let mut report = FlushReport::default();
        let items = match self
            .db
            .read(|conn| scrobble_queue::peek_batch(conn, service, MAX_BATCH))
        {
            Ok(items) => items,
            Err(e) => {
                report.error = Some(e.to_string());
                report.retry = true;
                return report;
            }
        };
        if items.is_empty() {
            return report;
        }
        let cred = match self.credential(service) {
            Ok(Some(c)) => c,
            Ok(None) => {
                report.error = Some("El servicio no está conectado.".to_string());
                return report;
            }
            Err(e) => {
                report.error = Some(e.to_string());
                report.retry = true;
                return report;
            }
        };

        // Filas ilegibles (no deberían existir) se descartan para no atascar la cola.
        let mut ids = Vec::new();
        let mut tracks = Vec::new();
        let mut poison = Vec::new();
        for item in &items {
            match serde_json::from_str::<ScrobbleTrack>(&item.payload_json) {
                Ok(t) if t.listened_at.is_some() => {
                    ids.push(item.id);
                    tracks.push(t);
                }
                _ => poison.push(item.id),
            }
        }
        if !poison.is_empty() {
            report.dropped += self
                .db
                .write(|conn| scrobble_queue::mark_sent(conn, &poison))
                .unwrap_or(0);
        }
        if tracks.is_empty() {
            return report;
        }

        match self.send_batch(service, &cred, &tracks).await {
            SendOutcome::Ok => {
                report.sent += self
                    .db
                    .write(|conn| scrobble_queue::mark_sent(conn, &ids))
                    .unwrap_or(0);
            }
            SendOutcome::Transient(e) => {
                let _ = self
                    .db
                    .write(|conn| scrobble_queue::bump_attempts(conn, &ids));
                report.error = Some(e);
                report.retry = true;
            }
            SendOutcome::Auth(e) => {
                report.error = Some(e);
                report.retry = true;
            }
            SendOutcome::Rejected(e) => {
                if tracks.len() == 1 {
                    report.dropped += self
                        .db
                        .write(|conn| scrobble_queue::mark_sent(conn, &ids))
                        .unwrap_or(0);
                    report.error = Some(format!("Escucha rechazada por el servicio: {e}"));
                } else {
                    // Un contenido inválido no debe bloquear al resto: se reenvía uno a uno.
                    self.flush_individually(service, &cred, &ids, &tracks, &mut report)
                        .await;
                }
            }
        }
        report
    }

    async fn flush_individually(
        &self,
        service: ScrobbleService,
        cred: &StoredCredential,
        ids: &[i64],
        tracks: &[ScrobbleTrack],
        report: &mut FlushReport,
    ) {
        for (id, track) in ids.iter().zip(tracks) {
            match self
                .send_batch(service, cred, std::slice::from_ref(track))
                .await
            {
                SendOutcome::Ok => {
                    report.sent += self
                        .db
                        .write(|conn| scrobble_queue::mark_sent(conn, &[*id]))
                        .unwrap_or(0);
                }
                SendOutcome::Rejected(e) => {
                    report.dropped += self
                        .db
                        .write(|conn| scrobble_queue::mark_sent(conn, &[*id]))
                        .unwrap_or(0);
                    report.error = Some(format!("Escucha rechazada por el servicio: {e}"));
                }
                SendOutcome::Transient(e) => {
                    let _ = self
                        .db
                        .write(|conn| scrobble_queue::bump_attempts(conn, &[*id]));
                    report.error = Some(e);
                    report.retry = true;
                    return;
                }
                SendOutcome::Auth(e) => {
                    report.error = Some(e);
                    report.retry = true;
                    return;
                }
            }
        }
    }

    async fn send_batch(
        &self,
        service: ScrobbleService,
        cred: &StoredCredential,
        tracks: &[ScrobbleTrack],
    ) -> SendOutcome {
        match service {
            ScrobbleService::Listenbrainz => {
                let kind = if tracks.len() == 1 {
                    "single"
                } else {
                    "import"
                };
                self.listenbrainz_submit(cred, kind, tracks).await
            }
            ScrobbleService::Lastfm => match &self.lastfm {
                Some(app) => {
                    let params = lastfm_scrobble_params(tracks, &cred.secret, &app.api_key);
                    self.lastfm_send(app, params).await
                }
                None => SendOutcome::Auth(LASTFM_UNAVAILABLE.to_string()),
            },
        }
    }

    // --- ListenBrainz -----------------------------------------------------

    async fn listenbrainz_validate(&self, token: &str) -> AppResult<StoredCredential> {
        let url = format!(
            "{}/1/validate-token",
            self.endpoints.listenbrainz_base.trim_end_matches('/')
        );
        let resp = self
            .client()?
            .get(url)
            .header("Authorization", format!("Token {token}"))
            .send()
            .await
            .map_err(|e| {
                AppError::Network(format!("No se pudo contactar con ListenBrainz: {e}"))
            })?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if status.is_server_error() || status.as_u16() == 429 {
            return Err(AppError::Network(
                "ListenBrainz no está disponible ahora mismo.".to_string(),
            ));
        }
        let valid = body.get("valid").and_then(Value::as_bool).unwrap_or(false);
        if !status.is_success() || !valid {
            return Err(AppError::Auth(
                "ListenBrainz rechazó el token. Revisa que esté copiado completo.".to_string(),
            ));
        }
        let username = body
            .get("user_name")
            .and_then(Value::as_str)
            .unwrap_or("ListenBrainz")
            .to_string();
        Ok(StoredCredential {
            username,
            secret: token.to_string(),
        })
    }

    async fn listenbrainz_submit(
        &self,
        cred: &StoredCredential,
        listen_type: &str,
        tracks: &[ScrobbleTrack],
    ) -> SendOutcome {
        let client = match self.client() {
            Ok(c) => c,
            Err(e) => return SendOutcome::Transient(e.to_string()),
        };
        let url = format!(
            "{}/1/submit-listens",
            self.endpoints.listenbrainz_base.trim_end_matches('/')
        );
        let resp = client
            .post(url)
            .header("Authorization", format!("Token {}", cred.secret))
            .json(&listenbrainz_body(listen_type, tracks))
            .send()
            .await;
        match resp {
            Err(e) => SendOutcome::Transient(format!("Sin conexión con ListenBrainz: {e}")),
            Ok(resp) => {
                let code = resp.status().as_u16();
                match code {
                    200..=299 => SendOutcome::Ok,
                    401 | 403 => SendOutcome::Auth(
                        "ListenBrainz rechazó el token: vuelve a conectar la cuenta.".to_string(),
                    ),
                    429 | 500..=599 => {
                        SendOutcome::Transient(format!("ListenBrainz respondió {code}"))
                    }
                    _ => SendOutcome::Rejected(format!("ListenBrainz respondió {code}")),
                }
            }
        }
    }

    // --- Last.fm ----------------------------------------------------------

    /// Llamada firmada que devuelve el JSON de la respuesta (errores como `AppError`).
    async fn lastfm_call(
        &self,
        app: &LastfmApp,
        mut params: Vec<(String, String)>,
    ) -> AppResult<Value> {
        params.push(param("api_key", app.api_key.clone()));
        let signed = lastfm_finalize(params, &app.secret);
        let (code, body) = self
            .lastfm_post(&signed)
            .await
            .map_err(|e| AppError::Network(format!("No se pudo contactar con Last.fm: {e}")))?;
        if let Some((err_code, message)) = lastfm_error(&body) {
            return Err(match classify_lastfm_error(err_code) {
                ErrorClass::Auth => AppError::Auth(format!("Last.fm: {message}")),
                ErrorClass::Transient => AppError::Network(format!("Last.fm: {message}")),
                ErrorClass::Rejected => AppError::InvalidInput(format!("Last.fm: {message}")),
            });
        }
        if code >= 500 {
            return Err(AppError::Network(format!("Last.fm respondió {code}")));
        }
        Ok(body)
    }

    async fn lastfm_send(&self, app: &LastfmApp, params: Vec<(String, String)>) -> SendOutcome {
        let signed = lastfm_finalize(params, &app.secret);
        match self.lastfm_post(&signed).await {
            Err(e) => SendOutcome::Transient(format!("Sin conexión con Last.fm: {e}")),
            Ok((code, body)) => {
                if let Some((err_code, message)) = lastfm_error(&body) {
                    return match classify_lastfm_error(err_code) {
                        ErrorClass::Auth => SendOutcome::Auth(format!(
                            "Last.fm rechazó la sesión ({message}): vuelve a conectar la cuenta."
                        )),
                        ErrorClass::Transient => {
                            SendOutcome::Transient(format!("Last.fm: {message}"))
                        }
                        ErrorClass::Rejected => {
                            SendOutcome::Rejected(format!("Last.fm: {message}"))
                        }
                    };
                }
                match code {
                    200..=299 => SendOutcome::Ok,
                    429 | 500..=599 => SendOutcome::Transient(format!("Last.fm respondió {code}")),
                    _ => SendOutcome::Rejected(format!("Last.fm respondió {code}")),
                }
            }
        }
    }

    async fn lastfm_post(&self, params: &[(String, String)]) -> Result<(u16, Value), String> {
        let client = self.client().map_err(|e| e.to_string())?;
        let resp = client
            .post(&self.endpoints.lastfm_api)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form_encode(params))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let code = resp.status().as_u16();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        Ok((code, body))
    }
}

fn lastfm_error(body: &Value) -> Option<(i64, String)> {
    let code = body.get("error").and_then(Value::as_i64)?;
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("error desconocido")
        .to_string();
    Some((code, message))
}

#[derive(Debug, PartialEq, Eq)]
enum ErrorClass {
    Auth,
    Transient,
    Rejected,
}

/// Clasifica los códigos de error de la API de Last.fm.
fn classify_lastfm_error(code: i64) -> ErrorClass {
    match code {
        // Autenticación, sesión, clave de API o token inválidos o revocados.
        4 | 9 | 10 | 14 | 15 | 26 => ErrorClass::Auth,
        // Operación fallida, servicio temporalmente no disponible, límite de peticiones.
        8 | 11 | 16 | 29 => ErrorClass::Transient,
        _ => ErrorClass::Rejected,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    use super::*;
    use crate::integrations::secrets::MemoryStore;

    // --- Servidor HTTP local ------------------------------------------------

    #[derive(Debug, Clone)]
    struct Recorded {
        path: String,
        authorization: Option<String>,
        body: String,
    }

    struct TestServer {
        base: String,
        recorded: Arc<Mutex<Vec<Recorded>>>,
        responses: Arc<Mutex<VecDeque<(u16, String)>>>,
        stop: Arc<AtomicBool>,
    }

    impl TestServer {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let recorded = Arc::new(Mutex::new(Vec::new()));
            let responses: Arc<Mutex<VecDeque<(u16, String)>>> =
                Arc::new(Mutex::new(VecDeque::new()));
            let stop = Arc::new(AtomicBool::new(false));
            {
                let recorded = Arc::clone(&recorded);
                let responses = Arc::clone(&responses);
                let stop = Arc::clone(&stop);
                std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        match listener.accept() {
                            Ok((mut stream, _)) => {
                                stream.set_nonblocking(false).unwrap();
                                handle(&mut stream, &recorded, &responses);
                            }
                            Err(_) => std::thread::sleep(Duration::from_millis(5)),
                        }
                    }
                });
            }
            Self {
                base: format!("http://127.0.0.1:{port}"),
                recorded,
                responses,
                stop,
            }
        }

        fn push(&self, status: u16, body: &str) {
            self.responses
                .lock()
                .unwrap()
                .push_back((status, body.to_string()));
        }

        fn requests(&self) -> Vec<Recorded> {
            self.recorded.lock().unwrap().clone()
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    fn handle(
        stream: &mut std::net::TcpStream,
        recorded: &Mutex<Vec<Recorded>>,
        responses: &Mutex<VecDeque<(u16, String)>>,
    ) {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end = loop {
            let n = stream.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                return;
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
        let mut lines = head.lines();
        let path = lines
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_string();
        let mut content_length = 0usize;
        let mut authorization = None;
        for line in lines {
            let lower = line.to_ascii_lowercase();
            if let Some(v) = lower.strip_prefix("content-length:") {
                content_length = v.trim().parse().unwrap_or(0);
            }
            if lower.starts_with("authorization:") {
                authorization = line.split_once(':').map(|(_, v)| v.trim().to_string());
            }
        }
        while buf.len() < header_end + content_length {
            let n = stream.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let body = String::from_utf8_lossy(&buf[header_end..]).to_string();
        recorded.lock().unwrap().push(Recorded {
            path,
            authorization,
            body,
        });
        let (status, payload) = responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or((200, "{}".to_string()));
        let response = format!(
            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
    }

    // --- Utilidades de test ------------------------------------------------

    const TEST_KEY: &str = "abc123";
    const TEST_SECRET: &str = "sekret";

    fn track(n: i64) -> ScrobbleTrack {
        ScrobbleTrack {
            artist: format!("Artista {n}"),
            title: format!("Pista {n}"),
            album: Some("Álbum".to_string()),
            duration_s: Some(200),
            listened_at: Some(1_700_000_000 + n),
        }
    }

    struct Fixture {
        server: TestServer,
        core: ScrobbleCore,
        db: Arc<Db>,
        store: Arc<MemoryStore>,
        statuses: Arc<Mutex<Vec<ScrobbleStatus>>>,
    }

    fn fixture(with_lastfm: bool) -> Fixture {
        let server = TestServer::start();
        let db = Arc::new(Db::open_in_memory().unwrap());
        let store = Arc::new(MemoryStore::new());
        let statuses = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&statuses);
        let core = ScrobbleCore::new(
            Arc::clone(&db),
            Arc::clone(&store) as Arc<dyn SecretStore>,
            Endpoints {
                listenbrainz_base: server.base.clone(),
                lastfm_api: format!("{}/2.0/", server.base),
                lastfm_auth: format!("{}/auth/", server.base),
            },
            with_lastfm.then(|| LastfmApp {
                api_key: TEST_KEY.to_string(),
                secret: TEST_SECRET.to_string(),
            }),
            Box::new(move |s| sink.lock().unwrap().push(s.clone())),
        );
        Fixture {
            server,
            core,
            db,
            store,
            statuses,
        }
    }

    fn enable(db: &Db, lb: bool, lastfm: bool) {
        let settings = Settings {
            scrobble_listenbrainz: lb,
            scrobble_lastfm: lastfm,
            ..Default::default()
        };
        db.write(|conn| repo_tracks::set_settings(conn, &settings))
            .unwrap();
    }

    fn block<F: std::future::Future>(f: F) -> F::Output {
        tauri::async_runtime::block_on(f)
    }

    fn connect_lb(fx: &Fixture) {
        fx.server
            .push(200, r#"{"valid":true,"user_name":"maucx","code":200}"#);
        let status = block(
            fx.core
                .connect(ScrobbleService::Listenbrainz, Some("  tok-lb  ".into())),
        )
        .unwrap();
        assert!(status.connected);
        assert_eq!(status.username.as_deref(), Some("maucx"));
    }

    fn form_params(body: &str) -> Vec<(String, String)> {
        Url::parse(&format!("http://x/?{body}"))
            .unwrap()
            .query_pairs()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn get_param(params: &[(String, String)], key: &str) -> Option<String> {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }

    fn assert_signed(params: &[(String, String)]) {
        let unsigned: Vec<_> = params
            .iter()
            .filter(|(k, _)| k != "api_sig" && k != "format")
            .cloned()
            .collect();
        assert_eq!(
            get_param(params, "api_sig").unwrap(),
            lastfm_sign(&unsigned, TEST_SECRET)
        );
    }

    // --- Firma api_sig -------------------------------------------------------

    #[test]
    fn md5_implementation_matches_known_vector() {
        let mut h = Md5::new();
        h.update(b"abc");
        let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn lastfm_api_sig_known_vectors() {
        // Vectores calculados de forma independiente (Python `hashlib.md5`) sobre la cadena
        // ordenada `nombrevalor...secreto`.
        let params = vec![
            param("token", "tok456"),
            param("method", "auth.getSession"),
            param("api_key", TEST_KEY),
        ];
        assert_eq!(
            lastfm_sign(&params, TEST_SECRET),
            "610b291833130b6b407213079a4f60f6"
        );
        // `format` y `callback` no se firman.
        let mut with_format = params.clone();
        with_format.push(param("format", "json"));
        with_format.push(param("callback", "cb"));
        assert_eq!(
            lastfm_sign(&with_format, TEST_SECRET),
            "610b291833130b6b407213079a4f60f6"
        );
        // Parámetros indexados y UTF-8 (se firma sobre los bytes UTF-8 sin codificar).
        let scrobble = vec![
            param("method", "track.scrobble"),
            param("api_key", TEST_KEY),
            param("sk", "SK1"),
            param("track[0]", "Army of Me"),
            param("artist[0]", "Björk"),
            param("timestamp[0]", "1700000000"),
        ];
        assert_eq!(
            lastfm_sign(&scrobble, TEST_SECRET),
            "ec2cef494f4e5b59200ca2f7532219d5"
        );
    }

    #[test]
    fn lastfm_scrobble_params_are_indexed_and_signed() {
        let t = vec![track(1), track(2)];
        let params = lastfm_finalize(lastfm_scrobble_params(&t, "SK", TEST_KEY), TEST_SECRET);
        assert_eq!(
            get_param(&params, "artist[1]").as_deref(),
            Some("Artista 2")
        );
        assert_eq!(
            get_param(&params, "timestamp[0]").as_deref(),
            Some("1700000001")
        );
        assert_eq!(get_param(&params, "format").as_deref(), Some("json"));
        assert_signed(&params);
    }

    #[test]
    fn listenbrainz_bodies_follow_the_api() {
        let single = listenbrainz_body("single", &[track(1)]);
        assert_eq!(single["listen_type"], "single");
        assert_eq!(single["payload"][0]["listened_at"], 1_700_000_001);
        assert_eq!(
            single["payload"][0]["track_metadata"]["artist_name"],
            "Artista 1"
        );
        let now = listenbrainz_body("playing_now", &[track(1)]);
        assert!(now["payload"][0].get("listened_at").is_none());
    }

    #[test]
    fn backoff_is_exponential_and_capped() {
        assert_eq!(backoff_delay(0), Duration::ZERO);
        assert_eq!(backoff_delay(1), Duration::from_secs(15));
        assert_eq!(backoff_delay(2), Duration::from_secs(30));
        assert_eq!(backoff_delay(3), Duration::from_secs(60));
        assert_eq!(backoff_delay(40), BACKOFF_MAX);

        let mut sched = RetrySchedule::default();
        let t0 = Instant::now();
        assert!(sched.due(t0));
        sched.on_failure(t0);
        assert!(!sched.due(t0 + Duration::from_secs(1)));
        assert!(sched.due(t0 + Duration::from_secs(16)));
        sched.on_success();
        assert!(sched.due(t0));
        assert_eq!(sched.failures(), 0);
    }

    // --- Comportamiento ------------------------------------------------------

    #[test]
    fn defaults_make_no_requests_and_queue_nothing() {
        let fx = fixture(true);
        // Aunque hubiera credenciales, con Settings por defecto no se encola ni se envía nada.
        fx.store
            .set(ACCOUNT_LISTENBRAINZ, r#"{"username":"u","secret":"tok"}"#)
            .unwrap();
        assert!(!fx.core.any_enabled());
        assert!(fx.core.enqueue_listen(&track(1)).is_empty());
        block(fx.core.now_playing(&track(1)));
        let report = block(fx.core.flush(ScrobbleService::Listenbrainz));
        assert_eq!(report, FlushReport::default());
        assert!(fx.server.requests().is_empty());
        assert_eq!(fx.core.pending(ScrobbleService::Listenbrainz), 0);
    }

    #[test]
    fn lastfm_without_build_credentials_is_unavailable() {
        let fx = fixture(false);
        enable(&fx.db, false, true);
        let status = fx.core.status(ScrobbleService::Lastfm);
        assert!(!status.enabled);
        assert!(!status.connected);
        assert_eq!(status.last_error.as_deref(), Some(LASTFM_UNAVAILABLE));
        let err = block(fx.core.begin_auth(ScrobbleService::Lastfm)).unwrap_err();
        assert_eq!(err.code(), crate::error::ErrorCode::AuthError);
        let err = block(fx.core.connect(ScrobbleService::Lastfm, None)).unwrap_err();
        assert_eq!(err.code(), crate::error::ErrorCode::AuthError);
        assert!(fx.server.requests().is_empty());
    }

    #[test]
    fn listenbrainz_connect_validates_token_and_stores_it_only_in_the_secret_store() {
        let fx = fixture(false);
        connect_lb(&fx);
        let reqs = fx.server.requests();
        assert_eq!(reqs[0].path, "/1/validate-token");
        assert_eq!(reqs[0].authorization.as_deref(), Some("Token tok-lb"));
        let stored = load_credential(fx.store.as_ref(), ACCOUNT_LISTENBRAINZ)
            .unwrap()
            .unwrap();
        assert_eq!(stored.secret, "tok-lb");
        // Se emitió el estado.
        assert!(fx.statuses.lock().unwrap().last().unwrap().connected);

        // Token inválido: AUTH_ERROR y no se guarda nada.
        let fx2 = fixture(false);
        fx2.server.push(200, r#"{"valid":false,"code":200}"#);
        let err = block(
            fx2.core
                .connect(ScrobbleService::Listenbrainz, Some("malo".into())),
        )
        .unwrap_err();
        assert_eq!(err.code(), crate::error::ErrorCode::AuthError);
        assert!(fx2.store.get(ACCOUNT_LISTENBRAINZ).unwrap().is_none());

        // Token vacío: INVALID_INPUT sin red.
        let fx3 = fixture(false);
        let err = block(fx3.core.connect(ScrobbleService::Listenbrainz, None)).unwrap_err();
        assert_eq!(err.code(), crate::error::ErrorCode::InvalidInput);
        assert!(fx3.server.requests().is_empty());
    }

    #[test]
    fn queue_retries_after_server_errors_and_never_stores_tokens() {
        let fx = fixture(false);
        connect_lb(&fx);
        enable(&fx.db, true, false);

        assert_eq!(
            fx.core.enqueue_listen(&track(1)),
            vec![ScrobbleService::Listenbrainz]
        );
        assert_eq!(fx.core.pending(ScrobbleService::Listenbrainz), 1);
        let queued = fx
            .db
            .read(|conn| scrobble_queue::peek_batch(conn, ScrobbleService::Listenbrainz, 10))
            .unwrap();
        assert!(!queued[0].payload_json.contains("tok-lb"));

        // 1.er intento: el servidor falla (503) -> se conserva y se cuenta el intento.
        fx.server.push(503, "{}");
        let first = block(fx.core.flush(ScrobbleService::Listenbrainz));
        assert!(first.retry);
        assert_eq!(first.sent, 0);
        assert_eq!(fx.core.pending(ScrobbleService::Listenbrainz), 1);
        assert!(fx
            .core
            .status(ScrobbleService::Listenbrainz)
            .last_error
            .is_some());
        let attempts = fx
            .db
            .read(|conn| scrobble_queue::peek_batch(conn, ScrobbleService::Listenbrainz, 10))
            .unwrap()[0]
            .attempts;
        assert_eq!(attempts, 1);

        // 2.º intento: correcto -> la cola queda vacía y el error se limpia.
        fx.server.push(200, r#"{"status":"ok"}"#);
        let second = block(fx.core.flush(ScrobbleService::Listenbrainz));
        assert_eq!(second.sent, 1);
        assert!(!second.retry);
        assert_eq!(fx.core.pending(ScrobbleService::Listenbrainz), 0);
        assert!(fx
            .core
            .status(ScrobbleService::Listenbrainz)
            .last_error
            .is_none());

        let reqs = fx.server.requests();
        let submit = reqs.last().unwrap();
        assert_eq!(submit.path, "/1/submit-listens");
        assert_eq!(submit.authorization.as_deref(), Some("Token tok-lb"));
        let body: Value = serde_json::from_str(&submit.body).unwrap();
        assert_eq!(body["listen_type"], "single");
    }

    #[test]
    fn flush_sends_at_most_fifty_per_batch() {
        let fx = fixture(false);
        connect_lb(&fx);
        enable(&fx.db, true, false);
        for n in 0..60 {
            fx.core.enqueue_listen(&track(n));
        }
        assert_eq!(fx.core.pending(ScrobbleService::Listenbrainz), 60);
        let report = block(fx.core.flush(ScrobbleService::Listenbrainz));
        assert_eq!(report.sent, MAX_BATCH);
        assert_eq!(fx.core.pending(ScrobbleService::Listenbrainz), 10);
        let last = fx.server.requests().pop().unwrap();
        let body: Value = serde_json::from_str(&last.body).unwrap();
        assert_eq!(body["listen_type"], "import");
        assert_eq!(body["payload"].as_array().unwrap().len(), MAX_BATCH);
        // El resto sale en el siguiente lote.
        let report = block(fx.core.flush(ScrobbleService::Listenbrainz));
        assert_eq!(report.sent, 10);
        assert_eq!(fx.core.pending(ScrobbleService::Listenbrainz), 0);
    }

    #[test]
    fn rejected_batch_is_resent_individually_and_only_the_bad_one_is_dropped() {
        let fx = fixture(false);
        connect_lb(&fx);
        enable(&fx.db, true, false);
        fx.core.enqueue_listen(&track(1));
        fx.core.enqueue_listen(&track(2));
        fx.server.push(400, "{}"); // lote completo
        fx.server.push(200, "{}"); // pista 1 bien
        fx.server.push(400, "{}"); // pista 2 mala
        let report = block(fx.core.flush(ScrobbleService::Listenbrainz));
        assert_eq!(report.sent, 1);
        assert_eq!(report.dropped, 1);
        assert!(!report.retry);
        assert_eq!(fx.core.pending(ScrobbleService::Listenbrainz), 0);
    }

    #[test]
    fn rejected_token_reports_auth_error_and_keeps_the_queue() {
        let fx = fixture(false);
        connect_lb(&fx);
        enable(&fx.db, true, false);
        fx.core.enqueue_listen(&track(1));
        fx.server.push(401, "{}");
        let report = block(fx.core.flush(ScrobbleService::Listenbrainz));
        assert!(report.retry);
        assert!(report.error.unwrap().contains("vuelve a conectar"));
        assert_eq!(fx.core.pending(ScrobbleService::Listenbrainz), 1);
    }

    #[test]
    fn offline_keeps_everything_queued() {
        let fx = fixture(false);
        connect_lb(&fx);
        enable(&fx.db, true, false);
        fx.core.enqueue_listen(&track(1));
        // Puerto cerrado: simula no tener conexión.
        let dead = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://127.0.0.1:{}", l.local_addr().unwrap().port())
        };
        let offline = ScrobbleCore::new(
            Arc::clone(&fx.db),
            Arc::clone(&fx.store) as Arc<dyn SecretStore>,
            Endpoints {
                listenbrainz_base: dead,
                ..Endpoints::default()
            },
            None,
            Box::new(|_| {}),
        );
        let report = block(offline.flush(ScrobbleService::Listenbrainz));
        assert!(report.retry);
        assert_eq!(offline.pending(ScrobbleService::Listenbrainz), 1);
    }

    #[test]
    fn lastfm_full_flow_auth_session_scrobble_and_revoked_session() {
        let fx = fixture(true);
        enable(&fx.db, false, true);

        // 1. begin_auth -> auth.getToken firmado -> URL de autorización.
        fx.server.push(200, r#"{"token":"TOK1"}"#);
        let start = block(fx.core.begin_auth(ScrobbleService::Lastfm)).unwrap();
        let url = start.auth_url.unwrap();
        assert!(url.starts_with(&format!("{}/auth/", fx.server.base)));
        assert!(url.contains("api_key=abc123") && url.contains("token=TOK1"));
        let req = fx.server.requests()[0].clone();
        assert_eq!(req.path, "/2.0/");
        let params = form_params(&req.body);
        assert_eq!(
            get_param(&params, "method").as_deref(),
            Some("auth.getToken")
        );
        assert_signed(&params);

        // 2. connect -> auth.getSession con el token pendiente; la sesión va al almacén seguro.
        fx.server
            .push(200, r#"{"session":{"name":"maucx","key":"SESSION1"}}"#);
        let status = block(fx.core.connect(ScrobbleService::Lastfm, None)).unwrap();
        assert!(status.connected && status.enabled);
        assert_eq!(status.username.as_deref(), Some("maucx"));
        let params = form_params(&fx.server.requests()[1].body);
        assert_eq!(get_param(&params, "token").as_deref(), Some("TOK1"));
        assert_signed(&params);
        assert_eq!(
            load_credential(fx.store.as_ref(), ACCOUNT_LASTFM)
                .unwrap()
                .unwrap()
                .secret,
            "SESSION1"
        );

        // 3. now playing + scrobble firmados con la sesión.
        block(fx.core.now_playing(&track(1)));
        let params = form_params(&fx.server.requests()[2].body);
        assert_eq!(
            get_param(&params, "method").as_deref(),
            Some("track.updateNowPlaying")
        );
        assert_eq!(get_param(&params, "sk").as_deref(), Some("SESSION1"));
        assert_signed(&params);

        fx.core.enqueue_listen(&track(1));
        fx.core.enqueue_listen(&track(2));
        fx.server
            .push(200, r#"{"scrobbles":{"@attr":{"accepted":2,"ignored":0}}}"#);
        let report = block(fx.core.flush(ScrobbleService::Lastfm));
        assert_eq!(report.sent, 2);
        let params = form_params(&fx.server.requests().last().unwrap().body);
        assert_eq!(
            get_param(&params, "method").as_deref(),
            Some("track.scrobble")
        );
        assert_eq!(
            get_param(&params, "artist[1]").as_deref(),
            Some("Artista 2")
        );
        assert_signed(&params);

        // 4. Sesión revocada (error 9): no se pierde nada y se pide reconectar.
        fx.core.enqueue_listen(&track(3));
        fx.server
            .push(403, r#"{"error":9,"message":"Invalid session key"}"#);
        let report = block(fx.core.flush(ScrobbleService::Lastfm));
        assert!(report.retry);
        assert!(report.error.unwrap().contains("vuelve a conectar"));
        assert_eq!(fx.core.pending(ScrobbleService::Lastfm), 1);

        // 5. Desconectar borra la credencial y conserva la cola.
        let status = fx.core.disconnect(ScrobbleService::Lastfm).unwrap();
        assert!(!status.connected);
        assert!(fx.store.get(ACCOUNT_LASTFM).unwrap().is_none());
        assert_eq!(status.pending, 1);
    }

    #[test]
    fn secret_store_failure_is_an_auth_error_not_a_panic() {
        let fx = fixture(false);
        fx.store.set_failing(true);
        fx.server.push(200, r#"{"valid":true,"user_name":"u"}"#);
        let err = block(
            fx.core
                .connect(ScrobbleService::Listenbrainz, Some("tok".into())),
        )
        .unwrap_err();
        assert_eq!(err.code(), crate::error::ErrorCode::AuthError);
        let status = fx.core.status(ScrobbleService::Listenbrainz);
        assert!(!status.connected);
        assert!(status.last_error.unwrap().contains("almacén"));
    }

    #[test]
    fn track_from_parts_requires_artist_and_title() {
        let mut parts = TrackParts {
            path: "C:\\Música\\Mi canción.flac",
            title: None,
            artist: Some("  "),
            album_artist: Some("Banda"),
            album: Some(""),
            duration_ms: Some(215_400),
        };
        let t = ScrobbleTrack::from_parts(&parts, Some(5)).unwrap();
        assert_eq!(t.title, "Mi canción");
        assert_eq!(t.artist, "Banda");
        assert_eq!(t.album, None);
        assert_eq!(t.duration_s, Some(215));
        assert_eq!(t.listened_at, Some(5));
        parts.album_artist = None;
        assert!(ScrobbleTrack::from_parts(&parts, Some(5)).is_none());
    }

    #[test]
    fn queue_payload_serialization_is_camel_case_without_secrets() {
        let json = serde_json::to_value(track(1)).unwrap();
        assert_eq!(json["durationS"], 200);
        assert_eq!(json["listenedAt"], 1_700_000_001);
        let back: ScrobbleTrack = serde_json::from_value(json).unwrap();
        assert_eq!(back, track(1));
    }
}
