//! Integraciones de la Fase 7 (WP48): atajos globales, scrobbling (ListenBrainz y Last.fm) y
//! Discord Rich Presence.
//!
//! Reglas de diseño:
//! * **Todo desactivado por defecto**: con `Settings` por defecto no hay ninguna petición de red
//!   ni conexión con Discord, y no se registra ningún atajo.
//! * Los *hooks* de [`crate::hooks`] solo **encolan** un mensaje y vuelven: el trabajo (lectura de
//!   SQLite, red, IPC) ocurre en los hilos `cx-scrobble` y `cx-integrations`, nunca en el hilo de
//!   audio, ni en `cx-audio`, ni en el hilo de eventos de `process_audio_events`.
//! * Las credenciales de usuario solo viven en `keyring` ([`secrets`]).

pub mod discord;
pub mod scrobble;
pub mod secrets;
pub mod shortcuts;
pub mod subsonic;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use tauri::Manager;

use crate::db::repo_tracks;
use crate::events;
use crate::state::{AppState, ShortcutBinding, ShortcutStatus};

use discord::{
    client_id_from_build, desired_presence, DiscordIpcSink, PlaybackSnapshot, PresenceController,
    TrackMeta,
};
use scrobble::{
    lastfm_app_from_build, Endpoints, RetrySchedule, ScrobbleCore, ScrobbleTrack, SERVICES,
};
use secrets::KeyringStore;

/// Cadencia del hilo de scrobbling cuando no llegan mensajes (reintentos de la cola).
const SCROBBLE_TICK: Duration = Duration::from_secs(10);
/// Cadencia del hilo de integraciones (ajustes de atajos y estado para Discord).
const INTEGRATIONS_TICK: Duration = Duration::from_secs(2);

enum Job {
    NowPlaying(i64),
    Listen { track_id: i64, played_at: i64 },
}

/// Estado gestionado por Tauri con el acceso a las integraciones.
pub struct Integrations {
    pub scrobble: Arc<ScrobbleCore>,
    jobs: Sender<Job>,
    wake: Sender<()>,
    /// Últimos atajos aplicados (activado + combinaciones) y su estado.
    applied_shortcuts: Mutex<Option<(bool, Vec<ShortcutBinding>)>>,
    shortcut_statuses: Mutex<Vec<ShortcutStatus>>,
}

impl Integrations {
    /// Registra los atajos según `Settings` (solo si cambiaron o si `force`) y devuelve su estado.
    ///
    /// No debe llamarse desde el hilo principal mientras otro hilo la espera: el registro pide
    /// al hilo principal que ejecute el trabajo. Por eso el comando asociado es `async`.
    pub fn sync_shortcuts<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
        force: bool,
    ) -> Vec<ShortcutStatus> {
        let settings = app
            .state::<AppState>()
            .db
            .read(repo_tracks::get_settings)
            .unwrap_or_default();
        self.sync_shortcuts_with(
            app,
            settings.global_shortcuts_enabled,
            &settings.global_shortcuts,
            force,
        )
    }

    fn sync_shortcuts_with<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
        enabled: bool,
        bindings: &[ShortcutBinding],
        force: bool,
    ) -> Vec<ShortcutStatus> {
        let Ok(mut applied) = self.applied_shortcuts.lock() else {
            return Vec::new();
        };
        let desired = (enabled, bindings.to_vec());
        let cached = || {
            self.shortcut_statuses
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default()
        };
        if !force {
            if applied.as_ref() == Some(&desired) {
                return cached();
            }
            if applied.is_none() && !enabled {
                // Primer arranque con los atajos desactivados: no hay nada que dar de baja y
                // no se toca el plugin.
                let disabled = shortcuts::disabled_statuses(bindings);
                *applied = Some(desired);
                if let Ok(mut cache) = self.shortcut_statuses.lock() {
                    cache.clone_from(&disabled);
                }
                return disabled;
            }
        }
        let statuses = shortcuts::apply(app, enabled, bindings);
        *applied = Some(desired);
        if let Ok(mut cache) = self.shortcut_statuses.lock() {
            cache.clone_from(&statuses);
        }
        statuses
    }
}

