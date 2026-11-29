//! Motor de reproducción de audio en hilo dedicado.
//!
//! El hilo `cx-audio` posee el backend (`OutputStream`/`Sink` no son `Send`) y se controla
//! exclusivamente con [`AudioCommand`] por un canal. Publica [`EngineEvent`] por otro canal
//! y entrega a WP14 un consumidor SPSC de muestras ([`TapStream`]) por cada pista cargada.
//! Nunca toca SQLite ni hace `lock()` en la ruta caliente de audio.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ringbuf::traits::Split;
use ringbuf::{HeapCons, HeapRb};

use crate::error::{AppError, AppResult, ErrorCode};
use crate::state::{AbLoop, PlayerErrorEvent, PlayerPositionEvent, PlayerStateEvent, PlayerStatus};

use super::backend::{AudioBackend, PlaybackControls, FADE_DURATION};
use super::rodio_backend::RodioBackend;
use super::source::TapSink;

/// Frecuencia de `Position` mientras se reproduce (4 Hz, contrato `player://position`).
pub const POSITION_INTERVAL: Duration = Duration::from_millis(250);
/// Periodo de servicio mientras hay audio activo (detección de fin de pista).
const ACTIVE_TICK: Duration = Duration::from_millis(50);
/// Espera máxima en reposo.
const IDLE_TICK: Duration = Duration::from_millis(500);
/// Capacidad del ring buffer del tap (muestras intercaladas, ~185 ms a 44.1 kHz estéreo).
pub const TAP_CAPACITY: usize = 16_384;

