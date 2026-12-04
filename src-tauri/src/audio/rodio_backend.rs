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

use super::backend::{
    AudioBackend, DeviceProbe, DeviceSnapshot, OutputInfo, PlaybackControls, TrackInfo,
};
use super::dsp::DspLink;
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

/// Enumera los dispositivos de salida y el predeterminado (lento en WASAPI: hilo monitor).
fn snapshot_devices() -> Option<DeviceSnapshot> {
    let host = rodio::cpal::default_host();
    let devices = host.output_devices().ok()?;
    let available = devices
        .filter_map(|d| d.name().ok())
        .filter(|n| !n.trim().is_empty())
        .collect();
    let default = host.default_output_device().and_then(|d| d.name().ok());
    Some(DeviceSnapshot { available, default })
}

pub struct RodioBackend {
    _stream: OutputStream,
    handle: OutputStreamHandle,
    sink: Option<Sink>,
    /// Pista saliente de un crossfade: sigue sonando (mezclada por `rodio`) hasta acabar su fundido.
    fading: Option<Sink>,
    volume: f32,
    output: OutputInfo,
}

/// Configuración de salida por defecto del dispositivo (la que usa `rodio` al abrirlo).
fn device_output_info(device: &rodio::cpal::Device, host_name: &str) -> OutputInfo {
    let config = device.default_output_config().ok();
    OutputInfo {
        device: device.name().ok(),
        host: Some(host_name.to_string()),
        sample_rate: config.as_ref().map(|c| c.sample_rate().0),
        channels: config.as_ref().map(|c| c.channels()),
    }
}

impl RodioBackend {
    /// Abre el dispositivo de salida por defecto.
    pub fn new() -> AppResult<Self> {
        let (stream, handle, output) = Self::open_stream(None)?;
        Ok(Self {
            _stream: stream,
            handle,
            sink: None,
            fading: None,
            volume: 1.0,
            output,
        })
    }

    fn open_stream(
        device_name: Option<&str>,
    ) -> AppResult<(OutputStream, OutputStreamHandle, OutputInfo)> {
        let host = rodio::cpal::default_host();
        let host_name = host.id().name();
        match device_name.map(str::trim).filter(|s| !s.is_empty()) {
            None => {
                if let Some(device) = host.default_output_device() {
                    if let Ok((stream, handle)) = OutputStream::try_from_device(&device) {
                        return Ok((stream, handle, device_output_info(&device, host_name)));
                    }
                }
                let (stream, handle) = OutputStream::try_default().map_err(|e| {
                    AppError::Audio(format!("No se pudo abrir el dispositivo de audio: {e}"))
                })?;
                let output = OutputInfo {
                    host: Some(host_name.to_string()),
                    ..OutputInfo::default()
                };
                Ok((stream, handle, output))
            }
            Some(target) => {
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
                let (stream, handle) = OutputStream::try_from_device(&matched).map_err(|e| {
                    AppError::Audio(format!(
                        "No se pudo abrir el dispositivo de audio '{target}': {e}"
                    ))
                })?;
                Ok((stream, handle, device_output_info(&matched, host_name)))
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
        dsp: DspLink,
    ) -> AppResult<TrackInfo> {
        self.stop();
        let (source, info) = build_track_source(path, controls, tap, dsp)?;
        let sink = Sink::try_new(&self.handle)
            .map_err(|e| AppError::Audio(format!("No se pudo crear el sink de audio: {e}")))?;
        sink.set_volume(self.volume);
        sink.append(source);
        sink.play();
        self.sink = Some(sink);
        Ok(info)
    }

    fn load_crossfade(
        &mut self,
        path: &Path,
        controls: Arc<PlaybackControls>,
        tap: TapSink,
        dsp: DspLink,
    ) -> AppResult<TrackInfo> {
        let (source, info) = build_track_source(path, controls, tap, dsp)?;
        let sink = Sink::try_new(&self.handle)
            .map_err(|e| AppError::Audio(format!("No se pudo crear el sink de audio: {e}")))?;
        sink.set_volume(self.volume);
        sink.append(source);
        sink.play();
        if let Some(old) = self.fading.take() {
            old.stop();
        }
        // La pista anterior sigue en su propio sink: el mezclador de `rodio` suma ambas.
        self.fading = self.sink.replace(sink);
        Ok(info)
    }

    fn play(&mut self) {
        if let Some(sink) = &self.sink {
            sink.play();
        }
        if let Some(sink) = &self.fading {
            sink.play();
        }
    }

    fn pause(&mut self) {
        if let Some(sink) = &self.sink {
            sink.pause();
        }
        if let Some(sink) = &self.fading {
            sink.pause();
        }
    }

    fn stop(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        if let Some(sink) = self.fading.take() {
            sink.stop();
        }
    }

    fn service(&mut self) {
        if self.fading.as_ref().is_some_and(Sink::empty) {
            self.fading = None;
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
        if let Some(sink) = &self.fading {
            sink.set_volume(volume);
        }
    }

    fn set_device(&mut self, device_name: Option<&str>) -> AppResult<()> {
        let (stream, handle, output) = Self::open_stream(device_name)?;
        self.stop();
        self._stream = stream;
        self.handle = handle;
        self.output = output;
        Ok(())
    }

    fn output_info(&self) -> OutputInfo {
        self.output.clone()
    }

    fn output_device_name(&self) -> Option<String> {
        self.output.device.clone()
    }

    fn device_probe(&self) -> Option<DeviceProbe> {
        Some(Arc::new(snapshot_devices))
    }
}