/// Crea el estado de integraciones, lo registra en Tauri y arranca los hilos de trabajo.
///
/// Debe llamarse **después** de `app.manage(AppState)`. No hace ninguna petición ni registra
/// atajos por sí mismo: los hilos solo actúan si los ajustes lo piden.
pub fn init<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let db = Arc::clone(&app.state::<AppState>().db);
    let emit_app = app.clone();
    let core = Arc::new(ScrobbleCore::new(
        db,
        Arc::new(KeyringStore),
        Endpoints::default(),
        lastfm_app_from_build(),
        Box::new(move |status| {
            let _ = events::emit_scrobble_status(&emit_app, status);
        }),
    ));
    let (jobs_tx, jobs_rx) = crossbeam_channel::unbounded();
    let (wake_tx, wake_rx) = crossbeam_channel::unbounded();
    app.manage(Integrations {
        scrobble: Arc::clone(&core),
        jobs: jobs_tx,
        wake: wake_tx,
        applied_shortcuts: Mutex::new(None),
        shortcut_statuses: Mutex::new(Vec::new()),
    });

    let scrobble_app = app.clone();
    let _ = std::thread::Builder::new()
        .name("cx-scrobble".into())
        .spawn(move || scrobble_loop(&scrobble_app, &core, &jobs_rx));

    let integrations_app = app.clone();
    let _ = std::thread::Builder::new()
        .name("cx-integrations".into())
        .spawn(move || integrations_loop(&integrations_app, &wake_rx));
}

/// Hook de "ahora suena": solo encola y vuelve (sin SQLite ni red).
pub fn notify_now_playing<R: tauri::Runtime>(app: &tauri::AppHandle<R>, track_id: i64) {
    if let Some(integrations) = app.try_state::<Integrations>() {
        let _ = integrations.jobs.send(Job::NowPlaying(track_id));
        let _ = integrations.wake.send(());
    }
}

/// Hook de escucha contada: solo encola y vuelve (sin SQLite ni red).
pub fn notify_listen_counted<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    track_id: i64,
    played_at: i64,
) {
    if let Some(integrations) = app.try_state::<Integrations>() {
        let _ = integrations.jobs.send(Job::Listen {
            track_id,
            played_at,
        });
    }
}

fn load_scrobble_track<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    track_id: i64,
    listened_at: Option<i64>,
) -> Option<ScrobbleTrack> {
    let detail = app
        .state::<AppState>()
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, track_id))
        .ok()?;
    ScrobbleTrack::from_detail(&detail, listened_at)
}

