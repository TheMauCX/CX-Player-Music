//! Abstracción del backend de salida (`AudioBackend`) y controles compartidos lock-free.
//!
//! El backend vive SIEMPRE dentro del hilo de audio dedicado (no necesita ser `Send`),
//! lo que permite poseer `OutputStream`/`Sink` de `rodio` o, en el futuro, un stream de `cpal`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::error::{AppError, AppResult};

use super::dsp::DspLink;
use super::source::TapSink;
use super::stream_buffer::StreamBuffer;

/// Duración de la rampa de volumen al pausar y reanudar.
pub const FADE_DURATION: Duration = Duration::from_millis(80);

/// Información básica de la pista recién cargada.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackInfo {
    pub duration: Option<Duration>,
    pub sample_rate: u32,
    pub channels: u16,
    /// Nombre corto del códec de origen (p. ej. `flac`).
    pub codec: Option<&'static str>,
    /// Profundidad de bits de origen, si se conoce.
    pub bits_per_sample: Option<u32>,
}

/// Dispositivo y configuración de salida efectivos del backend.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputInfo {
    /// Nombre visible del dispositivo (o etiqueta del backend).
    pub device: Option<String>,
    /// Descripción de la API de salida (p. ej. "WASAPI").
    pub host: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u16>,
}

/// Sonda de dispositivos: devuelve la instantánea actual (`None` = no disponible).
pub type DeviceProbe = Arc<dyn Fn() -> Option<DeviceSnapshot> + Send + Sync>;

/// Instantánea de los dispositivos de salida del sistema.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceSnapshot {
    pub available: Vec<String>,
    pub default: Option<String>,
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
    /// Fundido de entrada (crossfade) en ms que la fuente aplica desde su primer frame.
    crossfade_in_ms: AtomicU32,
    /// Fundido de salida (crossfade) en ms solicitado por el hilo de control (0 = ninguno).
    crossfade_out_ms: AtomicU32,
    /// Frame de origen donde termina la pista al saltar silencios finales (0 = sin recorte).
    end_frame: AtomicU64,
}

impl PlaybackControls {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            gain_target: AtomicU32::new(1.0_f32.to_bits()),
            replay_gain_linear: AtomicU32::new(1.0_f32.to_bits()),
            frames_played: AtomicU64::new(0),
            sample_rate: AtomicU32::new(0),
            finished: AtomicBool::new(false),
            crossfade_in_ms: AtomicU32::new(0),
            crossfade_out_ms: AtomicU32::new(0),
            end_frame: AtomicU64::new(0),
        })
    }

    /// Fundido de entrada de igual potencia (`sin`) en ms; se fija ANTES de construir la fuente.
    pub fn set_crossfade_in_ms(&self, ms: u32) {
        self.crossfade_in_ms.store(ms, Ordering::Relaxed);
    }

    pub fn crossfade_in_ms(&self) -> u32 {
        self.crossfade_in_ms.load(Ordering::Relaxed)
    }

    /// Inicia un fundido de salida de igual potencia (`cos`) de `ms`; al terminar, la fuente acaba.
    pub fn start_crossfade_out(&self, ms: u32) {
        self.crossfade_out_ms.store(ms.max(1), Ordering::Release);
    }

    pub fn crossfade_out_ms(&self) -> u32 {
        self.crossfade_out_ms.load(Ordering::Acquire)
    }

    /// Frame de origen (a la frecuencia de la pista) donde se corta el silencio final; 0 = ninguno.
    pub fn set_end_frame(&self, frame: u64) {
        self.end_frame.store(frame, Ordering::Relaxed);
    }

    pub fn end_frame(&self) -> u64 {
        self.end_frame.load(Ordering::Relaxed)
    }

    /// Frecuencia de la fuente (0 si aún no se ha construido).
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Relaxed)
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
    /// La fuente debe respetar `controls` (fade, posición y fin de pista), aplicar la cadena
    /// DSP de `dsp` y empujar muestras al `tap` de forma no bloqueante.
    fn load(
        &mut self,
        path: &Path,
        controls: Arc<PlaybackControls>,
        tap: TapSink,
        dsp: DspLink,
    ) -> AppResult<TrackInfo>;

    /// Como [`AudioBackend::load`], pero la pista anterior NO se descarta: sigue sonando
    /// (con su fundido de salida) mezclada con la nueva hasta terminar. Crossfade.
    ///
    /// Por defecto equivale a `load` (sin solapamiento).
    fn load_crossfade(
        &mut self,
        path: &Path,
        controls: Arc<PlaybackControls>,
        tap: TapSink,
        dsp: DspLink,
    ) -> AppResult<TrackInfo> {
        self.load(path, controls, tap, dsp)
    }

    /// Carga un stream progresivo en memoria (`StreamBuffer`) con la misma cadena DSP/FFT.
    fn load_stream(
        &mut self,
        _buffer: Arc<StreamBuffer>,
        _ext_hint: Option<&str>,
        _duration_hint: Option<Duration>,
        _controls: Arc<PlaybackControls>,
        _tap: TapSink,
        _dsp: DspLink,
    ) -> AppResult<TrackInfo> {
        Err(AppError::Audio(
            "Este backend de audio no admite reproducción por stream".into(),
        ))
    }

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

    /// Libera el stream de salida tras un periodo en reposo (`Stopped`) para ahorrar energía.
    fn suspend_idle(&mut self) {}

    /// Dispositivo y formato de salida efectivos (para la ruta de audio).
    fn output_info(&self) -> OutputInfo {
        OutputInfo::default()
    }

    /// Nombre real del dispositivo abierto, si se conoce (para detectar su desconexión).
    fn output_device_name(&self) -> Option<String> {
        None
    }

    /// Sonda de dispositivos (`Send`) que el motor ejecuta en su hilo monitor dedicado
    /// (`cx-audio-devices`, ~1 s). `None` = el backend no puede consultar dispositivos.
    ///
    /// La enumeración puede tardar cientos de ms (WASAPI), por eso nunca corre en el hilo
    /// de control ni en el *callback* de audio.
    fn device_probe(&self) -> Option<DeviceProbe> {
        None
    }

    /// Indica si la plataforma usa notificaciones nativas (p. ej. `IMMNotificationClient`)
    /// en lugar de sondeo periódico en `cx-audio-devices`.
    fn uses_os_device_events(&self) -> bool {
        false
    }
}
