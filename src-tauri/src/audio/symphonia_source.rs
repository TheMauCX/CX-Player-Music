//! Decodificador propio sobre `symphonia` para FLAC, OGG (Vorbis y Opus), OPUS, M4A/AAC y MP3.
//!
//! `rodio` 0.20 no expone `byte_len` a `symphonia`, por lo que los FLAC sin tabla de búsqueda
//! devuelven `Unseekable`; además calcula mal `total_duration`. Este decodificador abre el
//! archivo directamente (con tamaño conocido), hace seek por tiempo con precisión de muestra
//! y entrega la duración exacta. Para pistas Opus registra un decodificador puro en Rust
//! (`OpusSymDecoder`), aplica `pre_skip` y usa pre-roll de 80 ms en seek (RFC 7845 §4.6).

use std::fs::File;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::Source;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CodecRegistry, Decoder, DecoderOptions, CODEC_TYPE_OPUS};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::{Time, TimeBase};

use super::opus_decoder::{parse_opus_pre_skip, OpusSymDecoder, OPUS_SAMPLE_RATE};

/// Pre-roll recomendado por RFC 7845 §4.6 al buscar en streams Opus (80 ms a 48 kHz).
const OPUS_SEEK_PREROLL_FRAMES: u64 = 3_840;

fn codec_registry() -> &'static CodecRegistry {
    static REGISTRY: OnceLock<CodecRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_all::<OpusSymDecoder>();
        registry
    })
}

/// Fuente de audio `f32` entrelazado decodificada con `symphonia`.
pub struct SymphoniaSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    channels: u16,
    sample_rate: u32,
    time_base: Option<TimeBase>,
    start_ts: u64,
    total: Option<Duration>,
    is_opus: bool,
    /// Muestras `pre_skip` de `OpusHead` que no fueron recortadas por el demuxer.
    opus_pre_skip: u64,
    sample_buf: Option<SampleBuffer<f32>>,
    /// Muestras válidas en `sample_buf` y posición de lectura dentro de ellas.
    len: usize,
    cursor: usize,
    /// Marca de tiempo (unidades del `time_base`), duración y recorte inicial del último paquete.
    last_ts: u64,
    last_dur: u64,
    last_trim_start: u32,
    /// Nombre corto del códec (lac, mp3, ac, orbis, opus...).
    codec_name: Option<&'static str>,
    /// Profundidad de bits declarada por el contenedor (si existe).
    bits_per_sample: Option<u32>,
}

