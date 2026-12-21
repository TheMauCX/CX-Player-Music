//! Backend MVP sobre `rodio` (`OutputStream` + `Sink`).
//!
//! `OutputStream` no es `Send` en todas las plataformas: esta estructura se crea y se
//! destruye exclusivamente dentro del hilo de audio dedicado.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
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
use super::source::{build_stream_source, build_track_source, TapSink};
use super::stream_buffer::StreamBuffer;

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
    stream: Option<(OutputStream, OutputStreamHandle)>,
    device_name: Option<String>,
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
            stream: Some((stream, handle)),
            device_name: None,
            sink: None,
            fading: None,
            volume: 1.0,
            output,
        })
    }

    fn ensure_stream(&mut self) -> AppResult<&OutputStreamHandle> {
        if self.stream.is_none() {
            let (stream, handle, output) = Self::open_stream(self.device_name.as_deref())?;
            self.output = output;
            self.stream = Some((stream, handle));
        }
        // Acabamos de garantizar que `self.stream` es `Some`.
        match self.stream.as_ref() {
            Some((_, handle)) => Ok(handle),
            None => Err(AppError::Audio(
                "No se pudo inicializar el stream de audio".into(),
            )),
        }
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
        let volume = self.volume;
        let handle = self.ensure_stream()?;
        let sink = Sink::try_new(handle)
            .map_err(|e| AppError::Audio(format!("No se pudo crear el sink de audio: {e}")))?;
        sink.set_volume(volume);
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
        let volume = self.volume;
        let handle = self.ensure_stream()?;
        let sink = Sink::try_new(handle)
            .map_err(|e| AppError::Audio(format!("No se pudo crear el sink de audio: {e}")))?;
        sink.set_volume(volume);
        sink.append(source);
        sink.play();
        if let Some(old) = self.fading.take() {
            old.stop();
        }
        // La pista anterior sigue en su propio sink: el mezclador de `rodio` suma ambas.
        self.fading = self.sink.replace(sink);
        Ok(info)
    }

    fn load_stream(
        &mut self,
        buffer: Arc<StreamBuffer>,
        ext_hint: Option<&str>,
        duration_hint: Option<Duration>,
        controls: Arc<PlaybackControls>,
        tap: TapSink,
        dsp: DspLink,
    ) -> AppResult<TrackInfo> {
        let (source, info) =
            build_stream_source(buffer, ext_hint, duration_hint, controls, tap, dsp)?;
        let volume = self.volume;
        let handle = self.ensure_stream()?;
        let sink = Sink::try_new(handle)
            .map_err(|e| AppError::Audio(format!("No se pudo crear el sink de audio: {e}")))?;
        sink.set_volume(volume);
        sink.append(source);
        sink.play();
        self.stop();
        self.sink = Some(sink);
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

    fn suspend_idle(&mut self) {
        if self.sink.is_none() && self.fading.is_none() {
            self.stream = None;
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
        let normalized = device_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let (stream, handle, output) = Self::open_stream(normalized.as_deref())?;
        self.stop();
        self.device_name = normalized;
        self.stream = Some((stream, handle));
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

    fn uses_os_device_events(&self) -> bool {
        cfg!(target_os = "windows")
    }
}

/// Suscriptor COM a eventos de cambio de dispositivos WASAPI en Windows (`IMMNotificationClient`).
/// Elimina el sondeo periódico de 1 s en `cx-audio-devices` manteniendo detección instantánea.
#[cfg(target_os = "windows")]
pub(super) struct OsDeviceNotifier {
    enumerator: windows::Win32::Media::Audio::IMMDeviceEnumerator,
    client: windows::Win32::Media::Audio::IMMNotificationClient,
    com_initialized: bool,
}

#[cfg(target_os = "windows")]
impl Drop for OsDeviceNotifier {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.client);
            if self.com_initialized {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(target_os = "windows")]
#[windows_core::implement(windows::Win32::Media::Audio::IMMNotificationClient)]
struct WasapiNotificationClient {
    on_change: Sender<super::engine::DeviceWake>,
    pending: Arc<AtomicBool>,
}

#[cfg(target_os = "windows")]
impl WasapiNotificationClient {
    fn signal(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            let _ = self.on_change.send(super::engine::DeviceWake::Changed);
        }
    }
}

#[cfg(target_os = "windows")]
impl windows::Win32::Media::Audio::IMMNotificationClient_Impl for WasapiNotificationClient_Impl {
    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &windows_core::PCWSTR,
        _dwnewstate: windows::Win32::Media::Audio::DEVICE_STATE,
    ) -> windows_core::Result<()> {
        self.signal();
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &windows_core::PCWSTR) -> windows_core::Result<()> {
        self.signal();
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &windows_core::PCWSTR) -> windows_core::Result<()> {
        self.signal();
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: windows::Win32::Media::Audio::EDataFlow,
        _role: windows::Win32::Media::Audio::ERole,
        _pwstrdefaultdeviceid: &windows_core::PCWSTR,
    ) -> windows_core::Result<()> {
        if flow == windows::Win32::Media::Audio::eRender {
            self.signal();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &windows_core::PCWSTR,
        _key: &windows::Win32::Foundation::PROPERTYKEY,
    ) -> windows_core::Result<()> {
        Ok(())
    }
}

#[cfg(target_os = "windows")]
pub(super) fn register_os_device_notifier(
    on_change: Sender<super::engine::DeviceWake>,
    pending: Arc<AtomicBool>,
) -> Option<OsDeviceNotifier> {
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::Media::Audio::{
        IMMDeviceEnumerator, IMMNotificationClient, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let com_initialized = hr.is_ok();
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            return None;
        }
        let Ok(enumerator): windows_core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            if com_initialized {
                windows::Win32::System::Com::CoUninitialize();
            }
            return None;
        };
        let client: IMMNotificationClient = WasapiNotificationClient { on_change, pending }.into();
        if enumerator
            .RegisterEndpointNotificationCallback(&client)
            .is_err()
        {
            if com_initialized {
                windows::Win32::System::Com::CoUninitialize();
            }
            return None;
        }
        Some(OsDeviceNotifier {
            enumerator,
            client,
            com_initialized,
        })
    }
}
