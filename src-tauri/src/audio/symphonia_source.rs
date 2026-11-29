//! Decodificador propio sobre `symphonia` para FLAC, OGG Vorbis, M4A/AAC y MP3.
//!
//! `rodio` 0.20 no expone `byte_len` a `symphonia`, por lo que los FLAC sin tabla de búsqueda
//! devuelven `Unseekable`; además calcula mal `total_duration`. Este decodificador abre el
//! archivo directamente (con tamaño conocido), hace seek por tiempo con precisión de muestra
//! y entrega la duración exacta.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::Source;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::{Time, TimeBase};

/// Fuente de audio `f32` entrelazado decodificada con `symphonia`.
pub struct SymphoniaSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    channels: u16,
    sample_rate: u32,
    time_base: Option<TimeBase>,
    total: Option<Duration>,
    sample_buf: Option<SampleBuffer<f32>>,
    /// Muestras válidas en `sample_buf` y posición de lectura dentro de ellas.
    len: usize,
    cursor: usize,
    /// Marca de tiempo (unidades del `time_base`) y duración del último paquete decodificado.
    last_ts: u64,
    last_dur: u64,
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
        let decoder = symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| e.to_string())?;

        let total = params.n_frames.map(|frames| match params.time_base {
            Some(tb) => {
                let t = tb.calc_time(frames);
                Duration::from_secs_f64(t.seconds as f64 + t.frac)
            }
            None => Duration::from_secs_f64(
                frames as f64 / f64::from(params.sample_rate.unwrap_or(44_100).max(1)),
            ),
        });

        let mut source = Self {
            format,
            decoder,
            track_id,
            channels: params.channels.map_or(2, |c| c.count() as u16),
            sample_rate: params.sample_rate.unwrap_or(44_100),
            time_base: params.time_base,
            total,
            sample_buf: None,
            len: 0,
            cursor: 0,
            last_ts: 0,
            last_dur: 0,
        };

        // El primer paquete fija canales y tasa reales; si no hay audio, el archivo no es válido.
        if !source.fill() {
            return Err("no se pudo decodificar ningún paquete de audio".to_string());
        }
        Ok(source)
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
        self.decoder.reset();
        self.len = 0;
        self.cursor = 0;

        // Refina: descarta paquetes anteriores al punto pedido y salta las muestras sobrantes del paquete.
        let required = seeked.required_ts;
        loop {
            if !self.fill() {
                // Fin del stream tras el seek: queda posicionado al final.
                return Ok(());
            }
            let packet_end = self.last_ts.saturating_add(self.last_dur);
            if packet_end <= required {
                continue;
            }
            let skip_frames = self.units_to_frames(required.saturating_sub(self.last_ts)) as usize;
            self.cursor = (skip_frames * usize::from(self.channels)).min(self.len);
            return Ok(());
        }
    }
}
