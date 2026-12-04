//! Servidor Subsonic integrado de solo lectura (WP49, `docs/contracts/ipc.md` §2.13).
//!
//! Reglas de diseño (seguridad primero):
//! * **Apagado por defecto**: con `Settings` por defecto no se abre ningún puerto ni se lee el
//!   almacén de credenciales.
//! * Escucha en `127.0.0.1`; solo con `bindLan` en `0.0.0.0`.
//! * Autenticación obligatoria salvo en `ping` (token MD5 + *salt*). La contraseña vive solo en
//!   `keyring` ([`super::secrets`], cuenta [`ACCOUNT_SUBSONIC`]); sin ella el servidor no arranca.
//! * `stream`, `getCoverArt` y `getLyrics` solo sirven rutas que salen de la base de datos o de la
//!   caché de portadas a partir de un identificador; nunca rutas enviadas por el cliente.
//! * Límites: [`MAX_STREAMS`] *streams* simultáneos, [`WORKERS`] hilos de trabajo, cola de
//!   conexiones acotada, *timeouts* de lectura/escritura y tamaños máximos (ver [`http`]).
//! * Solo lectura: la única escritura es `scrobble` → `record_listen`.
//! * Todo el trabajo ocurre en hilos `cx-subsonic*`: nunca en el hilo de audio, ni en `cx-audio`,
//!   ni en el hilo de eventos.

mod api;
pub mod auth;
pub mod guard;
pub mod http;
pub mod response;

#[cfg(test)]
mod tests;

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::TrySendError;
use tauri::Manager;

use crate::db::{repo_tracks, Db};
use crate::error::{AppError, AppResult};
use crate::events;
use crate::state::{AppState, SubsonicServerConfig, SubsonicServerStatus};

use super::secrets::{KeyringStore, SecretStore};

/// Cuenta de `keyring` con la contraseña del servidor Subsonic (`ipc.md` §2.7).
pub const ACCOUNT_SUBSONIC: &str = "subsonic";
/// Máximo de *streams* de audio simultáneos.
pub const MAX_STREAMS: u32 = 4;
/// Hilos de trabajo (fijos) que atienden conexiones.
pub const WORKERS: usize = 8;
/// Conexiones aceptadas en espera de un hilo libre; con la cola llena se responde `503`.
const QUEUE_CAPACITY: usize = 32;
/// *Timeout* de lectura de cada operación de socket.
const READ_TIMEOUT: Duration = Duration::from_secs(10);
/// Espera máxima entre peticiones de una conexión persistente.
const IDLE_TIMEOUT: Duration = Duration::from_secs(5);
/// *Timeout* de escritura (cliente que no lee).
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// Peticiones máximas por conexión persistente.
const MAX_REQUESTS_PER_CONN: usize = 500;
/// Cadencia del bucle de aceptación (escucha no bloqueante para poder pararlo).
const ACCEPT_POLL: Duration = Duration::from_millis(50);
/// Vida de la instantánea en memoria de álbumes y artistas.
const LIBRARY_TTL: Duration = Duration::from_secs(15);

const MAX_USERNAME_CHARS: usize = 64;
const MAX_PASSWORD_CHARS: usize = 256;

/// Mensaje de estado cuando falta la contraseña.
pub const MISSING_PASSWORD: &str =
    "Define una contraseña para el servidor Subsonic antes de activarlo.";

pub type StatusSink = Box<dyn Fn(&SubsonicServerStatus) + Send + Sync>;

/// Estado compartido por los hilos de un servidor en marcha.
pub(crate) struct Shared {
    pub(crate) db: Arc<Db>,
    pub(crate) covers_dir: PathBuf,
    pub(crate) creds: auth::Credentials,
    pub(crate) shutdown: AtomicBool,
    active_streams: Arc<AtomicU32>,
    core: Weak<SubsonicCore>,
    pub(crate) library: Mutex<Option<(Instant, Arc<api::Library>)>>,
    /// Bloqueo por IP tras fallos de autenticación repetidos.
    pub(crate) guard: guard::AuthGuard,
}

