//! Discord Rich Presence (WP48, `docs/contracts/ipc.md` §2.13).
//!
//! * Desactivado por defecto: con `Settings.discordRpc = false`, o sin `CX_DISCORD_CLIENT_ID`
//!   en compilación, **nunca** se abre la conexión IPC con Discord.
//! * Muestra título, artista y el tiempo restante de la pista; se limpia al pausar o detener.
//! * Si Discord no está abierto, reintenta cada pocos segundos **sin mostrar errores**.
//! * Todo el trabajo ocurre en el hilo `cx-integrations` (ver `super`), nunca en el de audio.
//!
//! La lógica vive en [`PresenceController`], genérico sobre [`PresenceSink`], para poder
//! probarla sin Discord.

use std::time::{Duration, Instant};

use discord_rich_presence::activity::{
    Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps,
};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

/// Clave del recurso artístico subido en Discord Developer Portal (512×512 o 1024×1024).
pub const DEFAULT_ASSET_KEY: &str = "cx_logo";
/// URL pública de descarga/información de CX Player para el botón secundario.
pub const CX_PLAYER_URL: &str = "https://github.com/TheMauCX/CX-Player-Music/releases/latest";

/// Espera entre intentos de conexión cuando Discord no está disponible.
pub const RETRY_INTERVAL: Duration = Duration::from_secs(15);
/// Diferencia mínima (segundos) del instante de fin para considerar que hubo un salto (*seek*).
const SEEK_TOLERANCE_S: i64 = 3;
/// Longitud máxima de los textos que acepta Discord.
const MAX_TEXT_CHARS: usize = 128;

/// `client id` de la aplicación de Discord inyectado en compilación (`CX_DISCORD_CLIENT_ID`).
pub fn client_id_from_build() -> Option<String> {
    option_env!("CX_DISCORD_CLIENT_ID")
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// Datos de la actividad mostrada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presence {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Segundos Unix de inicio y fin (Discord dibuja la barra de progreso real).
    pub start_ts: Option<i64>,
    pub end_ts: Option<i64>,
    /// URL pública `https://...` de portada (pistas online); si es `None` usa `cx_logo`.
    pub cover_url: Option<String>,
    /// Enlace clicable principal (ej. YouTube / Spotify) y etiqueta del botón.
    pub external_url: Option<String>,
    pub external_label: Option<String>,
}

impl Presence {
    /// `true` si cambió la pista, metadatos clave o el instante de fin se movió más que la tolerancia.
    pub fn differs_materially(&self, other: &Self) -> bool {
        if self.title != other.title
            || self.artist != other.artist
            || self.album != other.album
            || self.cover_url != other.cover_url
            || self.external_url != other.external_url
        {
            return true;
        }
        match (self.end_ts, other.end_ts) {
            (Some(a), Some(b)) => (a - b).abs() > SEEK_TOLERANCE_S,
            (None, None) => false,
            _ => true,
        }
    }
}

/// Metadatos mínimos de la pista que suena (local u online).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackMeta {
    pub track_id: i64,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub cover_url: Option<String>,
    pub external_url: Option<String>,
    pub external_label: Option<String>,
}

/// Instantánea del reproductor que lee el hilo de integraciones.
#[derive(Debug, Clone)]
pub struct PlaybackSnapshot {
    pub playing: bool,
    pub track: Option<TrackMeta>,
    pub duration_ms: Option<i64>,
    pub position_ms: u64,
}

/// Textos de Discord: entre 2 y 128 caracteres.
pub fn clamp_text(text: &str) -> String {
    let mut out: String = text.trim().chars().take(MAX_TEXT_CHARS).collect();
    while out.chars().count() < 2 {
        out.push('\u{00a0}');
    }
    out
}

fn sanitize_https_url(raw: Option<&str>) -> Option<String> {
    let url = raw?.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        Some(url.to_string())
    } else {
        None
    }
}

