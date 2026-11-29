//! Abstracción del backend de salida (`AudioBackend`) y controles compartidos lock-free.
//!
//! El backend vive SIEMPRE dentro del hilo de audio dedicado (no necesita ser `Send`),
//! lo que permite poseer `OutputStream`/`Sink` de `rodio` o, en el futuro, un stream de `cpal`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::error::AppResult;

use super::source::TapSink;

/// Duración de la rampa de volumen al pausar y reanudar.
pub const FADE_DURATION: Duration = Duration::from_millis(80);

/// Información básica de la pista recién cargada.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackInfo {
    pub duration: Option<Duration>,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Estado compartido entre el hilo de control y la fuente que corre en el callback de audio.
///
/// Solo usa atómicos: el callback de audio nunca bloquea ni aloca al actualizarlos.
#[derive(Debug)]
pub struct PlaybackControls {
    gain_target: AtomicU32,
    replay_gain_linear: AtomicU32,
    frames_played: AtomicU64,
    sample_rate: AtomicU32,
    finished: AtomicBool,
}

impl PlaybackControls {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            gain_target: AtomicU32::new(1.0_f32.to_bits()),
            replay_gain_linear: AtomicU32::new(1.0_f32.to_bits()),
            frames_played: AtomicU64::new(0),
            sample_rate: AtomicU32::new(0),
            finished: AtomicBool::new(false),
        })
    }

    /// Objetivo de ganancia de la rampa de fade (`0.0..=1.0`).
    pub fn set_gain_target(&self, gain: f32) {
        let gain = if gain.is_finite() {
            gain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.gain_target.store(gain.to_bits(), Ordering::Relaxed);
    }

    pub fn gain_target(&self) -> f32 {
        f32::from_bits(self.gain_target.load(Ordering::Relaxed))
    }

    /// Configura la ganancia lineal de ReplayGain a partir de `track_gain_db` y `preamp_db`.
    ///
    /// Si `enabled` es `true`, calcula `10^((track_gain_db.unwrap_or(0.0) + preamp_db) / 20.0)`
    /// acotado a `0.05..=4.0`; si es `false`, usa `1.0`.
    pub fn set_replay_gain_db(&self, enabled: bool, track_gain_db: Option<f32>, preamp_db: f32) {
        let linear = if enabled {
            let total_db = track_gain_db.unwrap_or(0.0) + preamp_db;
            if total_db.is_finite() {
                10.0_f32.powf(total_db / 20.0).clamp(0.05, 4.0)
            } else {
                1.0
            }
        } else {
            1.0
        };
        self.replay_gain_linear
            .store(linear.to_bits(), Ordering::Relaxed);
    }

    /// Factor de ganancia lineal activo para ReplayGain.
    pub fn replay_gain_linear(&self) -> f32 {
        f32::from_bits(self.replay_gain_linear.load(Ordering::Relaxed))
    }

    /// Posición de reproducción calculada a partir de los frames entregados al dispositivo.
    pub fn position(&self) -> Duration {
        let rate = self.sample_rate.load(Ordering::Relaxed);
        if rate == 0 {
            return Duration::ZERO;
        }
        let frames = self.frames_played.load(Ordering::Relaxed);
        Duration::from_secs_f64(frames as f64 / f64::from(rate))
    }

    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    pub(crate) fn set_sample_rate(&self, rate: u32) {
        self.sample_rate.store(rate, Ordering::Relaxed);
    }

    pub(crate) fn store_frames(&self, frames: u64) {
        self.frames_played.store(frames, Ordering::Relaxed);
    }

    pub(crate) fn set_finished(&self, finished: bool) {
        self.finished.store(finished, Ordering::Release);
    }
}

/// Backend de salida intercambiable (`rodio` hoy; `symphonia` + `cpal` en el futuro).
///
/// Todas las llamadas se hacen desde el hilo de audio dedicado.
pub trait AudioBackend {
    /// Decodifica `path`, descarta la pista anterior y empieza a reproducir la nueva.
    ///
    /// La fuente debe respetar `controls` (fade, posición y fin de pista) y empujar
    /// muestras al `tap` de forma no bloqueante.
    fn load(
        &mut self,
        path: &Path,
        controls: Arc<PlaybackControls>,
        tap: TapSink,
    ) -> AppResult<TrackInfo>;

    /// Reanuda la salida tras `pause`.
    fn play(&mut self);

    /// Detiene la salida conservando la pista y su posición.
    fn pause(&mut self);

    /// Descarta la pista actual.
    fn stop(&mut self);

    /// Salta a `position` dentro de la pista actual.
    fn seek(&mut self, position: Duration) -> AppResult<()>;

    /// Volumen de usuario (`0.0..=1.0`), independiente de la rampa de fade.
    fn set_volume(&mut self, volume: f32);

    /// Precarga o registra opcionalmente la siguiente pista para transición gapless.
    fn preload_next(&mut self, _path: Option<&Path>) -> AppResult<()> {
        Ok(())
    }

    /// Cambia el dispositivo de salida activo (`None` = dispositivo predeterminado del sistema).
    fn set_device(&mut self, _device_name: Option<&str>) -> AppResult<()> {
        Ok(())
    }

    /// Gancho periódico para backends sin callback propio (p. ej. el backend headless).
    fn service(&mut self) {}
}
