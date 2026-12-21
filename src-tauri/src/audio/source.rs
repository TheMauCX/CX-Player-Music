//! Fuentes de audio: decodificación, rampa de fade + posición (`ControlledSource`)
//! y tap lock-free de muestras para el analizador (`SampleTap`).
//!
//! Todo lo que hay en `Iterator::next` corre en el callback de audio: sin locks,
//! sin alocaciones y sin pánicos.

use std::f32::consts::FRAC_PI_2;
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
use super::dsp::{
    DspChain, DspLink, SpeedMode, SpeedProcessor, MAX_DSP_CHANNELS, SILENCE_THRESHOLD,
};
use super::stream_buffer::{open_stream_source, StreamBuffer, StreamPcmSource};
use super::symphonia_source::SymphoniaSource;

/// Fuente decodificada desde disco convertida a `f32`.
///
/// FLAC, OGG (Vorbis y Opus), OPUS, M4A/AAC y MP3 usan el decodificador propio
/// (`SymphoniaSource`), con seek exacto y duración correcta; el resto (p. ej. WAV) usa `rodio`.
pub enum DecodedSource {
    Symphonia(SymphoniaSource),
    Rodio(SamplesConverter<Decoder<BufReader<File>>, f32>),
    Stream(StreamPcmSource),
}

impl Iterator for DecodedSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        match self {
            Self::Symphonia(s) => s.next(),
            Self::Rodio(s) => s.next(),
            Self::Stream(s) => s.next(),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Symphonia(s) => s.size_hint(),
            Self::Rodio(s) => s.size_hint(),
            Self::Stream(s) => s.size_hint(),
        }
    }
}

impl Source for DecodedSource {
    fn current_frame_len(&self) -> Option<usize> {
        match self {
            Self::Symphonia(s) => s.current_frame_len(),
            Self::Rodio(s) => s.current_frame_len(),
            Self::Stream(s) => s.current_frame_len(),
        }
    }

    fn channels(&self) -> u16 {
        match self {
            Self::Symphonia(s) => s.channels(),
            Self::Rodio(s) => s.channels(),
            Self::Stream(s) => s.channels(),
        }
    }

    fn sample_rate(&self) -> u32 {
        match self {
            Self::Symphonia(s) => s.sample_rate(),
            Self::Rodio(s) => s.sample_rate(),
            Self::Stream(s) => s.sample_rate(),
        }
    }

    fn total_duration(&self) -> Option<Duration> {
        match self {
            Self::Symphonia(s) => s.total_duration(),
            Self::Rodio(s) => s.total_duration(),
            Self::Stream(s) => s.total_duration(),
        }
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        match self {
            Self::Symphonia(s) => s.try_seek(pos),
            Self::Rodio(s) => s.try_seek(pos),
            Self::Stream(s) => s.try_seek(pos),
        }
    }
}