/// Plaza de *stream* reservada; se libera (y se notifica el estado) al soltarla.
pub(crate) struct StreamSlot<'a> {
    shared: &'a Shared,
}

impl Drop for StreamSlot<'_> {
    fn drop(&mut self) {
        self.shared.active_streams.fetch_sub(1, Ordering::AcqRel);
        self.shared.notify();
    }
}

/// Reserva una plaza si hay menos de `max` en uso.
pub(crate) fn try_acquire(counter: &AtomicU32, max: u32) -> bool {
    let mut current = counter.load(Ordering::Acquire);
    while current < max {
        match counter.compare_exchange_weak(
            current,
            current + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return true,
            Err(actual) => current = actual,
        }
    }
    false
}

impl Shared {
    pub(crate) fn acquire_stream(&self) -> Option<StreamSlot<'_>> {
        if try_acquire(&self.active_streams, MAX_STREAMS) {
            self.notify();
            Some(StreamSlot { shared: self })
        } else {
            None
        }
    }

    fn notify(&self) {
        if let Some(core) = self.core.upgrade() {
            core.emit_status();
        }
    }

    pub(crate) fn is_shutdown(&self) -> bool {
        self.shutdown.load(Ordering::Acquire)
    }
}

struct Running {
    config: SubsonicServerConfig,
    local_addr: SocketAddr,
    shared: Arc<Shared>,
    accept: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Inner {
    running: Option<Running>,
    /// Puerto configurado (para el estado cuando el servidor está parado).
    port: u16,
    error: Option<String>,
}

/// Núcleo del servidor Subsonic (independiente de Tauri para poder probarlo).
pub struct SubsonicCore {
    db: Arc<Db>,
    covers_dir: PathBuf,
    secrets: Arc<dyn SecretStore>,
    sink: StatusSink,
    inner: Mutex<Inner>,
    /// Serializa arranques y paradas.
    apply_lock: Mutex<()>,
    active_streams: Arc<AtomicU32>,
    /// Parámetros del bloqueo por fuerza bruta (configurables en tests).
    guard_config: Mutex<guard::GuardConfig>,
}

/// IP de la interfaz de red local preferida (sin enviar ningún paquete: `connect` en UDP solo
/// elige la ruta). `None` si no hay red.
fn lan_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // 192.0.2.1 (TEST-NET-1, RFC 5737): solo se usa para resolver la ruta por defecto.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

impl SubsonicCore {
    pub fn new(
        db: Arc<Db>,
        covers_dir: PathBuf,
        secrets: Arc<dyn SecretStore>,
        sink: StatusSink,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            covers_dir,
            secrets,
            sink,
            inner: Mutex::new(Inner {
                port: SubsonicServerConfig::default().port,
                ..Inner::default()
            }),
            apply_lock: Mutex::new(()),
            active_streams: Arc::new(AtomicU32::new(0)),
            guard_config: Mutex::new(guard::GuardConfig::default()),
        })
    }

    /// Cambia los parámetros del bloqueo por fuerza bruta (se aplican al siguiente arranque).
    pub fn set_guard_config(&self, config: guard::GuardConfig) {
        if let Ok(mut c) = self.guard_config.lock() {
            *c = config;
        }
    }

    /// Estado actual del servidor.
    pub fn status(&self) -> SubsonicServerStatus {
        let active_streams = self.active_streams.load(Ordering::Acquire);
        let Ok(inner) = self.inner.lock() else {
            return SubsonicServerStatus {
                running: false,
                address: None,
                port: 0,
                active_streams,
                error: Some("Estado del servidor Subsonic no disponible".to_string()),
            };
        };
        match &inner.running {
            Some(r) => {
                let host = if r.local_addr.ip().is_unspecified() {
                    lan_ip().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
                } else {
                    r.local_addr.ip()
                };
                SubsonicServerStatus {
                    running: true,
                    address: Some(format!(
                        "http://{}",
                        SocketAddr::new(host, r.local_addr.port())
                    )),
                    port: r.local_addr.port(),
                    active_streams,
                    error: inner.error.clone(),
                }
            }
            None => SubsonicServerStatus {
                running: false,
                address: None,
                port: inner.port,
                active_streams,
                error: inner.error.clone(),
            },
        }
    }

    fn emit_status(&self) {
        (self.sink)(&self.status());
    }

    /// Dirección real de escucha (tests).
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.inner
            .lock()
            .ok()
            .and_then(|i| i.running.as_ref().map(|r| r.local_addr))
    }

    fn set_error(&self, port: u16, error: Option<String>) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.port = port;
            inner.error = error;
        }
    }

    /// Detiene el servidor si está en marcha (cierra el puerto en ≤ [`ACCEPT_POLL`]).
    fn stop_running(&self) {
        let running = self.inner.lock().ok().and_then(|mut i| i.running.take());
        if let Some(mut r) = running {
            r.shared.shutdown.store(true, Ordering::Release);
            if let Some(handle) = r.accept.take() {
                let _ = handle.join();
            }
        }
    }

    /// Detiene el servidor y notifica el estado.
    pub fn stop(&self) {
        let _guard = self.apply_lock.lock();
        self.stop_running();
        self.emit_status();
    }

    /// Arranca, reinicia o detiene el servidor según `config`.
    ///
    /// Con `force` reinicia aunque la configuración no haya cambiado (p. ej., nueva contraseña).
    pub fn apply(
        self: &Arc<Self>,
        config: &SubsonicServerConfig,
        force: bool,
    ) -> SubsonicServerStatus {
        let _guard = self.apply_lock.lock();
        if !config.enabled {
            self.stop_running();
            self.set_error(config.port, None);
            let status = self.status();
            (self.sink)(&status);
            return status;
        }
        let current = self
            .inner
            .lock()
            .ok()
            .and_then(|i| i.running.as_ref().map(|r| r.config.clone()));
        if !force && current.as_ref() == Some(config) {
            return self.status();
        }
        self.stop_running();

        let result = validate_config(config)
            .and_then(|()| self.load_credentials(config))
            .and_then(|creds| {
                let ip = if config.bind_lan {
                    IpAddr::V4(Ipv4Addr::UNSPECIFIED)
                } else {
                    IpAddr::V4(Ipv4Addr::LOCALHOST)
                };
                self.start_on(SocketAddr::new(ip, config.port), config.clone(), creds)
            });
        match result {
            Ok(()) => self.set_error(config.port, None),
            Err(e) => self.set_error(config.port, Some(e.to_string())),
        }
        let status = self.status();
        (self.sink)(&status);
        status
    }

    fn load_credentials(&self, config: &SubsonicServerConfig) -> AppResult<auth::Credentials> {
        match self.secrets.get(ACCOUNT_SUBSONIC)? {
            Some(password) if !password.is_empty() => Ok(auth::Credentials {
                username: config.username.trim().to_string(),
                password,
            }),
            _ => Err(AppError::Auth(MISSING_PASSWORD.to_string())),
        }
    }

    /// Guarda la configuración (y la contraseña, si llega) y aplica el resultado.
    ///
    /// `password`: `None` conserva la actual; `Some("")` la borra; otro valor la reemplaza.
    /// Activar sin contraseña guardada devuelve `AUTH_ERROR` sin persistir nada.
    pub fn configure(
        self: &Arc<Self>,
        mut config: SubsonicServerConfig,
        password: Option<String>,
    ) -> AppResult<SubsonicServerStatus> {
        config.username = config.username.trim().to_string();
        validate_config(&config)?;
        let password_changed = password.is_some();
        if let Some(password) = password {
            if password.is_empty() {
                self.secrets.delete(ACCOUNT_SUBSONIC)?;
            } else if password.chars().count() > MAX_PASSWORD_CHARS
                || password.chars().any(char::is_control)
            {
                return Err(AppError::InvalidInput(format!(
                    "La contraseña debe tener como máximo {MAX_PASSWORD_CHARS} caracteres y no \
                     contener caracteres de control."
                )));
            } else {
                self.secrets.set(ACCOUNT_SUBSONIC, &password)?;
            }
        }
        if config.enabled {
            let stored = self.secrets.get(ACCOUNT_SUBSONIC)?;
            if !matches!(stored, Some(p) if !p.is_empty()) {
                return Err(AppError::Auth(MISSING_PASSWORD.to_string()));
            }
        }
        self.db.write(|conn| {
            let mut settings = repo_tracks::get_settings(conn)?;
            settings.subsonic_server = config.clone();
            repo_tracks::set_settings(conn, &settings)
        })?;
        Ok(self.apply(&config, password_changed))
    }

    /// Abre el puerto y arranca el hilo de aceptación y los hilos de trabajo.
    pub(crate) fn start_on(
        self: &Arc<Self>,
        addr: SocketAddr,
        config: SubsonicServerConfig,
        creds: auth::Credentials,
    ) -> AppResult<()> {
        let listener = TcpListener::bind(addr).map_err(|e| {
            AppError::Io(format!(
                "No se pudo abrir el puerto {} del servidor Subsonic: {e}",
                addr.port()
            ))
        })?;
        listener
            .set_nonblocking(true)
            .map_err(|e| AppError::Io(e.to_string()))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| AppError::Io(e.to_string()))?;

        let shared = Arc::new(Shared {
            db: Arc::clone(&self.db),
            covers_dir: self.covers_dir.clone(),
            creds,
            shutdown: AtomicBool::new(false),
            active_streams: Arc::clone(&self.active_streams),
            core: Arc::downgrade(self),
            library: Mutex::new(None),
            guard: guard::AuthGuard::new(self.guard_config.lock().map(|c| *c).unwrap_or_default()),
        });

        let (tx, rx) = crossbeam_channel::bounded::<TcpStream>(QUEUE_CAPACITY);
        for i in 0..WORKERS {
            let rx = rx.clone();
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name(format!("cx-subsonic-w{i}"))
                .spawn(move || {
                    while let Ok(stream) = rx.recv() {
                        handle_connection(&shared, stream);
                    }
                })
                .map_err(|e| AppError::Internal(format!("No se pudo crear un hilo: {e}")))?;
        }

        let accept_shared = Arc::clone(&shared);
        let accept = std::thread::Builder::new()
            .name("cx-subsonic".into())
            .spawn(move || accept_loop(&listener, &accept_shared, &tx))
            .map_err(|e| AppError::Internal(format!("No se pudo crear un hilo: {e}")))?;

        if let Ok(mut inner) = self.inner.lock() {
            inner.running = Some(Running {
                config,
                local_addr,
                shared,
                accept: Some(accept),
            });
        }
        Ok(())
    }
}