/// Órdenes aceptadas por el hilo de audio.
#[derive(Debug, Clone, PartialEq)]
pub enum AudioCommand {
    Play(PathBuf),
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
                EngineLoop::new(backend, evt_tx, tap_tx, thread_tap_enabled).run(&cmd_rx);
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
                thread: Some(thread),
            },
            EngineChannels {
                events: evt_rx,
                taps: tap_rx,
            },
        ))
    }

    /// Envía una orden al hilo de audio (no bloquea).
    pub fn send(&self, command: AudioCommand) -> AppResult<()> {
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

/// Estado propio del hilo de audio.
struct EngineLoop<B: AudioBackend> {
    backend: B,
    events: Sender<EngineEvent>,
    taps: Sender<TapStream>,
    tap_enabled: Arc<AtomicBool>,
    controls: Option<Arc<PlaybackControls>>,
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
    next_position: Instant,
}

impl<B: AudioBackend> EngineLoop<B> {
    fn new(
        backend: B,
        events: Sender<EngineEvent>,
        taps: Sender<TapStream>,
        tap_enabled: Arc<AtomicBool>,
    ) -> Self {
        Self {
            backend,
            events,
            taps,
            tap_enabled,
            controls: None,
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
            next_position: Instant::now(),
        }
    }

    fn run(mut self, commands: &Receiver<AudioCommand>) {
        loop {
            match commands.recv_timeout(self.next_timeout()) {
                Ok(AudioCommand::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                    self.backend.stop();
                    break;
                }
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.tick();
        }
    }

    fn next_timeout(&self) -> Duration {
        let now = Instant::now();
        let mut timeout = if self.status == PlayerStatus::Playing {
            ACTIVE_TICK.min(self.next_position.saturating_duration_since(now))
        } else {
            IDLE_TICK
        };
        if let Some(deadline) = self.pending_pause {
            timeout = timeout.min(deadline.saturating_duration_since(now));
        }
        if let Some(deadline) = self.sleep_deadline {
            timeout = timeout.min(deadline.saturating_duration_since(now));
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
            AudioCommand::SetDevice(device_name) => self.set_device(device_name),
            AudioCommand::SetSleepTimer(duration) => self.set_sleep_timer(duration),
            AudioCommand::Stop => self.stop(),
            AudioCommand::Shutdown => {}
        }
    }

    fn play(&mut self, path: PathBuf) {
        self.backend.stop();
        self.controls = None;
        self.current_path = None;
        self.pending_pause = None;
        self.duration_ms = None;
        self.set_status(PlayerStatus::Loading);

        let controls = PlaybackControls::new();
        controls.set_replay_gain_db(
            self.replay_gain_enabled,
            self.replay_gain_track_db,
            self.replay_gain_preamp_db,
        );
        let (producer, consumer) = HeapRb::<f32>::new(TAP_CAPACITY).split();
        let tap = TapSink::new(producer, Arc::clone(&self.tap_enabled));

        match self.backend.load(&path, Arc::clone(&controls), tap) {
            Ok(info) => {
                self.current_path = Some(path);
                self.duration_ms = info
                    .duration
                    .and_then(|d| i64::try_from(d.as_millis()).ok());
                self.controls = Some(controls);
                let _ = self.taps.send(TapStream {
                    consumer,
                    sample_rate: info.sample_rate,
                    channels: info.channels,
                });
                self.set_status(PlayerStatus::Playing);
                self.emit_position();
            }
            Err(error) => {
                self.backend.stop();
                self.emit_error(&error);
                self.set_status(PlayerStatus::Stopped);
            }
        }
    }

    fn set_next(&mut self, path: Option<PathBuf>) {
        if let Err(error) = self.backend.preload_next(path.as_deref()) {
            self.emit_error(&error);
        }
        self.next_path = path;
    }

    fn transition_to_next(&mut self, path: PathBuf) {
        self.pending_pause = None;
        let controls = PlaybackControls::new();
        controls.set_replay_gain_db(
            self.replay_gain_enabled,
            self.replay_gain_track_db,
            self.replay_gain_preamp_db,
        );
        let (producer, consumer) = HeapRb::<f32>::new(TAP_CAPACITY).split();
        let tap = TapSink::new(producer, Arc::clone(&self.tap_enabled));

        match self.backend.load(&path, Arc::clone(&controls), tap) {
            Ok(info) => {
                self.current_path = Some(path);
                self.duration_ms = info
                    .duration
                    .and_then(|d| i64::try_from(d.as_millis()).ok());
                self.controls = Some(controls);
                let _ = self.taps.send(TapStream {
                    consumer,
                    sample_rate: info.sample_rate,
                    channels: info.channels,
                });
                self.status = PlayerStatus::Playing;
                self.emit(EngineEvent::TrackTransitioned {
                    duration_ms: self.duration_ms,
                });
                self.emit_state();
                self.emit_position();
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
        // La salida se pausa realmente al terminar la rampa de 80 ms (ver `tick`).
        self.pending_pause = Some(Instant::now() + FADE_DURATION);
        self.set_status(PlayerStatus::Paused);
        self.emit_position();
    }

    fn resume(&mut self) {
        if self.status != PlayerStatus::Paused {
            return;
        }
        if self.pending_pause.take().is_none() {
            self.backend.play();
        }
        if let Some(controls) = &self.controls {
            controls.set_gain_target(1.0);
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
    }

    fn set_replay_gain(&mut self, enabled: bool, track_gain_db: Option<f32>, preamp_db: f32) {
        self.replay_gain_enabled = enabled;
        self.replay_gain_track_db = track_gain_db;
        self.replay_gain_preamp_db = preamp_db;
        if let Some(controls) = &self.controls {
            controls.set_replay_gain_db(enabled, track_gain_db, preamp_db);
        }
    }

    fn set_device(&mut self, device_name: Option<String>) {
        let was_active = matches!(self.status, PlayerStatus::Playing | PlayerStatus::Paused);
        let was_paused = self.status == PlayerStatus::Paused;
        let resume_pos = self
            .controls
            .as_ref()
            .map(|c| c.position())
            .unwrap_or(Duration::ZERO);

        if let Err(error) = self.backend.set_device(device_name.as_deref()) {
            self.emit_error(&error);
            return;
        }

        if was_active {
            if let Some(path) = self.current_path.clone() {
                let controls = PlaybackControls::new();
                controls.set_replay_gain_db(
                    self.replay_gain_enabled,
                    self.replay_gain_track_db,
                    self.replay_gain_preamp_db,
                );
                let (producer, consumer) = HeapRb::<f32>::new(TAP_CAPACITY).split();
                let tap = TapSink::new(producer, Arc::clone(&self.tap_enabled));

                match self.backend.load(&path, Arc::clone(&controls), tap) {
                    Ok(info) => {
                        if resume_pos > Duration::ZERO {
                            let _ = self.backend.seek(resume_pos);
                        }
                        if was_paused {
                            self.backend.pause();
                            controls.set_gain_target(0.0);
                            self.pending_pause = None;
                        }
                        self.controls = Some(controls);
                        let _ = self.taps.send(TapStream {
                            consumer,
                            sample_rate: info.sample_rate,
                            channels: info.channels,
                        });
                    }
                    Err(error) => {
                        self.emit_error(&error);
                        self.stop();
                    }
                }
            }
        }
    }

    fn set_sleep_timer(&mut self, duration: Option<Duration>) {
        self.sleep_deadline = duration.map(|d| Instant::now() + d);
    }

    fn stop(&mut self) {
        self.backend.stop();
        self.controls = None;
        self.current_path = None;
        self.next_path = None;
        self.pending_pause = None;
        self.duration_ms = None;
        if self.status != PlayerStatus::Stopped {
            self.set_status(PlayerStatus::Stopped);
        }
    }

    fn tick(&mut self) {
        self.backend.service();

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
        if finished {
            if let Some(next_path) = self.next_path.take() {
                self.transition_to_next(next_path);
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
