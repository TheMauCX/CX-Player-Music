//! Backend MVP sobre `rodio` (`OutputStream` + `Sink`).
//!
//! `OutputStream` no es `Send` en todas las plataformas: esta estructura se crea y se
//! destruye exclusivamente dentro del hilo de audio dedicado.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{OutputStream, OutputStreamHandle, Sink};

use crate::error::{AppError, AppResult};
use crate::state::AudioDeviceInfo;

use super::backend::{AudioBackend, PlaybackControls, TrackInfo};
use super::source::{build_track_source, TapSink};

/// Lista los dispositivos de salida de audio disponibles en el sistema.
///
/// En entornos sin tarjeta de sonido (CI headless) o si `cpal` falla, devuelve un vector vacío sin pánico.
pub fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    #[cfg(test)]
    if std::env::var_os("CI").is_some() {
        return Vec::new();
    }

    let host = rodio::cpal::default_host();
    let default_name = host.default_output_device().and_then(|dev| dev.name().ok());

    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for device in devices {
        if let Ok(name) = device.name() {
            if !name.trim().is_empty() {
                let is_default = default_name.as_deref() == Some(name.as_str());
                out.push(AudioDeviceInfo { name, is_default });
            }
        }
    }
    out
}

pub struct RodioBackend {
    _stream: OutputStream,
    handle: OutputStreamHandle,
    sink: Option<Sink>,
    volume: f32,
}

impl RodioBackend {
    /// Abre el dispositivo de salida por defecto.
    pub fn new() -> AppResult<Self> {
        let (stream, handle) = Self::open_stream(None)?;
        Ok(Self {
            _stream: stream,
            handle,
            sink: None,
            volume: 1.0,
        })
    }

    fn open_stream(device_name: Option<&str>) -> AppResult<(OutputStream, OutputStreamHandle)> {
        match device_name.map(str::trim).filter(|s| !s.is_empty()) {
            None => OutputStream::try_default().map_err(|e| {
                AppError::Audio(format!("No se pudo abrir el dispositivo de audio: {e}"))
            }),
            Some(target) => {
                let host = rodio::cpal::default_host();
                let devices = host.output_devices().map_err(|e| {
                    AppError::Audio(format!(
                        "No se pudieron enumerar los dispositivos de audio: {e}"
                    ))
                })?;
                let matched = devices
                    .into_iter()
                    .find(|d| d.name().ok().as_deref() == Some(target))
                    .ok_or_else(|| {
                        AppError::Audio(format!("Dispositivo de audio no encontrado: {target}"))
                    })?;
                OutputStream::try_from_device(&matched).map_err(|e| {
                    AppError::Audio(format!(
                        "No se pudo abrir el dispositivo de audio '{target}': {e}"
                    ))
                })
            }
        }
    }
}

impl AudioBackend for RodioBackend {
    fn load(
        &mut self,
        path: &Path,
        controls: Arc<PlaybackControls>,
        tap: TapSink,
    ) -> AppResult<TrackInfo> {
        self.stop();
        let (source, info) = build_track_source(path, controls, tap)?;
        let sink = Sink::try_new(&self.handle)
            .map_err(|e| AppError::Audio(format!("No se pudo crear el sink de audio: {e}")))?;
        sink.set_volume(self.volume);
        sink.append(source);
        sink.play();
        self.sink = Some(sink);
        Ok(info)
    }

    fn play(&mut self) {
        if let Some(sink) = &self.sink {
            sink.play();
        }
    }

    fn pause(&mut self) {
        if let Some(sink) = &self.sink {
            sink.pause();
        }
    }

    fn stop(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
    }

    fn seek(&mut self, position: Duration) -> AppResult<()> {
        let sink = self
            .sink
            .as_ref()
            .ok_or_else(|| AppError::InvalidInput("No hay ninguna pista cargada".into()))?;
        sink.try_seek(position)
            .map_err(|e| AppError::Audio(format!("No se pudo hacer seek: {e}")))
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        if let Some(sink) = &self.sink {
            sink.set_volume(volume);
        }
    }

    fn set_device(&mut self, device_name: Option<&str>) -> AppResult<()> {
        let (stream, handle) = Self::open_stream(device_name)?;
        self.stop();
        self._stream = stream;
        self.handle = handle;
        Ok(())
    }
}