/// Actividad deseada para la instantánea (solo mientras suena una pista).
pub fn desired_presence(snapshot: &PlaybackSnapshot, now_s: i64) -> Option<Presence> {
    if !snapshot.playing {
        return None;
    }
    let track = snapshot.track.as_ref()?;
    let position_s = i64::try_from(snapshot.position_ms / 1000).unwrap_or(0);
    let start_ts = Some(now_s.saturating_sub(position_s));
    let end_ts = snapshot.duration_ms.and_then(|duration| {
        let position = i64::try_from(snapshot.position_ms).unwrap_or(i64::MAX);
        (duration > position).then(|| now_s + (duration - position) / 1000)
    });
    let artist = if track.artist.trim().is_empty() {
        "Sin artista"
    } else {
        track.artist.as_str()
    };
    let album = track
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(clamp_text);
    let cover_url = sanitize_https_url(track.cover_url.as_deref());
    let external_url = sanitize_https_url(track.external_url.as_deref());
    let external_label = external_url.as_ref().map(|_| {
        let lbl = track
            .external_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Abrir enlace");
        lbl.chars().take(32).collect()
    });
    Some(Presence {
        title: clamp_text(&track.title),
        artist: clamp_text(artist),
        album,
        start_ts,
        end_ts,
        cover_url,
        external_url,
        external_label,
    })
}

/// Conexión con Discord (sustituible en tests).
pub trait PresenceSink {
    fn connect(&mut self) -> Result<(), String>;
    fn set_activity(&mut self, presence: &Presence) -> Result<(), String>;
    fn clear_activity(&mut self) -> Result<(), String>;
    fn close(&mut self);
}

/// Controlador que decide cuándo conectar, mostrar o limpiar la actividad.
pub struct PresenceController<S: PresenceSink> {
    sink: S,
    connected: bool,
    shown: Option<Presence>,
    next_connect: Option<Instant>,
}

impl<S: PresenceSink> PresenceController<S> {
    pub fn new(sink: S) -> Self {
        Self {
            sink,
            connected: false,
            shown: None,
            next_connect: None,
        }
    }

    pub fn sink(&self) -> &S {
        &self.sink
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Sincroniza Discord con `desired`. Los fallos nunca se propagan: se reintenta más tarde.
    pub fn update(&mut self, enabled: bool, desired: Option<Presence>, now: Instant) {
        if !enabled {
            self.shutdown();
            return;
        }
        match desired {
            None => {
                if self.shown.take().is_some()
                    && self.connected
                    && self.sink.clear_activity().is_err()
                {
                    self.drop_connection(now);
                }
            }
            Some(presence) => {
                let unchanged = self
                    .shown
                    .as_ref()
                    .is_some_and(|shown| !shown.differs_materially(&presence));
                if unchanged {
                    return;
                }
                if !self.ensure_connected(now) {
                    return;
                }
                match self.sink.set_activity(&presence) {
                    Ok(()) => self.shown = Some(presence),
                    Err(_) => self.drop_connection(now),
                }
            }
        }
    }

    /// Limpia la actividad y cierra la conexión (ajuste desactivado o cierre de la aplicación).
    pub fn shutdown(&mut self) {
        if self.connected {
            let _ = self.sink.clear_activity();
            self.sink.close();
            self.connected = false;
        }
        self.shown = None;
        self.next_connect = None;
    }

    fn ensure_connected(&mut self, now: Instant) -> bool {
        if self.connected {
            return true;
        }
        if self.next_connect.is_some_and(|t| now < t) {
            return false;
        }
        match self.sink.connect() {
            Ok(()) => {
                self.connected = true;
                self.next_connect = None;
                true
            }
            Err(_) => {
                self.next_connect = Some(now + RETRY_INTERVAL);
                false
            }
        }
    }

    fn drop_connection(&mut self, now: Instant) {
        self.sink.close();
        self.connected = false;
        self.shown = None;
        self.next_connect = Some(now + RETRY_INTERVAL);
    }
}

/// Implementación real sobre el IPC de Discord (`discord-rich-presence`, MIT).
pub struct DiscordIpcSink {
    client_id: String,
    client: Option<DiscordIpcClient>,
}

impl DiscordIpcSink {
    pub fn new(client_id: String) -> Self {
        Self {
            client_id,
            client: None,
        }
    }
}

impl PresenceSink for DiscordIpcSink {
    fn connect(&mut self) -> Result<(), String> {
        let mut client = DiscordIpcClient::new(&self.client_id);
        client.connect().map_err(|e| e.to_string())?;
        self.client = Some(client);
        Ok(())
    }

