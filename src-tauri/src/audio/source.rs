//! Fuentes de audio: decodificación, rampa de fade + posición (`ControlledSource`)
//! y tap lock-free de muestras para el analizador (`SampleTap`).
//!
//! Todo lo que hay en `Iterator::next` corre en el callback de audio: sin locks,
//! sin alocaciones y sin pánicos.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ringbuf::traits::Producer;
use ringbuf::HeapProd;
use rodio::source::{SamplesConverter, SeekError};
use rodio::{Decoder, Source};

use crate::error::{AppError, AppResult};

use super::backend::{PlaybackControls, TrackInfo, FADE_DURATION};
use super::symphonia_source::SymphoniaSource;

/// Fuente decodificada desde disco convertida a `f32`.
///
/// FLAC, OGG (Vorbis y Opus), OPUS, M4A/AAC y MP3 usan el decodificador propio
/// (`SymphoniaSource`), con seek exacto y duración correcta; el resto (p. ej. WAV) usa `rodio`.
pub enum DecodedSource {
    Symphonia(SymphoniaSource),
    Rodio(SamplesConverter<Decoder<BufReader<File>>, f32>),
}

impl Iterator for DecodedSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        match self {
            Self::Symphonia(s) => s.next(),
            Self::Rodio(s) => s.next(),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Symphonia(s) => s.size_hint(),
            Self::Rodio(s) => s.size_hint(),
        }
    }
}

impl Source for DecodedSource {
    fn current_frame_len(&self) -> Option<usize> {
        match self {
            Self::Symphonia(s) => s.current_frame_len(),
            Self::Rodio(s) => s.current_frame_len(),
        }
    }

    fn channels(&self) -> u16 {
        match self {
            Self::Symphonia(s) => s.channels(),
            Self::Rodio(s) => s.channels(),
        }
    }

    fn sample_rate(&self) -> u32 {
        match self {
            Self::Symphonia(s) => s.sample_rate(),
            Self::Rodio(s) => s.sample_rate(),
        }
    }

    fn total_duration(&self) -> Option<Duration> {
        match self {
            Self::Symphonia(s) => s.total_duration(),
            Self::Rodio(s) => s.total_duration(),
        }
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        match self {
            Self::Symphonia(s) => s.try_seek(pos),
            Self::Rodio(s) => s.try_seek(pos),
        }
    }
}

/// Cadena completa que se entrega al dispositivo de salida.
pub type TrackSource = SampleTap<ControlledSource<DecodedSource>>;

/// Extensiones que decodifica `SymphoniaSource`.
const SYMPHONIA_EXTENSIONS: [&str; 8] = ["flac", "ogg", "oga", "opus", "m4a", "mp4", "aac", "mp3"];

/// Abre y decodifica `path` sin pánicos ante archivos inaccesibles o corruptos.
pub fn decode_file(path: &Path) -> AppResult<DecodedSource> {
    let uses_symphonia = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| SYMPHONIA_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()));
    if uses_symphonia {
        // Si symphonia no reconoce el archivo, se intenta con rodio como respaldo.
        if let Ok(source) = SymphoniaSource::open(path) {
            return Ok(DecodedSource::Symphonia(source));
        }
    }

    let file = File::open(path)
        .map_err(|e| AppError::Io(format!("No se pudo abrir {}: {e}", path.display())))?;
    let decoder = Decoder::new(BufReader::new(file))
        .map_err(|e| AppError::Audio(format!("No se pudo decodificar {}: {e}", path.display())))?;
    Ok(DecodedSource::Rodio(decoder.convert_samples::<f32>()))
}

/// Construye la cadena `Decoder -> ControlledSource -> SampleTap` para `path`.
pub fn build_track_source(
    path: &Path,
    controls: Arc<PlaybackControls>,
    tap: TapSink,
) -> AppResult<(TrackSource, TrackInfo)> {
    let decoded = decode_file(path)?;
    let info = TrackInfo {
        duration: decoded.total_duration(),
        sample_rate: decoded.sample_rate(),
        channels: decoded.channels(),
    };
    if info.sample_rate == 0 || info.channels == 0 {
        return Err(AppError::Audio(format!(
            "Formato de audio inválido en {}",
            path.display()
        )));
    }
    let source = SampleTap::new(ControlledSource::new(decoded, controls), tap);
    Ok((source, info))
}