impl DecodedSource {
    /// Nombre corto del códec de origen (`flac`, `mp3`, `aac`, `vorbis`, `opus`, `pcm`...).
    pub fn codec_name(&self) -> Option<&'static str> {
        match self {
            Self::Symphonia(s) => s.codec_name(),
            Self::Rodio(_) => None,
            Self::Stream(_) => Some("stream"),
        }
    }

    /// Profundidad de bits de origen, si el contenedor la declara.
    pub fn bits_per_sample(&self) -> Option<u32> {
        match self {
            Self::Symphonia(s) => s.bits_per_sample(),
            Self::Rodio(_) => None,
            Self::Stream(_) => None,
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

/// Códec deducido de la extensión cuando el decodificador no lo informa.
fn codec_from_extension(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "wav" | "wave" => Some("pcm"),
        "flac" => Some("flac"),
        "mp3" => Some("mp3"),
        "ogg" | "oga" => Some("vorbis"),
        "opus" => Some("opus"),
        "m4a" | "mp4" | "aac" => Some("aac"),
        _ => None,
    }
}

/// Construye la cadena `Decoder -> ControlledSource (DSP) -> SampleTap` para `path`.
pub fn build_track_source(
    path: &Path,
    controls: Arc<PlaybackControls>,
    tap: TapSink,
    dsp: DspLink,
) -> AppResult<(TrackSource, TrackInfo)> {
    let decoded = decode_file(path)?;
    let info = TrackInfo {
        duration: decoded.total_duration(),
        sample_rate: decoded.sample_rate(),
        channels: decoded.channels(),
        codec: decoded.codec_name().or_else(|| codec_from_extension(path)),
        bits_per_sample: decoded.bits_per_sample(),
    };
    if info.sample_rate == 0 || info.channels == 0 {
        return Err(AppError::Audio(format!(
            "Formato de audio inválido en {}",
            path.display()
        )));
    }
    let source = SampleTap::new(ControlledSource::with_dsp(decoded, controls, dsp), tap);
    Ok((source, info))
}

/// Construye la cadena `StreamPcmSource -> ControlledSource (DSP) -> SampleTap` para un stream HTTP.
pub fn build_stream_source(
    buffer: Arc<StreamBuffer>,
    ext_hint: Option<&str>,
    duration_hint: Option<Duration>,
    controls: Arc<PlaybackControls>,
    tap: TapSink,
    dsp: DspLink,
) -> AppResult<(TrackSource, TrackInfo)> {
    let (stream_src, info) = open_stream_source(buffer, ext_hint, duration_hint)?;
    let decoded = DecodedSource::Stream(stream_src);
    let source = SampleTap::new(ControlledSource::with_dsp(decoded, controls, dsp), tap);
    Ok((source, info))
}

/// Segundos máximos de silencio inicial que se examinan al construir la fuente.
pub const LEADING_SILENCE_MAX_SECS: u64 = 10;

/// Lee un frame de `inner` en `buf` (rellena con ceros un frame final incompleto).
#[inline]
fn read_frame_into<S: Iterator<Item = f32>>(inner: &mut S, buf: &mut [f32]) -> bool {
    let mut slots = buf.iter_mut();
    let Some(first) = slots.next() else {
        return false;
    };
    match inner.next() {
        Some(s) => *first = s,
        None => return false,
    }
    for slot in slots {
        *slot = inner.next().unwrap_or(0.0);
    }
    true
}

/// Frames a `rate` para `ms` milisegundos.
#[inline]
fn ms_to_frames(ms: u32, rate: u32) -> u64 {
    u64::from(ms) * u64::from(rate) / 1000
}

/// Adaptador que aplica velocidad, DSP (EQ/mono), la rampa de fade, el crossfade, ReplayGain,
/// cuenta frames (posición), recorta silencios y marca el fin de pista.
///
/// Lee un frame completo del decodificador en un array fijo para poder mezclar canales
/// (modo mono) y filtrar por canal sin asignar memoria. Con velocidad 1.0, sin crossfade y sin
/// recorte de silencios, la salida es idéntica muestra a muestra a la de antes del WP43.
pub struct ControlledSource<S> {
    inner: S,
    controls: Arc<PlaybackControls>,
    gain: f32,
    gain_step: f32,
    channels: u16,
    channel_idx: u16,
    frames: u64,
    dsp: DspChain,
    frame: [f32; MAX_DSP_CHANNELS],
    /// Muestras válidas en `frame` (0 = frame no almacenado: más de `MAX_DSP_CHANNELS` canales).
    frame_len: u16,
    rate: u32,
    /// Avance en frames de origen del frame actual (1.0 sin cambio de velocidad).
    advance: f64,
    /// Fracción acumulada de frames de origen (velocidad ≠ 1.0).
    frac: f64,
    speed: SpeedProcessor,
    /// `frame` contiene el primer frame audible encontrado al saltar el silencio inicial.
    primed: bool,
    /// El fundido de salida del crossfade terminó: la fuente acaba en el siguiente frame.
    ended: bool,
    /// Ganancia del crossfade del frame actual.
    xfade: f32,
    xin_total: u64,
    xin_pos: u64,
    xout_active: bool,
    xout_total: u64,
    xout_pos: u64,
}

impl<S> ControlledSource<S>
where
    S: Source<Item = f32>,
{
    /// Fuente sin DSP (EQ y mono desactivados).
    pub fn new(inner: S, controls: Arc<PlaybackControls>) -> Self {
        Self::with_dsp(inner, controls, DspLink::bypass())
    }

    /// Fuente con la cadena DSP enlazada a `dsp` (se construye fuera del hilo de audio).
    ///
    /// Si "saltar silencios" está activo, aquí (hilo de control) se descarta el silencio
    /// inicial (< -60 dBFS, máx. [`LEADING_SILENCE_MAX_SECS`]).
    pub fn with_dsp(inner: S, controls: Arc<PlaybackControls>, dsp: DspLink) -> Self {
        let rate = inner.sample_rate().max(1);
        let fade_frames = (FADE_DURATION.as_secs_f32() * rate as f32).max(1.0);
        controls.set_sample_rate(rate);
        controls.store_frames(0);
        controls.set_finished(false);
        let channels = inner.channels().max(1);
        let xin_total = ms_to_frames(controls.crossfade_in_ms(), rate);
        let mut source = Self {
            channels,
            inner,
            gain: controls.gain_target(),
            controls,
            gain_step: 1.0 / fade_frames,
            channel_idx: 0,
            frames: 0,
            dsp: DspChain::new(dsp, rate),
            frame: [0.0; MAX_DSP_CHANNELS],
            frame_len: 0,
            rate,
            advance: 1.0,
            frac: 0.0,
            speed: SpeedProcessor::new(rate, channels),
            primed: false,
            ended: false,
            xfade: 1.0,
            xin_total,
            xin_pos: 0,
            xout_active: false,
            xout_total: 0,
            xout_pos: 0,
        };
        if source.dsp.controls().skip_silence() {
            source.skip_leading_silence();
        }
        source
    }

    /// Ganancia actual de la rampa (útil para diagnóstico y tests).
    pub fn current_gain(&self) -> f32 {
        self.gain
    }

    /// Ganancia actual del crossfade (diagnóstico y tests).
    pub fn crossfade_gain(&self) -> f32 {
        self.xfade
    }

    /// Cadena DSP de la fuente (diagnóstico y tests).
    pub fn dsp(&self) -> &DspChain {
        &self.dsp
    }

    /// Descarta los frames iniciales por debajo de -60 dBFS (hilo de control, al construir).
    fn skip_leading_silence(&mut self) {
        let channels = usize::from(self.channels);
        if channels > MAX_DSP_CHANNELS {
            return;
        }
        let max_frames = u64::from(self.rate) * LEADING_SILENCE_MAX_SECS;
        let mut skipped = 0_u64;
        while skipped < max_frames {
            let Some(frame) = self.frame.get_mut(..channels) else {
                return;
            };
            let mut len = 0_usize;
            for slot in frame.iter_mut() {
                match self.inner.next() {
                    Some(s) => {
                        *slot = s;
                        len += 1;
                    }
                    None => break,
                }
            }
            if len == 0 {
                break;
            }
            let audible = frame.iter().take(len).any(|s| s.abs() > SILENCE_THRESHOLD);
            if audible || len < channels {
                self.primed = true;
                self.frame_len = len as u16;
                break;
            }
            skipped += 1;
        }
        self.frames = skipped;
        self.controls.store_frames(skipped);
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

    /// Curvas de igual potencia: entrada `sin`, salida `cos` (−3 dB cada una en el punto medio).
    #[inline]
    fn advance_crossfade(&mut self) {
        let mut g = 1.0_f32;
        if self.xin_pos < self.xin_total {
            g *= (FRAC_PI_2 * self.xin_pos as f32 / self.xin_total as f32).sin();
            self.xin_pos += 1;
        }
        if !self.xout_active {
            let ms = self.controls.crossfade_out_ms();
            if ms > 0 {
                self.xout_active = true;
                self.xout_total = ms_to_frames(ms, self.rate).max(1);
                self.xout_pos = 0;
            }
        }
        if self.xout_active {
            if self.xout_pos >= self.xout_total {
                self.ended = true;
                g = 0.0;
            } else {
                g *= (FRAC_PI_2 * self.xout_pos as f32 / self.xout_total as f32).cos();
                self.xout_pos += 1;
            }
        }
        self.xfade = g;
    }

    #[inline]
    fn past_end(&self) -> bool {
        let end = self.controls.end_frame();
        end > 0 && self.frames >= end
    }

    #[inline]
    fn advance_position(&mut self) {
        if self.advance == 1.0 {
            self.frames += 1;
        } else {
            self.frac += self.advance;
            let whole = self.frac.floor();
            self.frac -= whole;
            self.frames += whole as u64;
        }
        self.controls.store_frames(self.frames);
    }

    /// `true` si hay que pasar por el procesador de velocidad (factor ≠ 1.0).
    #[inline]
    fn speed_active(&mut self) -> bool {
        let speed = self.dsp.controls().speed();
        let channels = usize::from(self.channels);
        let active = (speed - 1.0).abs() >= 1e-4
            && channels <= MAX_DSP_CHANNELS
            && self.speed.supports(channels);
        if !active && self.speed.is_active() {
            self.speed.reset();
        }
        active
    }

    #[inline]
    fn finish(&mut self) -> Option<f32> {
        self.controls.set_finished(true);
        None
    }

    /// Muestras del frame almacenado que aún no se han entregado.
    fn buffered_remaining(&self) -> usize {
        if self.frame_len > 0 && self.channel_idx > 0 {
            usize::from(self.frame_len.saturating_sub(self.channel_idx))
        } else {
            0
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
        let sample = if self.channel_idx == 0 {
            if self.ended || self.past_end() {
                return self.finish();
            }
            if self.primed {
                // Primer frame audible tras el silencio inicial (leído al construir).
                self.primed = false;
                self.advance = 1.0;
                let len = usize::from(self.frame_len);
                if let Some(frame) = self.frame.get_mut(..len) {
                    self.dsp.process_frame(frame);
                }
                self.advance_gain();
                self.advance_crossfade();
                self.frame[0]
            } else if self.speed_active() {
                let speed = self.dsp.controls().speed();
                let mode = SpeedMode::from_preserve_pitch(self.dsp.controls().preserve_pitch());
                let channels = usize::from(self.channels);
                let inner = &mut self.inner;
                let Some(frame) = self.frame.get_mut(..channels) else {
                    return self.finish();
                };
                if !self
                    .speed
                    .next_frame(|buf| read_frame_into(inner, buf), speed, mode, frame)
                {
                    return self.finish();
                }
                self.dsp.process_frame(frame);
                self.frame_len = channels as u16;
                self.advance = f64::from(speed);
                self.advance_gain();
                self.advance_crossfade();
                self.frame[0]
            } else {
                let Some(first) = self.inner.next() else {
                    return self.finish();
                };
                self.channels = self.inner.channels().max(1);
                self.advance = 1.0;
                self.advance_gain();
                self.advance_crossfade();
                let channels = usize::from(self.channels);
                if channels <= MAX_DSP_CHANNELS {
                    self.frame[0] = first;
                    let mut len = 1;
                    for slot in self.frame.iter_mut().take(channels).skip(1) {
                        match self.inner.next() {
                            Some(s) => {
                                *slot = s;
                                len += 1;
                            }
                            None => break,
                        }
                    }
                    self.frame_len = len as u16;
                    if let Some(frame) = self.frame.get_mut(..len) {
                        self.dsp.process_frame(frame);
                    }
                    self.frame[0]
                } else {
                    // Demasiados canales para el DSP: paso directo muestra a muestra.
                    self.frame_len = 0;
                    first
                }
            }
        } else if self.frame_len > 0 {
            if self.channel_idx >= self.frame_len {
                // Último frame incompleto: fin de la pista.
                return self.finish();
            }
            match self.frame.get(usize::from(self.channel_idx)) {
                Some(s) => *s,
                None => return self.finish(),
            }
        } else {
            match self.inner.next() {
                Some(s) => s,
                None => return self.finish(),
            }
        };

        self.channel_idx += 1;
        if self.channel_idx >= self.channels {
            self.channel_idx = 0;
            self.advance_position();
        }
        let rg = self.controls.replay_gain_linear();
        let scaled = sample * self.gain * self.xfade * rg;
        Some(scaled.clamp(-1.0, 1.0))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.speed.is_active() {
            return (0, None);
        }
        let extra = self.buffered_remaining();
        let (lo, hi) = self.inner.size_hint();
        (
            lo.saturating_add(extra),
            hi.and_then(|h| h.checked_add(extra)),
        )
    }
}

impl<S> Source for ControlledSource<S>
where
    S: Source<Item = f32>,
{
    fn current_frame_len(&self) -> Option<usize> {
        if self.speed.is_active() || self.primed {
            return None;
        }
        let extra = self.buffered_remaining();
        self.inner
            .current_frame_len()
            .map(|n| n.saturating_add(extra))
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
        self.frac = 0.0;
        self.channel_idx = 0;
        self.frame_len = 0;
        self.primed = false;
        self.speed.reset();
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
