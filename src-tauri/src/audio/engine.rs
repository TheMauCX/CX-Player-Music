//! Motor de reproducción de audio en hilo dedicado.
//!
//! El hilo `cx-audio` posee el backend (`OutputStream`/`Sink` no son `Send`) y se controla
//! exclusivamente con [`AudioCommand`] por un canal. Publica [`EngineEvent`] por otro canal
//! y entrega a WP14 un consumidor SPSC de muestras ([`TapStream`]) por cada pista cargada.
//! Nunca toca SQLite ni hace `lock()` en la ruta caliente de audio.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ringbuf::traits::{Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::error::{AppError, AppResult, ErrorCode};
use crate::state::{
    AbLoop, AudioPathInfo, AudioPathStage, DspConfig, PlayerErrorEvent, PlayerPositionEvent,
    PlayerStateEvent, PlayerStatus,
};

use super::backend::{
    AudioBackend, DeviceProbe, DeviceSnapshot, PlaybackControls, TrackInfo, FADE_DURATION,
};
use super::dsp::{eq_queue, validate_dsp, DspControls, DspLink, EqCoefficients, SILENCE_THRESHOLD};
use super::rodio_backend::RodioBackend;
use super::source::TapSink;
use super::stream_buffer::StreamBuffer;

/// Frecuencia de `Position` mientras se reproduce (4 Hz, contrato `player://position`).
pub const POSITION_INTERVAL: Duration = Duration::from_millis(250);
/// Periodo de servicio mientras hay audio activo (detección de fin de pista).
const ACTIVE_TICK: Duration = Duration::from_millis(50);
/// Espera en reposo cuando el audio está pausado/detenido con tareas breves.
const IDLE_TICK: Duration = Duration::from_millis(500);
/// Retraso en `Stopped` antes de liberar el stream de salida (`OutputStream` WASAPI).
const IDLE_STREAM_TIMEOUT: Duration = Duration::from_secs(5);
/// Capacidad del ring buffer del tap (muestras intercaladas, ~185 ms a 44.1 kHz estéreo).
pub const TAP_CAPACITY: usize = 16_384;
/// Periodo de comprobación de dispositivos de salida (hilo de control, nunca el *callback*).
pub const DEVICE_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Órdenes aceptadas por el hilo de audio.
// SetEq lleva un juego de coeficientes de tamaño fijo (Copy) a propósito: así llega al hilo
// de audio sin asignaciones adicionales.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum AudioCommand {
    Play(PathBuf),
    /// Carga `path` y salta a `Duration` antes de emitir `Playing` / `Position` (sin parpadeo a 0).
    PlayAt(PathBuf, Duration),
    PlayStream {
        buffer: Arc<StreamBuffer>,
        ext_hint: Option<String>,
        duration_ms: Option<u64>,
    },
    SetNext(Option<PathBuf>),
    Pause,
    Resume,
    Seek(Duration),
    SetVolume(f32),
    SetReplayGain {
        enabled: bool,
        track_gain_db: Option<f32>,
        preamp_db: f32,
    },
    SetAbLoop(AbLoop),
    SetDevice(Option<String>),
    SetSleepTimer(Option<Duration>),
    /// Coeficientes del ecualizador precalculados con [`super::dsp::compute_eq`].
    SetEq(EqCoefficients),
    SetEqEnabled(bool),
    SetMono(bool),
    /// `Settings.followDefaultDevice`: con `audio_device = None`, seguir al predeterminado.
    SetFollowDefaultDevice(bool),
    /// Crossfade, saltar silencios, velocidad y mono (`DspConfig`, validado: `INVALID_INPUT`).
    SetDsp(DspConfig),
    /// Forma de onda guardada de `path` (valores `0.0..=1.0`): con "saltar silencios", el punto
    /// de corte del silencio final se calcula a partir de ella en el hilo `cx-audio-trim`.
    SetWaveform {
        path: PathBuf,
        peaks: Vec<f32>,
    },
    Stop,
    Shutdown,
}

/// Eventos internos del motor (WP08 los traduce a `player://*`).
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    StateChanged {
        status: PlayerStatus,
        duration_ms: Option<i64>,
        volume: f32,
    },
    Position(PlayerPositionEvent),
    TrackTransitioned {
        duration_ms: Option<i64>,
    },
    TrackEnded,
    Error {
        code: ErrorCode,
        message: String,
    },
    /// El dispositivo de salida abierto ha desaparecido (p. ej. auriculares desconectados).
    DeviceLost {
        device: Option<String>,
    },
    /// Se reabrió la salida en el nuevo dispositivo predeterminado (`followDefaultDevice`).
    DeviceChanged {
        device: Option<String>,
    },
}

impl EngineEvent {
    /// Convierte `StateChanged` al payload IPC `PlayerStateEvent`.
    pub fn to_state_event(&self, track_id: Option<i64>) -> Option<PlayerStateEvent> {
        match self {
            Self::StateChanged {
                status,
                duration_ms,
                volume,
            } => Some(PlayerStateEvent {
                status: *status,
                track_id,
                duration_ms: *duration_ms,
                volume: *volume,
            }),
            _ => None,
        }
    }

    /// Convierte `Error` al payload IPC `PlayerErrorEvent`.
    pub fn to_error_event(&self, track_id: Option<i64>) -> Option<PlayerErrorEvent> {
        match self {
            Self::Error { code, message } => Some(PlayerErrorEvent {
                track_id,
                code: *code,
                message: message.clone(),
            }),
            _ => None,
        }
    }
}

/// Consumidor de muestras intercaladas de una pista para el analizador FFT (WP14).
pub struct TapStream {
    pub consumer: HeapCons<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Extremos de recepción que el motor entrega a su propietario.
pub struct EngineChannels {
    pub events: Receiver<EngineEvent>,
    pub taps: Receiver<TapStream>,
}

/// Manejador del hilo de audio. Al soltarlo se envía `Shutdown` y se espera al hilo.
pub struct AudioEngine {
    commands: Sender<AudioCommand>,
    tap_enabled: Arc<AtomicBool>,
    /// Última ruta de audio publicada por el hilo de control (nunca por el *callback*).
    audio_path: Arc<Mutex<AudioPathInfo>>,
    thread: Option<JoinHandle<()>>,
}

impl AudioEngine {
    /// Lanza el motor con el backend `rodio` sobre el dispositivo por defecto.
    pub fn spawn_default() -> AppResult<(Self, EngineChannels)> {
        Self::spawn(RodioBackend::new)
    }