/// Adaptador que aplica la rampa de fade, cuenta frames (posición) y marca el fin de pista.
pub struct ControlledSource<S> {
    inner: S,
    controls: Arc<PlaybackControls>,
    gain: f32,
    gain_step: f32,
    channels: u16,
    channel_idx: u16,
    frames: u64,
}

impl<S> ControlledSource<S>
where
    S: Source<Item = f32>,
{
    pub fn new(inner: S, controls: Arc<PlaybackControls>) -> Self {
        let rate = inner.sample_rate().max(1);
        let fade_frames = (FADE_DURATION.as_secs_f32() * rate as f32).max(1.0);
        controls.set_sample_rate(rate);
        controls.store_frames(0);
        controls.set_finished(false);
        Self {
            channels: inner.channels().max(1),
            inner,
            gain: controls.gain_target(),
            controls,
            gain_step: 1.0 / fade_frames,
            channel_idx: 0,
            frames: 0,
        }
    }

    /// Ganancia actual de la rampa (útil para diagnóstico y tests).
    pub fn current_gain(&self) -> f32 {
        self.gain
    }

    #[inline]
    fn advance_gain(&mut self) {
        let target = self.controls.gain_target();
        if self.gain < target {
            self.gain = (self.gain + self.gain_step).min(target);
        } else if self.gain > target {
            self.gain = (self.gain - self.gain_step).max(target);
        }
    }
}

impl<S> Iterator for ControlledSource<S>
where
    S: Source<Item = f32>,
{
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let Some(sample) = self.inner.next() else {
            self.controls.set_finished(true);
            return None;
        };
        if self.channel_idx == 0 {
            self.channels = self.inner.channels().max(1);
            self.advance_gain();
        }
        self.channel_idx += 1;
        if self.channel_idx >= self.channels {
            self.channel_idx = 0;
            self.frames += 1;
            self.controls.store_frames(self.frames);
        }
        let rg = self.controls.replay_gain_linear();
        let scaled = sample * self.gain * rg;
        Some(scaled.clamp(-1.0, 1.0))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S> Source for ControlledSource<S>
where
    S: Source<Item = f32>,
{
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }

    fn channels(&self) -> u16 {
        self.inner.channels()
    }

    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)?;
        let rate = self.inner.sample_rate().max(1);
        self.frames = (pos.as_secs_f64() * f64::from(rate)).round() as u64;
        self.channel_idx = 0;
        self.controls.set_sample_rate(rate);
        self.controls.store_frames(self.frames);
        self.controls.set_finished(false);
        Ok(())
    }
}

/// Destino del tap: productor SPSC + bandera de habilitación del visualizador.
pub struct TapSink {
    producer: Option<HeapProd<f32>>,
    enabled: Arc<AtomicBool>,
}

impl TapSink {
    pub fn new(producer: HeapProd<f32>, enabled: Arc<AtomicBool>) -> Self {
        Self {
            producer: Some(producer),
            enabled,
        }
    }

