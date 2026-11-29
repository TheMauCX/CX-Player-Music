//! Backend headless: consume la cadena de fuentes a ritmo de reloj sin dispositivo de audio.
//!
//! Sirve para CI (sin tarjeta de sonido) y como respaldo; usa la misma cadena
//! `Decoder -> ControlledSource -> SampleTap` que el backend real.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rodio::Source;

use crate::error::{AppError, AppResult};

use super::backend::{AudioBackend, PlaybackControls, TrackInfo};
use super::source::{build_track_source, TapSink, TrackSource};

pub struct HeadlessBackend {
    source: Option<TrackSource>,
    preloaded_next: Option<PathBuf>,
    device_name: Option<String>,
    playing: bool,
    last_pump: Instant,
    speed: f64,
    volume: f32,
}

impl HeadlessBackend {
    /// `speed` = factor respecto al tiempo real (1.0 = tiempo real).
    pub fn new(speed: f64) -> Self {
        let speed = if speed.is_finite() && speed > 0.0 {
            speed
        } else {
            1.0
        };
        Self {
            source: None,
            preloaded_next: None,
            device_name: None,
            playing: false,
            last_pump: Instant::now(),
            speed,
            volume: 1.0,
        }
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn device_name(&self) -> Option<&str> {
        self.device_name.as_deref()
    }

    /// Consume las muestras correspondientes al tiempo transcurrido desde el último bombeo.
    fn pump(&mut self) {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_pump);
        self.last_pump = now;
        if !self.playing {
            return;
        }
        let Some(source) = self.source.as_mut() else {
            return;
        };
        let per_second = f64::from(source.sample_rate()) * f64::from(source.channels());
        let samples = (elapsed.as_secs_f64() * self.speed * per_second) as u64;
        for _ in 0..samples {
            if source.next().is_none() {
                break;
            }
        }
    }
}

impl Default for HeadlessBackend {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl AudioBackend for HeadlessBackend {
    fn load(
        &mut self,
        path: &Path,
        controls: Arc<PlaybackControls>,
        tap: TapSink,
    ) -> AppResult<TrackInfo> {
        self.stop();
        let (source, info) = build_track_source(path, controls, tap)?;
        self.source = Some(source);
        self.playing = true;
        self.last_pump = Instant::now();
        Ok(info)
    }

    fn play(&mut self) {
        self.last_pump = Instant::now();
        self.playing = true;
    }

    fn pause(&mut self) {
        self.pump();
        self.playing = false;
    }

    fn stop(&mut self) {
        self.source = None;
        self.playing = false;
    }

    fn seek(&mut self, position: Duration) -> AppResult<()> {
        self.pump();
        let source = self
            .source
            .as_mut()
            .ok_or_else(|| AppError::InvalidInput("No hay ninguna pista cargada".into()))?;
        source
            .try_seek(position)
            .map_err(|e| AppError::Audio(format!("No se pudo hacer seek: {e}")))
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }

    fn preload_next(&mut self, path: Option<&Path>) -> AppResult<()> {
        self.preloaded_next = path.map(Path::to_path_buf);
        Ok(())
    }

    fn set_device(&mut self, device_name: Option<&str>) -> AppResult<()> {
        self.device_name = device_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Ok(())
    }

    fn service(&mut self) {
        self.pump();
    }
}