    /// Lanza el hilo de audio; `factory` crea el backend DENTRO del hilo.
    pub fn spawn<B, F>(factory: F) -> AppResult<(Self, EngineChannels)>
    where
        B: AudioBackend + 'static,
        F: FnOnce() -> AppResult<B> + Send + 'static,
    {
        let (cmd_tx, cmd_rx) = mpsc::channel::<AudioCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<EngineEvent>();
        let (tap_tx, tap_rx) = mpsc::channel::<TapStream>();
        let (init_tx, init_rx) = mpsc::sync_channel::<AppResult<()>>(1);
        let tap_enabled = Arc::new(AtomicBool::new(true));
        let thread_tap_enabled = Arc::clone(&tap_enabled);
        let audio_path = Arc::new(Mutex::new(AudioPathInfo::default()));
        let thread_audio_path = Arc::clone(&audio_path);

        let thread = thread::Builder::new()
            .name("cx-audio".into())
            .spawn(move || {
                let backend = match factory() {
                    Ok(backend) => backend,
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };
                if init_tx.send(Ok(())).is_err() {
                    return;
                }
                let mut engine_loop = EngineLoop::new(
                    backend,
                    evt_tx,
                    tap_tx,
                    thread_tap_enabled,
                    thread_audio_path,
                );
                let use_os_events = engine_loop.backend.uses_os_device_events();
                engine_loop.device_monitor = engine_loop
                    .backend
                    .device_probe()
                    .and_then(|probe| DeviceMonitor::spawn(probe, use_os_events));
                engine_loop.publish_audio_path();
                engine_loop.run(&cmd_rx);
            })
            .map_err(|e| AppError::Internal(format!("No se pudo crear el hilo de audio: {e}")))?;

        match init_rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                let _ = thread.join();
                return Err(e);
            }
            Err(_) => {
                let _ = thread.join();
                return Err(AppError::Internal(
                    "El hilo de audio terminó durante la inicialización".into(),
                ));
            }
        }