impl SymphoniaSource {
    /// Abre `path`, detecta el formato y decodifica el primer paquete para conocer el espectro real.
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                mss,
                &FormatOptions {
                    enable_gapless: true,
                    ..Default::default()
                },
                &MetadataOptions::default(),
            )
            .map_err(|e| e.to_string())?;
        let format = probed.format;

        let track = format
            .default_track()
            .ok_or_else(|| "el archivo no contiene pistas de audio".to_string())?;
        let track_id = track.id;
        let params = track.codec_params.clone();
        let decoder = codec_registry()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| e.to_string())?;

        let is_opus = params.codec == CODEC_TYPE_OPUS;
        let raw_opus_pre_skip = if is_opus {
            u64::from(parse_opus_pre_skip(&params))
        } else {
            0
        };

        let calc_total = |n_frames: Option<u64>, pre_skip: u64| {
            n_frames.map(|frames| {
                let playable = frames.saturating_sub(pre_skip);
                match params.time_base {
                    Some(tb) => {
                        let t = tb.calc_time(playable);
                        Duration::from_secs_f64(t.seconds as f64 + t.frac)
                    }
                    None => Duration::from_secs_f64(
                        playable as f64 / f64::from(params.sample_rate.unwrap_or(44_100).max(1)),
                    ),
                }
            })
        };

        let mut source = Self {
            format,
            decoder,
            track_id,
            channels: params.channels.map_or(2, |c| c.count() as u16),
            sample_rate: params.sample_rate.unwrap_or(if is_opus {
                OPUS_SAMPLE_RATE
            } else {
                44_100
            }),
            time_base: params.time_base,
            start_ts: params.start_ts,
            total: calc_total(params.n_frames, 0),
            is_opus,
            opus_pre_skip: 0,
            sample_buf: None,
            len: 0,
            cursor: 0,
            last_ts: 0,
            last_dur: 0,
            last_trim_start: 0,
            codec_name: codec_registry()
                .get_codec(params.codec)
                .map(|d| d.short_name),
            bits_per_sample: params.bits_per_sample,
        };

        // El primer paquete fija canales y tasa reales; si no hay audio, el archivo no es válido.
        if !source.fill() {
            return Err("no se pudo decodificar ningún paquete de audio".to_string());
        }

        // En Ogg Opus el demuxer puede no descontar `OpusHead.pre_skip` de `n_frames` ni del
        // primer paquete cuando el primer granulo >= duración de la primera página.
        if is_opus && raw_opus_pre_skip > 0 {
            let remaining_pre_skip =
                raw_opus_pre_skip.saturating_sub(u64::from(source.last_trim_start));
            source.opus_pre_skip = remaining_pre_skip;
            source.total = calc_total(params.n_frames, remaining_pre_skip);

            if remaining_pre_skip > 0 {
                let target_ts = source.start_ts.saturating_add(remaining_pre_skip);
                source.advance_to_timestamp(target_ts);
            }
        }

        Ok(source)
    }

    /// Nombre corto del códec decodificado.
    pub fn codec_name(&self) -> Option<&'static str> {
        self.codec_name
    }

    /// Profundidad de bits de origen, si el contenedor la declara.
    pub fn bits_per_sample(&self) -> Option<u32> {
        self.bits_per_sample
    }

    /// Avanza desde el paquete actual descartando muestras anteriores a `target_ts`.
    fn advance_to_timestamp(&mut self, target_ts: u64) {
        loop {
            let packet_end = self.last_ts.saturating_add(self.last_dur);
            if packet_end > target_ts {
                let skip_frames =
                    self.units_to_frames(target_ts.saturating_sub(self.last_ts)) as usize;
                self.cursor = (skip_frames * usize::from(self.channels)).min(self.len);
                return;
            }
            if !self.fill() {
                self.cursor = self.len;
                return;
            }
        }
    }

    /// Decodifica el siguiente paquete del stream de audio. Devuelve `false` al final o ante un error fatal.
    fn fill(&mut self) -> bool {
        loop {
            let packet = match self.format.next_packet() {
                Ok(packet) => packet,
                Err(_) => return false,
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            let trim_start = packet.trim_start();
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let spec = *decoded.spec();
                    let channels = spec.channels.count();
                    let needed = decoded.capacity() * channels;
                    if self
                        .sample_buf
                        .as_ref()
                        .is_none_or(|buf| buf.capacity() < needed)
                    {
                        self.sample_buf = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
                    }
                    let Some(buf) = self.sample_buf.as_mut() else {
                        return false;
                    };
                    buf.copy_interleaved_ref(decoded);
                    self.len = buf.samples().len();
                    self.cursor = 0;
                    self.channels = channels as u16;
                    self.sample_rate = spec.rate;
                    self.last_ts = packet.ts();
                    self.last_dur = packet.dur();
                    self.last_trim_start = trim_start;
                    if self.len > 0 {
                        return true;
                    }
                }
                // Paquete corrupto: se omite y se sigue con el siguiente.
                Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) => {}
                Err(_) => return false,
            }
        }
    }

    /// Convierte unidades del `time_base` de la pista a fotogramas de audio.
    fn units_to_frames(&self, units: u64) -> u64 {
        match self.time_base {
            Some(tb) => {
                let t = tb.calc_time(units);
                ((t.seconds as f64 + t.frac) * f64::from(self.sample_rate)).round() as u64
            }
            None => units,
        }
    }
}

impl Iterator for SymphoniaSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        loop {
            if self.cursor < self.len {
                let sample = self
                    .sample_buf
                    .as_ref()?
                    .samples()
                    .get(self.cursor)
                    .copied();
                self.cursor += 1;
                return sample;
            }
            if !self.fill() {
                return None;
            }
        }
    }
}

impl Source for SymphoniaSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.total
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let other = |msg: String| SeekError::Other(Box::new(std::io::Error::other(msg)));

        // Nunca se busca más allá del final: algunos formatos solo pueden saltar a "justo antes".
        let target = match self.total {
            Some(total) => pos.min(total.saturating_sub(Duration::from_millis(5))),
            None => pos,
        };

        let required = if self.is_opus {
            let target_frames = (target.as_secs_f64() * f64::from(self.sample_rate)).round() as u64;
            let required_ts = self
                .start_ts
                .saturating_add(self.opus_pre_skip)
                .saturating_add(target_frames);
            let preroll_ts = required_ts
                .saturating_sub(OPUS_SEEK_PREROLL_FRAMES)
                .max(self.start_ts);
            self.format
                .seek(
                    SeekMode::Accurate,
                    SeekTo::TimeStamp {
                        ts: preroll_ts,
                        track_id: self.track_id,
                    },
                )
                .map_err(|e| other(e.to_string()))?;
            required_ts
        } else {
            let seeked = self
                .format
                .seek(
                    SeekMode::Accurate,
                    SeekTo::Time {
                        time: Time::from(target.as_secs_f64()),
                        track_id: Some(self.track_id),
                    },
                )
                .map_err(|e| other(e.to_string()))?;
            seeked.required_ts
        };

        self.decoder.reset();
        self.len = 0;
        self.cursor = 0;

        // Refina: decodifica y descarta paquetes anteriores al punto pedido (incluyendo pre-roll
        // de Opus) y salta las muestras sobrantes del paquete destino.
        if !self.fill() {
            // Fin del stream tras el seek: queda posicionado al final.
            return Ok(());
        }
        self.advance_to_timestamp(required);
        Ok(())
    }
}