impl Drop for SubsonicCore {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(r) = inner.running.take() {
                r.shared.shutdown.store(true, Ordering::Release);
            }
        }
    }
}

/// Valida puerto y usuario (`INVALID_INPUT`).
pub fn validate_config(config: &SubsonicServerConfig) -> AppResult<()> {
    if config.port < 1024 {
        return Err(AppError::InvalidInput(
            "El puerto del servidor Subsonic debe estar entre 1024 y 65535.".to_string(),
        ));
    }
    let user = config.username.trim();
    if user.is_empty()
        || user.chars().count() > MAX_USERNAME_CHARS
        || user.chars().any(char::is_control)
    {
        return Err(AppError::InvalidInput(format!(
            "El usuario del servidor Subsonic debe tener entre 1 y {MAX_USERNAME_CHARS} caracteres."
        )));
    }
    Ok(())
}

fn accept_loop(listener: &TcpListener, shared: &Shared, tx: &crossbeam_channel::Sender<TcpStream>) {
    while !shared.is_shutdown() {
        match listener.accept() {
            Ok((stream, _)) => {
                if stream.set_nonblocking(false).is_err() {
                    continue;
                }
                let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
                let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
                let _ = stream.set_nodelay(true);
                if let Err(TrySendError::Full(mut stream)) = tx.try_send(stream) {
                    // Todos los hilos ocupados y la cola llena: rechazo inmediato.
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                    let _ = http::write_full(
                        &mut stream,
                        503,
                        "text/plain; charset=utf-8",
                        b"Servidor ocupado",
                        false,
                        false,
                        &[("Retry-After", "2".to_string())],
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            Err(_) => std::thread::sleep(ACCEPT_POLL),
        }
    }
    // Al salir se suelta `tx`: los hilos de trabajo terminan al vaciar la cola.
}

fn handle_connection(shared: &Shared, stream: TcpStream) {
    let Ok(peer) = stream.peer_addr() else {
        return;
    };
    let mut conn = http::Conn::new(stream);
    for i in 0..MAX_REQUESTS_PER_CONN {
        if shared.is_shutdown() {
            break;
        }
        if i > 0 {
            let _ = conn.stream.set_read_timeout(Some(IDLE_TIMEOUT));
        }
        match conn.read_request() {
            http::ReadOutcome::Request(req) => {
                let _ = conn.stream.set_read_timeout(Some(READ_TIMEOUT));
                let keep = req.keep_alive && i + 1 < MAX_REQUESTS_PER_CONN;
                match api::dispatch(shared, &mut conn.stream, peer.ip(), &req, keep) {
                    Ok(true) => {}
                    Ok(false) | Err(_) => break,
                }
            }
            http::ReadOutcome::Closed => break,
            http::ReadOutcome::Bad(status) => {
                let _ = http::write_full(
                    &mut conn.stream,
                    status,
                    "text/plain; charset=utf-8",
                    http::reason(status).as_bytes(),
                    false,
                    false,
                    &[],
                );
                break;
            }
        }
    }
    let _ = conn.stream.flush();
    lingering_close(conn.stream);
}

/// Cierre ordenado: deja de escribir y descarta lo que el cliente aún envíe (acotado en tiempo y
/// bytes) para que la respuesta no se pierda por un *reset* al cerrar con datos sin leer.
fn lingering_close(mut stream: TcpStream) {
    use std::io::Read;
    const LINGER: Duration = Duration::from_millis(500);
    const MAX_DRAIN: usize = 256 * 1024;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(LINGER));
    let deadline = Instant::now() + LINGER;
    let mut drained = 0usize;
    let mut buf = [0u8; 8192];
    while drained < MAX_DRAIN && Instant::now() < deadline {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => drained += n,
        }
    }
}

// ---------------------------------------------------------------------------
// Integración con Tauri
// ---------------------------------------------------------------------------

/// Estado gestionado por Tauri con el servidor Subsonic.
pub struct SubsonicState(pub Arc<SubsonicCore>);

/// Crea el servidor (parado), lo registra en Tauri y aplica `Settings.subsonicServer` en un hilo
/// aparte. Con los ajustes por defecto no abre ningún puerto ni lee el almacén de credenciales.
///
/// Debe llamarse **después** de `app.manage(AppState)`.
pub fn init<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let state = app.state::<AppState>();
    let emit_app = app.clone();
    let core = SubsonicCore::new(
        Arc::clone(&state.db),
        state.cache_dir.clone(),
        Arc::new(KeyringStore),
        Box::new(move |status| {
            let _ = events::emit_subsonic_status(&emit_app, status);
        }),
    );
    app.manage(SubsonicState(core));
    apply_settings_async(app);
}

/// Aplica `Settings.subsonicServer` en un hilo aparte (no bloquea el hilo que llama).
pub fn apply_settings_async<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let Some(state) = app.try_state::<SubsonicState>() else {
        return;
    };
    let core = Arc::clone(&state.0);
    let db = Arc::clone(&app.state::<AppState>().db);
    let _ = std::thread::Builder::new()
        .name("cx-subsonic-apply".into())
        .spawn(move || {
            let config = db
                .read(repo_tracks::get_settings)
                .map(|s| s.subsonic_server)
                .unwrap_or_default();
            core.apply(&config, false);
        });
}