    fn set_activity(&mut self, presence: &Presence) -> Result<(), String> {
        let client = self.client.as_mut().ok_or("sin conexión")?;
        let mut activity = Activity::new()
            .activity_type(ActivityType::Listening)
            .status_display_type(StatusDisplayType::Details)
            .details(presence.title.as_str())
            .state(presence.artist.as_str());

        if let Some(url) = presence.external_url.as_deref() {
            activity = activity.details_url(url);
        }

        if presence.start_ts.is_some() || presence.end_ts.is_some() {
            let mut ts = Timestamps::new();
            if let Some(start) = presence.start_ts {
                ts = ts.start(start);
            }
            if let Some(end) = presence.end_ts {
                ts = ts.end(end);
            }
            activity = activity.timestamps(ts);
        }

        let large_text = presence.album.as_deref().unwrap_or("CX Player");
        let assets = if let Some(cover) = presence.cover_url.as_deref() {
            let mut a = Assets::new()
                .large_image(cover)
                .large_text(large_text)
                .small_image(DEFAULT_ASSET_KEY)
                .small_text("CX Player");
            if let Some(url) = presence.external_url.as_deref() {
                a = a.large_url(url);
            }
            a
        } else {
            Assets::new()
                .large_image(DEFAULT_ASSET_KEY)
                .large_text(large_text)
        };
        activity = activity.assets(assets);

        let mut buttons = Vec::with_capacity(2);
        if let (Some(url), Some(label)) = (
            presence.external_url.as_deref(),
            presence.external_label.as_deref(),
        ) {
            buttons.push(Button::new(label, url));
        }
        buttons.push(Button::new("CX Player", CX_PLAYER_URL));
        activity = activity.buttons(buttons);

        client.set_activity(activity).map_err(|e| e.to_string())
    }

    fn clear_activity(&mut self) -> Result<(), String> {
        let client = self.client.as_mut().ok_or("sin conexión")?;
        client.clear_activity().map_err(|e| e.to_string())
    }