/// Hilo `cx-scrobble`: "ahora suena", encolado de escuchas y vaciado de la cola con reintentos.
fn scrobble_loop<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    core: &ScrobbleCore,
    jobs: &Receiver<Job>,
) {
    let mut schedules = [RetrySchedule::default(), RetrySchedule::default()];
    let mut timeout = SCROBBLE_TICK;
    loop {
        match jobs.recv_timeout(timeout) {
            Ok(Job::NowPlaying(track_id)) => {
                if core.any_enabled() {
                    if let Some(track) = load_scrobble_track(app, track_id, None) {
                        tauri::async_runtime::block_on(core.now_playing(&track));
                    }
                }
            }
            Ok(Job::Listen {
                track_id,
                played_at,
            }) => {
                if core.any_enabled() {
                    if let Some(track) = load_scrobble_track(app, track_id, Some(played_at)) {
                        core.enqueue_listen(&track);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        timeout = SCROBBLE_TICK;
        if !core.any_enabled() {
            continue;
        }
        let now = Instant::now();
        for (i, service) in SERVICES.iter().enumerate() {
            if !schedules[i].due(now) || core.pending(*service) == 0 || !core.is_active(*service) {
                continue;
            }
            let report = tauri::async_runtime::block_on(core.flush(*service));
            if report.retry {
                schedules[i].on_failure(Instant::now());
            } else {
                schedules[i].on_success();
                // Quedan más de un lote: sigue enseguida.
                if report.sent > 0 && core.pending(*service) > 0 {
                    timeout = Duration::from_millis(250);
                }
            }
        }
    }
}

fn label_for_platform(platform: &str) -> String {
    match platform.trim().to_ascii_lowercase().as_str() {
        "youtube" => "Escuchar en YouTube".to_string(),
        "spotify" => "Escuchar en Spotify".to_string(),
        "soundcloud" => "Escuchar en SoundCloud".to_string(),
        "bandcamp" => "Escuchar en Bandcamp".to_string(),
        "apple-music" | "apple_music" | "applemusic" | "apple" => {
            "Escuchar en Apple Music".to_string()
        }
        _ => "Abrir enlace".to_string(),
    }
}

/// Instantánea del reproductor para Discord (soporta local y Explorar Online; sin tocar SQLite salvo al cambiar de pista).
fn playback_snapshot<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    cache: &mut Option<TrackMeta>,
) -> PlaybackSnapshot {
    let state = app.state::<AppState>();
    let playing = state
        .status
        .lock()
        .map(|s| *s == crate::state::PlayerStatus::Playing)
        .unwrap_or(false);
    let track_id = state.current_track_id.lock().ok().and_then(|id| *id);
    let duration_ms = state.duration_ms.lock().ok().and_then(|d| *d);
    let position_ms = state.last_position_ms.lock().map(|p| *p).unwrap_or(0);

    let track = if let Some(id) = track_id {
        if cache.as_ref().map(|t| t.track_id) != Some(id) {
            *cache = state
                .db
                .read(|conn| repo_tracks::get_track_detail(conn, id))
                .ok()
                .map(|d| {
                    let link = d
                        .links
                        .iter()
                        .find(|l| l.url.starts_with("https://") || l.url.starts_with("http://"));
                    TrackMeta {
                        track_id: id,
                        title: d
                            .title
                            .clone()
                            .filter(|t| !t.trim().is_empty())
                            .unwrap_or_else(|| {
                                std::path::Path::new(&d.path)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("Pista sin título")
                                    .to_string()
                            }),
                        artist: d.artist.or(d.album_artist).unwrap_or_default(),
                        album: d.album,
                        cover_url: None,
                        external_url: link.map(|l| l.url.clone()),
                        external_label: link.map(|l| label_for_platform(&l.platform)),
                    }
                });
        }
        cache.clone()
    } else if let Some(online) = crate::online::resolver::active_online_metadata() {
        let yt_url = format!("https://music.youtube.com/watch?v={}", online.video_id);
        Some(TrackMeta {
            track_id: -1,
            title: online.title,
            artist: online.artist,
            album: online.album,
            cover_url: online.thumbnail_url,
            external_url: Some(yt_url),
            external_label: Some("Escuchar en YouTube".to_string()),
        })
    } else {
        None
    };
    PlaybackSnapshot {
        playing,
        track,
        duration_ms,
        position_ms,
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

/// Hilo `cx-integrations`: aplica los atajos al cambiar los ajustes y sincroniza Discord.
fn integrations_loop<R: tauri::Runtime>(app: &tauri::AppHandle<R>, wake: &Receiver<()>) {
    let mut presence =
        client_id_from_build().map(|id| PresenceController::new(DiscordIpcSink::new(id)));
    let mut track_cache: Option<TrackMeta> = None;
    while let Ok(()) | Err(RecvTimeoutError::Timeout) = wake.recv_timeout(INTEGRATIONS_TICK) {
        while wake.try_recv().is_ok() {}

        let settings = app
            .state::<AppState>()
            .db
            .read(repo_tracks::get_settings)
            .unwrap_or_default();

        if let Some(integrations) = app.try_state::<Integrations>() {
            integrations.sync_shortcuts_with(
                app,
                settings.global_shortcuts_enabled,
                &settings.global_shortcuts,
                false,
            );
        }

        if let Some(controller) = presence.as_mut() {
            let desired = if settings.discord_rpc {
                desired_presence(&playback_snapshot(app, &mut track_cache), unix_now())
            } else {
                None
            };
            controller.update(settings.discord_rpc, desired, Instant::now());
        }
    }
    if let Some(controller) = presence.as_mut() {
        controller.shutdown();
    }
}