    /// Tap inactivo: no empuja ninguna muestra.
    pub fn disabled() -> Self {
        Self {
            producer: None,
            enabled: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// Adaptador que copia cada muestra `f32` al ring buffer con `try_push` (nunca bloquea).
///
/// Si el consumidor (analizador FFT, WP14) va atrasado, las muestras sobrantes se descartan.
pub struct SampleTap<S> {
    inner: S,
    sink: TapSink,
}

impl<S> SampleTap<S>
where
    S: Source<Item = f32>,
{
    pub fn new(inner: S, sink: TapSink) -> Self {
        Self { inner, sink }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }
}

impl<S> Iterator for SampleTap<S>
where
    S: Source<Item = f32>,
{
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let sample = self.inner.next()?;
        if let Some(producer) = self.sink.producer.as_mut() {
            if self.sink.enabled.load(Ordering::Relaxed) {
                // Ring lleno => se descarta la muestra; jamás se bloquea el callback.
                let _ = producer.try_push(sample);
            }
        }
        Some(sample)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S> Source for SampleTap<S>
where
    S: Source<Item = f32>,
{
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }

    fn channels(&self) -> u16 {
        self.inner.channels()
    }

    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod format_tests {
    use super::*;
    use rodio::Source;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    /// Cada formato debe decodificar, informar su duración y permitir seek en ambos sentidos.
    fn assert_decodes_and_seeks(name: &str) {
        let mut source = decode_file(&fixture(name)).expect("debe decodificar");
        let duration = source.total_duration().expect("debe informar duración");
        assert!(
            (1_850..=2_150).contains(&(duration.as_millis() as i64)),
            "{name}: duración inesperada {duration:?}"
        );

        let rate = u64::from(source.sample_rate()) * u64::from(source.channels());
        source
            .try_seek(Duration::from_millis(1_500))
            .unwrap_or_else(|e| panic!("{name}: seek adelante falló: {e}"));
        let remaining = source.by_ref().count() as u64;
        // Quedan ~0,5 s de audio tras saltar a 1,5 s (tolerancia por el tamaño del paquete).
        assert!(
            remaining > rate * 2 / 10 && remaining < rate * 8 / 10,
            "{name}: muestras restantes {remaining}"
        );
    }

    #[test]
    fn flac_decodes_and_supports_seek() {
        assert_decodes_and_seeks("tone.flac");
    }

    #[test]
    fn ogg_vorbis_decodes_and_supports_seek() {
        assert_decodes_and_seeks("tone.ogg");
    }

    #[test]
    fn mp3_decodes_and_supports_seek() {
        assert_decodes_and_seeks("tone.mp3");
    }

    #[test]
    fn m4a_aac_decodes_and_supports_seek() {
        assert_decodes_and_seeks("tone.m4a");
    }

    #[test]
    fn opus_decodes_and_supports_seek() {
        assert_decodes_and_seeks("tone.opus");

        let mut source = decode_file(&fixture("tone.opus")).expect("debe decodificar opus");
        assert_eq!(source.sample_rate(), 48_000);
        assert_eq!(source.channels(), 2);

        // Verificar que la decodificación completa respeta `pre_skip` (~2,0 s = 192 000 muestras estéreo).
        let total_samples = source.by_ref().count() as u64;
        let rate = u64::from(source.sample_rate()) * u64::from(source.channels());
        assert!(
            total_samples > rate * 19 / 10 && total_samples < rate * 21 / 10,
            "opus muestras totales inesperadas: {total_samples}"
        );

        // Avanzar y buscar hacia atrás para verificar pre-roll y seek exacto en ambos sentidos.
        let mut source = decode_file(&fixture("tone.opus")).expect("debe decodificar opus");
        let _ = source.by_ref().take(24_000).count();
        source
            .try_seek(Duration::from_millis(200))
            .expect("seek atrás en opus");
        let remaining = source.by_ref().count() as u64;
        // Quedan ~1,8 s de audio tras volver a 200 ms.
        assert!(
            remaining > rate * 15 / 10 && remaining < rate * 20 / 10,
            "opus seek atrás: muestras restantes {remaining}"
        );
    }

    #[test]
    fn opus_with_ogg_extension_decodes_and_corrupt_opus_returns_audio_error() {
        let dir = std::env::temp_dir().join(format!(
            "cx_opus_ext_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("crear dir temporal");

        // Un archivo `.ogg` que contiene una pista Ogg Opus debe decodificarse normalmente.
        let ogg_opus = dir.join("stream.ogg");
        std::fs::copy(fixture("tone.opus"), &ogg_opus).expect("copiar fixture opus como .ogg");
        let mut source =
            decode_file(&ogg_opus).expect("debe decodificar Ogg Opus con extensión .ogg");
        assert_eq!(source.sample_rate(), 48_000);
        let dur = source.total_duration().expect("debe informar duración");
        assert!((1_850..=2_150).contains(&(dur.as_millis() as i64)));
        assert!(source.next().is_some());

        // Un archivo `.opus` corrupto debe fallar limpiamente con AppError::Audio (sin pánico).
        let corrupt = dir.join("corrupt.opus");
        std::fs::write(&corrupt, b"OggS_CORRUPT_NOT_VALID_OPUS_DATA_123456")
            .expect("escribir corrupto");
        let err = decode_file(&corrupt)
            .err()
            .expect("debe fallar en archivo corrupto");
        assert!(
            matches!(err, AppError::Audio(_)),
            "se esperaba AppError::Audio, fue {err:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flac_seek_backwards_after_playing() {
        let mut source = decode_file(&fixture("tone.flac")).expect("debe decodificar");
        let _ = source.by_ref().take(10_000).count();
        source
            .try_seek(Duration::from_millis(200))
            .expect("seek atrás");
        let remaining = source.by_ref().count() as u64;
        let rate = u64::from(source.sample_rate()) * u64::from(source.channels());
        assert!(remaining > rate * 15 / 10, "restantes {remaining}");
    }
}