        Ok((
            Self {
                commands: cmd_tx,
                tap_enabled,
                audio_path,
                thread: Some(thread),
            },
            EngineChannels {
                events: evt_rx,
                taps: tap_rx,
            },
        ))
    }

    /// Envía una orden al hilo de audio (no bloquea).
    ///
    /// `SetDsp` se valida aquí: fuera de rango devuelve `INVALID_INPUT` y no se envía.
    pub fn send(&self, command: AudioCommand) -> AppResult<()> {
        if let AudioCommand::SetDsp(config) = &command {
            validate_dsp(config)?;
        }
        self.commands
            .send(command)
            .map_err(|_| AppError::Internal("El hilo de audio no está disponible".into()))
    }

    /// Habilita o deshabilita la copia de muestras al tap (visualizador).
    pub fn set_tap_enabled(&self, enabled: bool) {
        self.tap_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn tap_enabled(&self) -> bool {
        self.tap_enabled.load(Ordering::Relaxed)
    }

    /// Instantánea de la ruta de audio (formato de origen, procesado activo y salida).
    ///
    /// `track_id` queda en `None`: lo completa la capa de comandos, que conoce la pista.
    pub fn audio_path_snapshot(&self) -> AudioPathInfo {
        match self.audio_path.lock() {
            Ok(info) => info.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Detiene el hilo de audio y espera a que termine.
    pub fn shutdown(mut self) -> AppResult<()> {
        self.shutdown_inner()
    }

    fn shutdown_inner(&mut self) -> AppResult<()> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        let _ = self.commands.send(AudioCommand::Shutdown);
        thread
            .join()
            .map_err(|_| AppError::Internal("El hilo de audio terminó con pánico".into()))
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.shutdown_inner();
    }
}

/// Frecuencia legible (`44.1 kHz`, `48 kHz`).
fn format_khz(rate: u32) -> String {
    if rate.is_multiple_of(1000) {
        format!("{} kHz", rate / 1000)
    } else {
        format!("{:.1} kHz", f64::from(rate) / 1000.0)
    }
}

fn format_channels(channels: u16) -> String {
    match channels {
        1 => "mono".to_string(),
        2 => "estéreo".to_string(),
        n => format!("{n} canales"),
    }
}

/// Mensajes de despertar del hilo `cx-audio-devices`.
pub(super) enum DeviceWake {
    Changed,
    Stop,
}

/// Tiempo de agrupamiento ante ráfagas de notificaciones COM de dispositivos (USB/Bluetooth).
const DEVICE_EVENT_DEBOUNCE: Duration = Duration::from_millis(100);

/// Hilo `cx-audio-devices`: escucha eventos nativos de dispositivos (`IMMNotificationClient` en
/// Windows) o sondea cada [`DEVICE_POLL_INTERVAL`] como respaldo / en tests, y entrega la
/// instantánea al hilo de control por un canal que este lee con `try_recv`.
///
/// La enumeración (WASAPI) puede tardar cientos de ms: así nunca bloquea `Seek`, `Play`
/// ni los eventos de posición. Al soltarlo se detiene y se espera al hilo.
struct DeviceMonitor {
    snapshots: Receiver<DeviceSnapshot>,
    stop: Option<Sender<DeviceWake>>,
    thread: Option<JoinHandle<()>>,
}

impl DeviceMonitor {
    fn spawn(probe: DeviceProbe, use_os_events: bool) -> Option<Self> {
        let (snap_tx, snap_rx) = mpsc::sync_channel::<DeviceSnapshot>(1);
        let (wake_tx, wake_rx) = mpsc::channel::<DeviceWake>();
        let stop_tx = wake_tx.clone();
        let pending = Arc::new(AtomicBool::new(false));
        let mut last_snapshot: Option<DeviceSnapshot> = None;
        let thread = thread::Builder::new()
            .name("cx-audio-devices".into())
            .spawn(move || {
                #[cfg(target_os = "windows")]
                let _notifier = if use_os_events {
                    super::rodio_backend::register_os_device_notifier(wake_tx, Arc::clone(&pending))
                } else {
                    None
                };
                #[cfg(not(target_os = "windows"))]
                let _ = (use_os_events, wake_tx);

                #[cfg(target_os = "windows")]
                let event_driven = _notifier.is_some();
                #[cfg(not(target_os = "windows"))]
                let event_driven = false;

                loop {
                    if let Some(snapshot) = probe() {
                        if last_snapshot.as_ref() != Some(&snapshot) {
                            // Solo enviamos al canal si cambió la lista de dispositivos o el predeterminado.
                            match snap_tx.try_send(snapshot.clone()) {
                                Ok(()) => last_snapshot = Some(snapshot),
                                Err(TrySendError::Full(_)) => {}
                                Err(TrySendError::Disconnected(_)) => break,
                            }
                        }
                    }
                    if event_driven {
                        match wake_rx.recv() {
                            Ok(DeviceWake::Changed) => {
                                // Agrupa ráfagas de cambios (p. ej. al conectar DAC USB) antes de enumerar.
                                match wake_rx.recv_timeout(DEVICE_EVENT_DEBOUNCE) {
                                    Ok(DeviceWake::Stop) | Err(RecvTimeoutError::Disconnected) => {
                                        break;
                                    }
                                    _ => {}
                                }
                                pending.store(false, Ordering::Release);
                                let mut should_stop = false;
                                while let Ok(msg) = wake_rx.try_recv() {
                                    if matches!(msg, DeviceWake::Stop) {
                                        should_stop = true;
                                        break;
                                    }
                                }
                                if should_stop {
                                    break;
                                }
                            }
                            Ok(DeviceWake::Stop) | Err(_) => break,
                        }
                    } else {
                        match wake_rx.recv_timeout(DEVICE_POLL_INTERVAL) {
                            Err(RecvTimeoutError::Timeout) => {}
                            Ok(DeviceWake::Changed) => {
                                pending.store(false, Ordering::Release);
                            }
                            Ok(DeviceWake::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            snapshots: snap_rx,
            stop: Some(stop_tx),
            thread: Some(thread),
        })
    }

    /// Última instantánea recibida, sin bloquear.
    fn latest(&self) -> Option<DeviceSnapshot> {
        let mut latest = None;
        while let Ok(snapshot) = self.snapshots.try_recv() {
            latest = Some(snapshot);
        }
        latest
    }
}

impl Drop for DeviceMonitor {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(DeviceWake::Stop);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Punto de corte del silencio final a partir de una forma de onda normalizada (`0.0..=1.0`).
///
/// Devuelve la fracción de la duración (`0 < f < 1`) donde termina el último segmento con
/// señal, o `None` si no hay silencio final (o toda la pista es silencio).
pub fn trailing_silence_cut(peaks: &[f32]) -> Option<f64> {
    let last_loud = peaks
        .iter()
        .rposition(|p| p.is_finite() && *p > SILENCE_THRESHOLD)?;
    let end = last_loud + 1;
    if end >= peaks.len() {
        return None;
    }
    Some(end as f64 / peaks.len() as f64)
}

type TrimJob = (PathBuf, Vec<f32>);
type TrimResult = (PathBuf, Option<f64>);

/// Hilo `cx-audio-trim`: calcula el punto de corte del silencio final fuera del hilo de control
/// y lo entrega por un canal que este lee con `try_recv`.
struct TrimWorker {
    jobs: Option<Sender<TrimJob>>,
    results: Receiver<TrimResult>,
    thread: Option<JoinHandle<()>>,
}

impl TrimWorker {
    fn spawn() -> Option<Self> {
        let (job_tx, job_rx) = mpsc::channel::<TrimJob>();
        let (res_tx, res_rx) = mpsc::channel::<TrimResult>();
        let thread = thread::Builder::new()
            .name("cx-audio-trim".into())
            .spawn(move || {
                for (path, peaks) in job_rx {
                    let cut = trailing_silence_cut(&peaks);
                    if res_tx.send((path, cut)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            jobs: Some(job_tx),
            results: res_rx,
            thread: Some(thread),
        })
    }

    fn submit(&self, path: PathBuf, peaks: Vec<f32>) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send((path, peaks));
        }
    }
}

impl Drop for TrimWorker {
    fn drop(&mut self) {
        // Cerrar el canal de trabajos termina el bucle del hilo.
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Puntos de corte recordados (pistas recientes).
const MAX_TRIM_POINTS: usize = 8;

/// Estado propio del hilo de audio.
struct EngineLoop<B: AudioBackend> {
    backend: B,
    events: Sender<EngineEvent>,
    taps: Sender<TapStream>,
    tap_enabled: Arc<AtomicBool>,
    audio_path: Arc<Mutex<AudioPathInfo>>,
    controls: Option<Arc<PlaybackControls>>,
    track_info: Option<TrackInfo>,
    current_path: Option<PathBuf>,
    next_path: Option<PathBuf>,
    status: PlayerStatus,
    duration_ms: Option<i64>,
    volume: f32,
    replay_gain_enabled: bool,
    replay_gain_track_db: Option<f32>,
    replay_gain_preamp_db: f32,
    ab_loop: AbLoop,
    sleep_deadline: Option<Instant>,
    pending_pause: Option<Instant>,
    idle_suspend_at: Option<Instant>,
    next_position: Instant,
    // DSP
    dsp: Arc<DspControls>,
    eq: EqCoefficients,
    eq_tx: Option<HeapProd<EqCoefficients>>,
    eq_pending: bool,
    // Dispositivos
    requested_device: Option<String>,
    follow_default: bool,
    /// Último predeterminado observado (`None` = aún sin observar).
    last_default: Option<Option<String>>,
    device_lost: bool,
    /// Hilo monitor que enumera dispositivos fuera del hilo de control.
    device_monitor: Option<DeviceMonitor>,
    // WP43: crossfade, silencios y velocidad
    dsp_config: DspConfig,
    /// Controles de la pista saliente de un crossfade y momento en que deja de importar.
    fading: Option<(Arc<PlaybackControls>, Instant)>,
    trim_worker: Option<TrimWorker>,
    /// Fracción de la duración donde empieza el silencio final, por ruta (`None` = sin silencio).
    trim_points: Vec<(PathBuf, Option<f64>)>,
}

impl<B: AudioBackend> EngineLoop<B> {
    fn new(
        backend: B,
        events: Sender<EngineEvent>,
        taps: Sender<TapStream>,
        tap_enabled: Arc<AtomicBool>,
        audio_path: Arc<Mutex<AudioPathInfo>>,
    ) -> Self {
        Self {
            backend,
            events,
            taps,
            tap_enabled,
            audio_path,
            controls: None,
            track_info: None,
            current_path: None,
            next_path: None,
            status: PlayerStatus::Stopped,
            duration_ms: None,
            volume: 1.0,
            replay_gain_enabled: false,
            replay_gain_track_db: None,
            replay_gain_preamp_db: 0.0,
            ab_loop: AbLoop::default(),
            sleep_deadline: None,
            pending_pause: None,
            idle_suspend_at: Some(Instant::now() + IDLE_STREAM_TIMEOUT),
            next_position: Instant::now(),
            dsp: DspControls::new(),
            eq: EqCoefficients::default(),
            eq_tx: None,
            eq_pending: false,
            requested_device: None,
            follow_default: true,
            last_default: None,
            device_lost: false,
            device_monitor: None,
            dsp_config: DspConfig::default(),
            fading: None,
            trim_worker: None,
            trim_points: Vec::new(),
        }
    }

    fn run(mut self, commands: &Receiver<AudioCommand>) {
        loop {
            let received = match self.next_timeout() {
                Some(timeout) => match commands.recv_timeout(timeout) {
                    Ok(cmd) => Ok(cmd),
                    Err(RecvTimeoutError::Timeout) => Err(false),
                    Err(RecvTimeoutError::Disconnected) => Err(true),
                },
                None => match commands.recv() {
                    Ok(cmd) => Ok(cmd),
                    Err(_) => Err(true),
                },
            };
            match received {
                Ok(AudioCommand::Shutdown) | Err(true) => {
                    self.backend.stop();
                    break;
                }
                Ok(command) => self.handle(command),
                Err(false) => {}
            }
            self.tick();
        }
    }

    fn next_timeout(&self) -> Option<Duration> {
        let now = Instant::now();
        let mut timeout = if self.status == PlayerStatus::Playing {
            Some(ACTIVE_TICK.min(self.next_position.saturating_duration_since(now)))
        } else if self.pending_pause.is_some()
            || self.fading.is_some()
            || self.eq_pending
            || (self.device_monitor.is_some() && self.last_default.is_none())
        {
            Some(IDLE_TICK)
        } else if self.device_monitor.is_some() || self.trim_worker.is_some() {
            Some(DEVICE_POLL_INTERVAL)
        } else {
            None
        };
        if let Some(deadline) = self.pending_pause {
            let rem = deadline.saturating_duration_since(now);
            timeout = Some(timeout.map_or(rem, |t| t.min(rem)));
        }
        if let Some(deadline) = self.sleep_deadline {
            let rem = deadline.saturating_duration_since(now);
            timeout = Some(timeout.map_or(rem, |t| t.min(rem)));
        }
        if self.status == PlayerStatus::Stopped {
            if let Some(deadline) = self.idle_suspend_at {
                let rem = deadline.saturating_duration_since(now);
                timeout = Some(timeout.map_or(rem, |t| t.min(rem)));
            }
        }
        timeout
    }

    fn emit(&self, event: EngineEvent) {
        // Si nadie escucha, el evento se descarta: el motor sigue funcionando.
        let _ = self.events.send(event);
    }

    fn emit_state(&self) {
        self.emit(EngineEvent::StateChanged {
            status: self.status,
            duration_ms: self.duration_ms,
            volume: self.volume,
        });
    }

    fn emit_position(&mut self) {
        if let Some(controls) = &self.controls {
            let millis = controls.position().as_millis().min(u128::from(u64::MAX));
            let position_ms = millis as u64;
            self.emit(EngineEvent::Position(PlayerPositionEvent { position_ms }));
        }
        self.next_position = Instant::now() + POSITION_INTERVAL;
    }

    fn emit_error(&self, error: &AppError) {
        self.emit(EngineEvent::Error {
            code: error.code(),
            message: error.to_string(),
        });
    }

    fn set_status(&mut self, status: PlayerStatus) {
        self.status = status;
        self.emit_state();
    }

    fn handle(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::Play(path) => self.play(path),
            AudioCommand::PlayAt(path, start_pos) => self.play_with_start(path, Some(start_pos)),
            AudioCommand::PlayStream {
                buffer,
                ext_hint,
                duration_ms,
            } => self.play_stream(buffer, ext_hint, duration_ms),
            AudioCommand::SetNext(path) => self.set_next(path),
            AudioCommand::Pause => self.pause(),
            AudioCommand::Resume => self.resume(),
            AudioCommand::Seek(position) => self.seek(position),
            AudioCommand::SetVolume(volume) => self.set_volume(volume),
            AudioCommand::SetReplayGain {
                enabled,
                track_gain_db,
                preamp_db,
            } => self.set_replay_gain(enabled, track_gain_db, preamp_db),
            AudioCommand::SetAbLoop(ab_loop) => self.ab_loop = ab_loop,
            AudioCommand::SetDevice(device_name) => {
                self.requested_device = device_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                self.device_lost = false;
                self.set_device(device_name);
            }
            AudioCommand::SetSleepTimer(duration) => self.set_sleep_timer(duration),
            AudioCommand::SetEq(coeffs) => self.set_eq(coeffs),
            AudioCommand::SetEqEnabled(enabled) => {
                self.dsp.set_eq_enabled(enabled);
                self.publish_audio_path();
            }
            AudioCommand::SetMono(mono) => {
                self.dsp.set_mono(mono);
                self.publish_audio_path();
            }
            AudioCommand::SetFollowDefaultDevice(follow) => self.follow_default = follow,
            AudioCommand::SetDsp(config) => self.set_dsp(config),
            AudioCommand::SetWaveform { path, peaks } => {
                if self.trim_worker.is_none() {
                    self.trim_worker = TrimWorker::spawn();
                }
                if let Some(worker) = &self.trim_worker {
                    worker.submit(path, peaks);
                }
            }
            AudioCommand::Stop => self.stop(),
            AudioCommand::Shutdown => {}
        }
    }

    /// Carga `path` en el backend con controles, tap y cadena DSP nuevos.
    ///
    /// En caso de éxito publica el `TapStream` y guarda la cola de coeficientes de la pista.
    fn load_track(&mut self, path: &Path) -> AppResult<Arc<PlaybackControls>> {
        self.load_track_with(path, 0)
    }

    /// Como [`Self::load_track`]; con `crossfade_ms > 0` la pista anterior no se descarta y la
    /// nueva entra con un fundido de igual potencia de esa duración.
    fn load_track_with(
        &mut self,
        path: &Path,
        crossfade_ms: u32,
    ) -> AppResult<Arc<PlaybackControls>> {
        let controls = PlaybackControls::new();
        controls.set_replay_gain_db(
            self.replay_gain_enabled,
            self.replay_gain_track_db,
            self.replay_gain_preamp_db,
        );
        controls.set_crossfade_in_ms(crossfade_ms);
        let (producer, consumer) = HeapRb::<f32>::new(TAP_CAPACITY).split();
        let tap = TapSink::new(producer, Arc::clone(&self.tap_enabled));
        let (eq_tx, eq_rx) = eq_queue();
        // El juego inicial se recalcula para la frecuencia real de la pista al construir la fuente.
        let dsp = DspLink::new(eq_rx, self.eq, Arc::clone(&self.dsp));

        let info = if crossfade_ms > 0 {
            self.backend
                .load_crossfade(path, Arc::clone(&controls), tap, dsp)?
        } else {
            self.fading = None;
            self.backend.load(path, Arc::clone(&controls), tap, dsp)?
        };
        self.track_info = Some(info);
        self.eq_tx = Some(eq_tx);
        self.eq_pending = false;
        let _ = self.taps.send(TapStream {
            consumer,
            sample_rate: info.sample_rate,
            channels: info.channels,
        });
        Ok(controls)
    }

    fn play(&mut self, path: PathBuf) {
        self.play_with_start(path, None);
    }

    fn play_with_start(&mut self, path: PathBuf, start_pos: Option<Duration>) {
        self.poll_devices();
        self.idle_suspend_at = None;
        // `crossfadeOnManualSkip`: al cambiar de pista sonando, la actual se funde con la nueva.
        let crossfade_ms = if start_pos.is_none()
            && self.dsp_config.crossfade_on_manual_skip
            && self.status == PlayerStatus::Playing
            && self.pending_pause.is_none()
        {
            self.begin_fade_out(self.dsp_config.crossfade_ms)
        } else {
            0
        };
        if crossfade_ms == 0 {
            self.backend.stop();
            self.fading = None;
        }
        self.controls = None;
        self.track_info = None;
        self.eq_tx = None;
        self.current_path = None;
        self.pending_pause = None;
        self.duration_ms = None;
        self.set_status(PlayerStatus::Loading);

        match self.load_track_with(&path, crossfade_ms) {
            Ok(controls) => {
                self.current_path = Some(path);
                self.duration_ms = self
                    .track_info
                    .and_then(|info| info.duration)
                    .and_then(|d| i64::try_from(d.as_millis()).ok());
                self.controls = Some(controls);
                if let Some(pos) = start_pos.filter(|p| !p.is_zero()) {
                    let target = match self.duration_ms.and_then(|ms| u64::try_from(ms).ok()) {
                        Some(ms) => pos.min(Duration::from_millis(ms)),
                        None => pos,
                    };
                    if let Err(error) = self.backend.seek(target) {
                        self.emit_error(&error);
                    }
                }
                self.apply_trim();
                self.set_status(PlayerStatus::Playing);
                self.emit_position();
                self.publish_audio_path();
            }
            Err(error) => {
                self.backend.stop();
                self.emit_error(&error);
                self.set_status(PlayerStatus::Stopped);
                self.idle_suspend_at = Some(Instant::now() + IDLE_STREAM_TIMEOUT);
                self.publish_audio_path();
            }
        }
    }

    fn play_stream(
        &mut self,
        buffer: Arc<StreamBuffer>,
        ext_hint: Option<String>,
        duration_ms: Option<u64>,
    ) {
        self.poll_devices();
        self.idle_suspend_at = None;
        self.backend.stop();
        self.fading = None;
        self.controls = None;
        self.track_info = None;
        self.eq_tx = None;
        self.current_path = None;
        self.pending_pause = None;
        self.duration_ms = duration_ms.and_then(|d| i64::try_from(d).ok());
        self.set_status(PlayerStatus::Loading);

        let controls = PlaybackControls::new();
        controls.set_replay_gain_db(self.replay_gain_enabled, None, self.replay_gain_preamp_db);
        let (producer, consumer) = HeapRb::<f32>::new(TAP_CAPACITY).split();
        let tap = TapSink::new(producer, Arc::clone(&self.tap_enabled));
        let (eq_tx, eq_rx) = eq_queue();
        let dsp = DspLink::new(eq_rx, self.eq, Arc::clone(&self.dsp));

        match self.backend.load_stream(
            buffer,
            ext_hint.as_deref(),
            duration_ms.map(Duration::from_millis),
            Arc::clone(&controls),
            tap,
            dsp,
        ) {
            Ok(info) => {
                self.track_info = Some(info);
                self.eq_tx = Some(eq_tx);
                self.eq_pending = false;
                let _ = self.taps.send(TapStream {
                    consumer,
                    sample_rate: info.sample_rate,
                    channels: info.channels,
                });
                self.duration_ms = info
                    .duration
                    .and_then(|d| i64::try_from(d.as_millis()).ok())
                    .or(self.duration_ms);
                self.controls = Some(controls);
                self.set_status(PlayerStatus::Playing);
                self.emit_position();
                self.publish_audio_path();
            }
            Err(error) => {
                self.backend.stop();
                self.emit_error(&error);
                self.set_status(PlayerStatus::Stopped);
                self.idle_suspend_at = Some(Instant::now() + IDLE_STREAM_TIMEOUT);
                self.publish_audio_path();
            }
        }
    }

    fn set_next(&mut self, path: Option<PathBuf>) {
        if let Err(error) = self.backend.preload_next(path.as_deref()) {
            self.emit_error(&error);
        }
        self.next_path = path;
    }

    /// Inicia el fundido de salida (igual potencia) de la pista actual y la registra como
    /// saliente. Devuelve la duración efectiva en ms (0 = sin pista que fundir).
    fn begin_fade_out(&mut self, crossfade_ms: u32) -> u32 {
        let Some(controls) = self.controls.as_ref() else {
            return 0;
        };
        if crossfade_ms == 0 {
            return 0;
        }
        controls.start_crossfade_out(crossfade_ms);
        let until = Instant::now() + Duration::from_millis(u64::from(crossfade_ms)) + FADE_DURATION;
        self.fading = Some((Arc::clone(controls), until));
        crossfade_ms
    }

    fn transition_to_next(&mut self, path: PathBuf, crossfade_ms: u32) {
        self.pending_pause = None;
        self.idle_suspend_at = None;
        let crossfade_ms = self.begin_fade_out(crossfade_ms);
        match self.load_track_with(&path, crossfade_ms) {
            Ok(controls) => {
                self.current_path = Some(path);
                self.duration_ms = self
                    .track_info
                    .and_then(|info| info.duration)
                    .and_then(|d| i64::try_from(d.as_millis()).ok());
                self.controls = Some(controls);
                self.apply_trim();
                self.status = PlayerStatus::Playing;
                self.emit(EngineEvent::TrackTransitioned {
                    duration_ms: self.duration_ms,
                });
                self.emit_state();
                self.emit_position();
                self.publish_audio_path();
            }
            Err(error) => {
                self.backend.stop();
                self.emit_error(&error);
                self.stop();
            }
        }
    }

    fn pause(&mut self) {
        if self.status != PlayerStatus::Playing {
            return;
        }
        if let Some(controls) = &self.controls {
            controls.set_gain_target(0.0);
        }
        if let Some((fading, _)) = &self.fading {
            fading.set_gain_target(0.0);
        }
        // La salida se pausa realmente al terminar la rampa de 80 ms (ver `tick`).
        self.pending_pause = Some(Instant::now() + FADE_DURATION);
        self.set_status(PlayerStatus::Paused);
        self.emit_position();
    }

    fn resume(&mut self) {
        if self.status != PlayerStatus::Paused {
            return;
        }
        self.idle_suspend_at = None;
        if self.pending_pause.take().is_none() {
            self.backend.play();
        }
        if let Some(controls) = &self.controls {
            controls.set_gain_target(1.0);
        }
        if let Some((fading, _)) = &self.fading {
            fading.set_gain_target(1.0);
        }
        self.set_status(PlayerStatus::Playing);
        self.emit_position();
    }

    fn seek(&mut self, position: Duration) {
        if !matches!(self.status, PlayerStatus::Playing | PlayerStatus::Paused) {
            return;
        }
        let target = match self.duration_ms.and_then(|ms| u64::try_from(ms).ok()) {
            Some(ms) => position.min(Duration::from_millis(ms)),
            None => position,
        };
        match self.backend.seek(target) {
            Ok(()) => self.emit_position(),
            Err(error) => self.emit_error(&error),
        }
    }

    fn set_volume(&mut self, volume: f32) {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.volume = volume;
        self.backend.set_volume(volume);
        self.emit_state();
        self.publish_audio_path();
    }

    fn set_replay_gain(&mut self, enabled: bool, track_gain_db: Option<f32>, preamp_db: f32) {
        self.replay_gain_enabled = enabled;
        self.replay_gain_track_db = track_gain_db;
        self.replay_gain_preamp_db = preamp_db;
        if let Some(controls) = &self.controls {
            controls.set_replay_gain_db(enabled, track_gain_db, preamp_db);
        }
        self.publish_audio_path();
    }

    fn set_eq(&mut self, coeffs: EqCoefficients) {
        self.eq = coeffs;
        self.eq_pending = true;
        self.flush_eq();
        self.publish_audio_path();
    }

    /// Entrega el juego de coeficientes vigente a la pista actual (recalculado para su frecuencia).
    ///
    /// Si la cola está llena (salida en pausa), se reintenta en el siguiente `tick`.
    fn flush_eq(&mut self) {
        if !self.eq_pending {
            return;
        }
        let (Some(tx), Some(info)) = (self.eq_tx.as_mut(), self.track_info) else {
            // Sin pista: el juego se aplicará al cargar la siguiente.
            self.eq_pending = false;
            return;
        };
        let coeffs = self.eq.with_sample_rate(info.sample_rate);
        if tx.try_push(coeffs).is_ok() {
            self.eq_pending = false;
        }
    }

    /// Reabre la salida en `device_name` y recarga la pista activa en la misma posición.
    fn set_device(&mut self, device_name: Option<String>) -> bool {
        let was_active = matches!(self.status, PlayerStatus::Playing | PlayerStatus::Paused);
        let was_paused = self.status == PlayerStatus::Paused;
        let resume_pos = self
            .controls
            .as_ref()
            .map(|c| c.position())
            .unwrap_or(Duration::ZERO);

        if let Err(error) = self.backend.set_device(device_name.as_deref()) {
            self.emit_error(&error);
            return false;
        }
        self.fading = None;

        if was_active {
            if let Some(path) = self.current_path.clone() {
                match self.load_track(&path) {
                    Ok(controls) => {
                        if resume_pos > Duration::ZERO {
                            let _ = self.backend.seek(resume_pos);
                        }
                        if was_paused {
                            self.backend.pause();
                            controls.set_gain_target(0.0);
                            self.pending_pause = None;
                        }
                        self.controls = Some(controls);
                        self.apply_trim();
                    }
                    Err(error) => {
                        self.emit_error(&error);
                        self.stop();
                    }
                }
            }
        }
        if self.status == PlayerStatus::Stopped {
            self.idle_suspend_at = Some(Instant::now() + IDLE_STREAM_TIMEOUT);
        } else {
            self.idle_suspend_at = None;
        }
        self.publish_audio_path();
        true
    }

    fn set_sleep_timer(&mut self, duration: Option<Duration>) {
        self.sleep_deadline = duration.map(|d| Instant::now() + d);
    }

    /// Aplica `DspConfig` (ya validado en `AudioEngine::send`; se revalida por seguridad).
    fn set_dsp(&mut self, config: DspConfig) {
        if let Err(error) = validate_dsp(&config) {
            self.emit_error(&error);
            return;
        }
        self.dsp_config = config;
        self.dsp.set_speed(config.speed);
        self.dsp.set_preserve_pitch(config.preserve_pitch);
        self.dsp.set_skip_silence(config.skip_silence);
        self.dsp.set_mono(config.mono);
        self.apply_trim();
        self.publish_audio_path();
    }

    /// Fija (o quita) el corte del silencio final de la pista actual según el último cálculo
    /// de `cx-audio-trim` y `skipSilence`.
    fn apply_trim(&self) {
        let (Some(controls), Some(info), Some(path)) = (
            self.controls.as_ref(),
            self.track_info,
            self.current_path.as_ref(),
        ) else {
            return;
        };
        let cut = self
            .trim_points
            .iter()
            .rev()
            .find(|(p, _)| p == path)
            .and_then(|(_, cut)| *cut);
        let end_frame = match (self.dsp_config.skip_silence, cut, info.duration) {
            (true, Some(fraction), Some(duration)) => {
                (fraction * duration.as_secs_f64() * f64::from(info.sample_rate)).round() as u64
            }
            _ => 0,
        };
        controls.set_end_frame(end_frame);
    }

    /// Resultados pendientes del hilo `cx-audio-trim` (sin bloquear).
    fn poll_trim(&mut self) {
        let mut changed = false;
        if let Some(worker) = &self.trim_worker {
            while let Ok((path, cut)) = worker.results.try_recv() {
                self.trim_points.retain(|(p, _)| *p != path);
                self.trim_points.push((path, cut));
                if self.trim_points.len() > MAX_TRIM_POINTS {
                    self.trim_points.remove(0);
                }
                changed = true;
            }
        }
        if changed {
            self.apply_trim();
        }
    }

    /// Tiempo de salida restante de la pista actual (ms), teniendo en cuenta el corte del
    /// silencio final y la velocidad. `None` si la duración es desconocida.
    fn remaining_output_ms(&self) -> Option<u64> {
        let controls = self.controls.as_ref()?;
        let info = self.track_info?;
        let rate = f64::from(info.sample_rate.max(1));
        let end = controls.end_frame();
        let end_frames = if end > 0 {
            end as f64
        } else {
            info.duration?.as_secs_f64() * rate
        };
        let pos = controls.position().as_secs_f64() * rate;
        let speed = f64::from(self.dsp.speed()).max(0.01);
        Some(((end_frames - pos).max(0.0) / rate / speed * 1000.0) as u64)
    }

    fn stop(&mut self) {
        self.backend.stop();
        self.fading = None;
        self.controls = None;
        self.track_info = None;
        self.eq_tx = None;
        self.current_path = None;
        self.next_path = None;
        self.pending_pause = None;
        self.duration_ms = None;
        self.idle_suspend_at = Some(Instant::now() + IDLE_STREAM_TIMEOUT);
        if self.status != PlayerStatus::Stopped {
            self.set_status(PlayerStatus::Stopped);
        }
        self.publish_audio_path();
    }

    /// Comprueba (en el hilo de control) si el dispositivo sigue presente y si cambió el predeterminado.
    fn poll_devices(&mut self) {
        let Some(snapshot) = self.device_monitor.as_ref().and_then(DeviceMonitor::latest) else {
            return;
        };
        let current = self.backend.output_device_name();

        if let Some(name) = current.as_deref() {
            if snapshot.available.iter().any(|d| d == name) {
                self.device_lost = false;
            } else if !self.device_lost {
                self.device_lost = true;
                self.emit(EngineEvent::DeviceLost {
                    device: Some(name.to_string()),
                });
            }
        }

        // Si el usuario eligió un dispositivo concreto y este vuelve a aparecer tras desconectarse,
        // reabrimos automáticamente la salida en la posición actual.
        if self.device_lost {
            if let Some(req) = self.requested_device.clone() {
                if snapshot.available.iter().any(|d| d == &req)
                    && self.set_device(Some(req.clone()))
                {
                    self.device_lost = false;
                    self.emit(EngineEvent::DeviceChanged { device: Some(req) });
                    return;
                }
            }
        }

        let previous = self.last_default.replace(snapshot.default.clone());
        let default_changed = matches!(&previous, Some(prev) if *prev != snapshot.default);
        let recover_default =
            self.device_lost && self.follow_default && self.requested_device.is_none();
        if (!default_changed && !recover_default)
            || !self.follow_default
            || self.requested_device.is_some()
        {
            return;
        }
        let Some(new_default) = snapshot.default else {
            return;
        };
        if current.as_deref() == Some(new_default.as_str()) && !self.device_lost {
            return;
        }
        if self.set_device(None) {
            self.device_lost = false;
            self.emit(EngineEvent::DeviceChanged {
                device: Some(new_default),
            });
        }
    }

    /// Calcula la ruta de audio actual (hilo de control).
    fn build_audio_path(&self) -> AudioPathInfo {
        let output = self.backend.output_info();
        let track = self.track_info.filter(|_| self.controls.is_some());
        let Some(info) = track else {
            return AudioPathInfo {
                output_device: output.device,
                output_sample_rate: output.sample_rate,
                output_channels: output.channels,
                ..AudioPathInfo::default()
            };
        };

        let mut stages = Vec::with_capacity(7);
        let codec = info.codec.map(str::to_ascii_uppercase);
        let mut decoder_detail = codec.clone().unwrap_or_else(|| "Desconocido".to_string());
        if let Some(bits) = info.bits_per_sample {
            decoder_detail.push_str(&format!(" {bits} bit"));
        }
        decoder_detail.push_str(&format!(
            " / {} · {}",
            format_khz(info.sample_rate),
            format_channels(info.channels)
        ));
        stages.push(AudioPathStage {
            label: "Decodificador".into(),
            detail: decoder_detail,
            active: true,
        });

        let resampled = output.sample_rate.is_some_and(|r| r != info.sample_rate);
        let remixed = output.channels.is_some_and(|c| c != info.channels);
        if resampled || remixed {
            let out_rate = output.sample_rate.unwrap_or(info.sample_rate);
            let out_channels = output.channels.unwrap_or(info.channels);
            stages.push(AudioPathStage {
                label: "Remuestreo".into(),
                detail: format!(
                    "{} {} → {} {}",
                    format_khz(info.sample_rate),
                    format_channels(info.channels),
                    format_khz(out_rate),
                    format_channels(out_channels)
                ),
                active: true,
            });
        }

        let speed = self.dsp.speed();
        let speed_active = (speed - 1.0).abs() >= 1e-4;
        stages.push(AudioPathStage {
            label: "Velocidad".into(),
            detail: if speed_active {
                format!(
                    "{speed:.2}× · {}",
                    if self.dsp.preserve_pitch() {
                        "conserva el tono"
                    } else {
                        "remuestreo (cambia el tono)"
                    }
                )
            } else {
                "1.00×".into()
            },
            active: speed_active,
        });

        let rg_linear = self
            .controls
            .as_ref()
            .map_or(1.0, |c| c.replay_gain_linear());
        let rg_active = self.replay_gain_enabled && (rg_linear - 1.0).abs() > 1e-6;
        stages.push(AudioPathStage {
            label: "ReplayGain".into(),
            detail: if self.replay_gain_enabled {
                format!("{:+.1} dB", 20.0 * rg_linear.max(f32::MIN_POSITIVE).log10())
            } else {
                "Desactivado".into()
            },
            active: rg_active,
        });

        let eq_active = self.dsp.eq_enabled();
        stages.push(AudioPathStage {
            label: "Ecualizador".into(),
            detail: if eq_active {
                format!(
                    "{} bandas · preamp {:+.1} dB",
                    self.eq.len, self.eq.preamp_db
                )
            } else {
                "Desactivado".into()
            },
            active: eq_active,
        });

        let mono = self.dsp.mono();
        stages.push(AudioPathStage {
            label: "Mono".into(),
            detail: if mono { "L+R" } else { "Desactivado" }.into(),
            active: mono,
        });

        let crossfade_ms = self.dsp_config.crossfade_ms;
        let crossfade_active = crossfade_ms > 0;
        stages.push(AudioPathStage {
            label: "Crossfade".into(),
            detail: if crossfade_active {
                let mut detail = format!("{:.1} s", f64::from(crossfade_ms) / 1000.0);
                if self.dsp_config.crossfade_on_manual_skip {
                    detail.push_str(" · también al saltar");
                }
                detail
            } else {
                "Desactivado".into()
            },
            active: crossfade_active,
        });

        let volume_active = self.volume < 1.0;
        stages.push(AudioPathStage {
            label: "Volumen".into(),
            detail: format!("{:.0} %", self.volume * 100.0),
            active: volume_active,
        });

        let mut output_detail = output.device.clone().unwrap_or_else(|| "Salida".into());
        if let Some(host) = &output.host {
            output_detail.push_str(&format!(" · {host}"));
        }
        if let Some(rate) = output.sample_rate {
            output_detail.push_str(&format!(" {}", format_khz(rate)));
        }
        if let Some(channels) = output.channels {
            output_detail.push_str(&format!(" · {}", format_channels(channels)));
        }
        stages.push(AudioPathStage {
            label: "Salida".into(),
            detail: output_detail,
            active: true,
        });

        let processing =
            rg_active || eq_active || mono || volume_active || speed_active || crossfade_active;
        AudioPathInfo {
            track_id: None,
            source_codec: codec,
            source_sample_rate: Some(info.sample_rate),
            source_bit_depth: info.bits_per_sample,
            source_channels: Some(info.channels),
            output_device: output.device,
            output_sample_rate: output.sample_rate,
            output_channels: output.channels,
            bit_perfect: output.sample_rate.is_some() && !resampled && !remixed && !processing,
            stages,
        }
    }

    /// Publica la ruta de audio para `AudioEngine::audio_path_snapshot` (hilo de control).
    fn publish_audio_path(&mut self) {
        let info = self.build_audio_path();
        match self.audio_path.lock() {
            Ok(mut slot) => *slot = info,
            Err(poisoned) => *poisoned.into_inner() = info,
        }
    }

    fn tick(&mut self) {
        self.backend.service();
        if self.eq_pending {
            self.flush_eq();
        }
        if self.trim_worker.is_some() {
            self.poll_trim();
        }
        if self
            .fading
            .as_ref()
            .is_some_and(|(_, until)| Instant::now() >= *until)
        {
            self.fading = None;
        }

        // Solo compara instantáneas ya enumeradas por `cx-audio-devices` (no bloquea).
        self.poll_devices();

        if let Some(deadline) = self.pending_pause {
            if Instant::now() >= deadline {
                self.pending_pause = None;
                self.backend.pause();
            }
        }

        if let Some(deadline) = self.sleep_deadline {
            if Instant::now() >= deadline {
                self.sleep_deadline = None;
                self.pause();
            }
        }

        if self.status == PlayerStatus::Stopped {
            if let Some(deadline) = self.idle_suspend_at {
                if Instant::now() >= deadline {
                    self.idle_suspend_at = None;
                    self.backend.suspend_idle();
                }
            }
        }

        if self.status != PlayerStatus::Playing {
            return;
        }

        if self.ab_loop.active {
            if let (Some(start_ms), Some(end_ms)) = (self.ab_loop.start_ms, self.ab_loop.end_ms) {
                if end_ms > start_ms {
                    let pos_ms = self
                        .controls
                        .as_ref()
                        .map(|c| c.position().as_millis().min(u128::from(u64::MAX)) as u64)
                        .unwrap_or(0);
                    if pos_ms >= end_ms {
                        self.seek(Duration::from_millis(start_ms));
                        return;
                    }
                }
            }
        }

        let finished = self
            .controls
            .as_ref()
            .is_some_and(|controls| controls.is_finished());

        // Crossfade automático: a la pista le quedan ≤ crossfadeMs y hay siguiente precargada.
        let crossfade_ms = self.dsp_config.crossfade_ms;
        if !finished && crossfade_ms > 0 && self.next_path.is_some() {
            if let Some(remaining) = self.remaining_output_ms() {
                if remaining <= u64::from(crossfade_ms) {
                    if let Some(next_path) = self.next_path.take() {
                        let fade = u32::try_from(remaining).unwrap_or(crossfade_ms).max(1);
                        self.transition_to_next(next_path, fade);
                        return;
                    }
                }
            }
        }

        if finished {
            if let Some(next_path) = self.next_path.take() {
                self.transition_to_next(next_path, 0);
            } else {
                self.emit_position();
                self.emit(EngineEvent::TrackEnded);
                self.stop();
            }
        } else if Instant::now() >= self.next_position {
            self.emit_position();
        }
    }
}