    fn close(&mut self) {
        if let Some(mut client) = self.client.take() {
            let _ = client.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeSink {
        connect_calls: usize,
        sets: Vec<Presence>,
        clears: usize,
        closes: usize,
        fail_connect: bool,
        fail_set: bool,
    }

    impl PresenceSink for FakeSink {
        fn connect(&mut self) -> Result<(), String> {
            self.connect_calls += 1;
            if self.fail_connect {
                Err("Discord cerrado".into())
            } else {
                Ok(())
            }
        }
        fn set_activity(&mut self, presence: &Presence) -> Result<(), String> {
            if self.fail_set {
                return Err("pipe roto".into());
            }
            self.sets.push(presence.clone());
            Ok(())
        }
        fn clear_activity(&mut self) -> Result<(), String> {
            self.clears += 1;
            Ok(())
        }
        fn close(&mut self) {
            self.closes += 1;
        }
    }

    fn presence(title: &str, end: Option<i64>) -> Presence {
        Presence {
            title: title.to_string(),
            artist: "MauCX".to_string(),
            album: Some("CX's Originals".to_string()),
            start_ts: Some(1_000),
            end_ts: end,
            cover_url: None,
            external_url: None,
            external_label: None,
        }
    }

    #[test]
    fn disabled_never_connects() {
        let mut c = PresenceController::new(FakeSink::default());
        let now = Instant::now();
        c.update(false, Some(presence("A", Some(100))), now);
        c.update(false, None, now);
        assert_eq!(c.sink().connect_calls, 0);
        assert!(c.sink().sets.is_empty());
        assert!(!c.is_connected());
    }

    #[test]
    fn shows_once_clears_on_pause_and_ignores_small_drift() {
        let mut c = PresenceController::new(FakeSink::default());
        let now = Instant::now();
        c.update(true, Some(presence("A", Some(1000))), now);
        c.update(true, Some(presence("A", Some(1001))), now);
        assert_eq!(c.sink().connect_calls, 1);
        assert_eq!(c.sink().sets.len(), 1);
        // Un salto de posición actualiza el tiempo restante.
        c.update(true, Some(presence("A", Some(1060))), now);
        assert_eq!(c.sink().sets.len(), 2);
        // Pausa/parada: se limpia una sola vez.
        c.update(true, None, now);
        c.update(true, None, now);
        assert_eq!(c.sink().clears, 1);
        // Al reanudar vuelve a mostrarse sin reconectar.
        c.update(true, Some(presence("A", Some(1060))), now);
        assert_eq!(c.sink().connect_calls, 1);
        assert_eq!(c.sink().sets.len(), 3);
        // Cambio de pista.
        c.update(true, Some(presence("B", Some(1200))), now);
        assert_eq!(c.sink().sets.len(), 4);
    }

    #[test]
    fn closed_discord_retries_silently_with_backoff() {
        let sink = FakeSink {
            fail_connect: true,
            ..Default::default()
        };
        let mut c = PresenceController::new(sink);
        let t0 = Instant::now();
        c.update(true, Some(presence("A", None)), t0);
        assert_eq!(c.sink().connect_calls, 1);
        // Dentro de la espera no se reintenta.
        c.update(true, Some(presence("A", None)), t0 + Duration::from_secs(5));
        assert_eq!(c.sink().connect_calls, 1);
        // Pasada la espera reintenta; si Discord ya está abierto, muestra la actividad.
        let later = t0 + RETRY_INTERVAL + Duration::from_secs(1);
        c.update(true, Some(presence("A", None)), later);
        assert_eq!(c.sink().connect_calls, 2);
        assert!(c.sink().sets.is_empty());
    }

    #[test]
    fn write_failure_drops_connection_and_reconnects_later() {
        let sink = FakeSink {
            fail_set: true,
            ..Default::default()
        };
        let mut c = PresenceController::new(sink);
        let t0 = Instant::now();
        c.update(true, Some(presence("A", None)), t0);
        assert!(!c.is_connected());
        assert_eq!(c.sink().closes, 1);
    }

    #[test]
    fn disabling_clears_and_closes() {
        let mut c = PresenceController::new(FakeSink::default());
        let now = Instant::now();
        c.update(true, Some(presence("A", None)), now);
        c.update(false, Some(presence("A", None)), now);
        assert_eq!(c.sink().clears, 1);
        assert_eq!(c.sink().closes, 1);
        assert!(!c.is_connected());
    }

    #[test]
    fn desired_presence_computes_remaining_time_and_text_limits() {
        let snap = PlaybackSnapshot {
            playing: true,
            track: Some(TrackMeta {
                track_id: 1,
                title: "x".repeat(300),
                artist: String::new(),
                album: Some("Album Test".to_string()),
                cover_url: Some("https://i.ytimg.com/vi/abc/hq720.jpg".to_string()),
                external_url: Some("https://music.youtube.com/watch?v=abc".to_string()),
                external_label: Some("Escuchar en YouTube".to_string()),
            }),
            duration_ms: Some(200_000),
            position_ms: 50_000,
        };
        let p = desired_presence(&snap, 1_000).unwrap();
        assert_eq!(p.start_ts, Some(950));
        assert_eq!(p.end_ts, Some(1_150));
        assert_eq!(p.title.chars().count(), MAX_TEXT_CHARS);
        assert_eq!(p.artist, "Sin artista");
        assert_eq!(p.album.as_deref(), Some("Album Test"));
        assert_eq!(
            p.cover_url.as_deref(),
            Some("https://i.ytimg.com/vi/abc/hq720.jpg")
        );
        assert_eq!(
            p.external_url.as_deref(),
            Some("https://music.youtube.com/watch?v=abc")
        );
        assert_eq!(p.external_label.as_deref(), Some("Escuchar en YouTube"));

        let paused = PlaybackSnapshot {
            playing: false,
            ..snap.clone()
        };
        assert!(desired_presence(&paused, 1_000).is_none());

        let no_duration = PlaybackSnapshot {
            duration_ms: None,
            ..snap
        };
        assert_eq!(desired_presence(&no_duration, 1_000).unwrap().end_ts, None);
    }

    #[test]
    fn clamp_text_pads_short_values() {
        assert_eq!(clamp_text("a").chars().count(), 2);
        assert_eq!(clamp_text("").chars().count(), 2);
        assert_eq!(clamp_text("  ab  "), "ab");
    }
}
