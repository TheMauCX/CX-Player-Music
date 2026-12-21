//! Fuente PCM lock-free (`StreamPcmSource`) para reproducción en streaming HTTP dentro de `cx-audio` (v6).
//!
//! - Un hilo decodificador dedicado (`cx-stream-decode`) decodifica `StreamReader` con Symphonia
//!   y empuja muestras `f32` a un `ringbuf` SPSC.
//! - El callback de audio (`StreamPcmSource::next`) solo llama a `try_pop()` y lee un atómico:
//!   **cero locks, cero alocaciones, cero `.unwrap()`**.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use rodio::source::SeekError;
use rodio::Source;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

use crate::error::{AppError, AppResult};
pub use crate::online::stream_buffer::{StreamBuffer, StreamReader};

use super::backend::TrackInfo;

/// Capacidad del ring buffer PCM entre el hilo decodificador y el callback (~1 s a 48 kHz estéreo).
const PCM_RING_SAMPLES: usize = 96_000;

/// Fuente PCM lock-free que consume muestras decodificadas por `cx-stream-decode`.
pub struct StreamPcmSource {
    consumer: HeapCons<f32>,
    eof: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    seek_req_ms: Arc<AtomicU64>,
    seek_gen: Arc<AtomicU64>,
    local_seek_gen: u64,
    seekable: bool,
    buffer: Arc<StreamBuffer>,
    sample_rate: u32,
    channels: u16,
    duration: Option<Duration>,
    _frames_decoded: Arc<AtomicU64>,
}

impl Drop for StreamPcmSource {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.buffer.cancel();
    }
}

impl Iterator for StreamPcmSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let gen = self.seek_gen.load(Ordering::Acquire);
        if gen != self.local_seek_gen {
            self.local_seek_gen = gen;
            // Vacía muestras previas al salto sin bloquear ni alocar.
            for _ in 0..PCM_RING_SAMPLES {
                if self.consumer.try_pop().is_none() {
                    break;
                }
            }
        }
        if let Some(sample) = self.consumer.try_pop() {
            return Some(sample);
        }
        if self.eof.load(Ordering::Acquire) {
            return None;
        }
        // Mientras llegan chunks HTTP, emitimos silencio sin bloquear el callback de audio.
        Some(0.0)
    }
}

impl Source for StreamPcmSource {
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
        self.duration
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        if !self.seekable {
            return Err(SeekError::NotSupported {
                underlying_source: "StreamPcmSource",
            });
        }
        let ms = u64::try_from(pos.as_millis()).unwrap_or(u64::MAX - 1);
        self.seek_req_ms.store(ms, Ordering::Release);
        self.seek_gen.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
}

/// Abre un [`StreamBuffer`] con Symphonia, detecta formato/frecuencia/canales y lanza el hilo
/// decodificador `cx-stream-decode` que alimenta a [`StreamPcmSource`] por un ring buffer SPSC.
pub fn open_stream_source(
    buffer: Arc<StreamBuffer>,
    ext_hint: Option<&str>,
    duration_hint: Option<Duration>,
) -> AppResult<(StreamPcmSource, TrackInfo)> {
    let reader = StreamReader::new(Arc::clone(&buffer));
    let mss = MediaSourceStream::new(Box::new(reader), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = ext_hint.map(str::trim).filter(|s| !s.is_empty()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| AppError::Audio(format!("No se pudo abrir el stream de audio: {e}")))?;

    let mut format = probed.format;
    let (track_id, codec_params) = {
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| {
                AppError::Audio("El stream no contiene ninguna pista de audio".into())
            })?;
        (track.id, track.codec_params.clone())
    };

    let sample_rate = codec_params
        .sample_rate
        .ok_or_else(|| AppError::Audio("Frecuencia de muestreo desconocida en stream".into()))?;
    let channels = codec_params
        .channels
        .map(|c| c.count() as u16)
        .unwrap_or(2)
        .max(1);
    let duration = codec_params
        .n_frames
        .map(|n| Duration::from_secs_f64(n as f64 / f64::from(sample_rate)))
        .or(duration_hint);

    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|e| AppError::Audio(format!("Códec de stream no soportado: {e}")))?;

    let seekable = buffer.is_seekable();
    let rb = HeapRb::<f32>::new(PCM_RING_SAMPLES);
    let (mut producer, consumer) = rb.split();
    let eof = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let seek_req_ms = Arc::new(AtomicU64::new(u64::MAX));
    let seek_gen = Arc::new(AtomicU64::new(0));
    let frames_decoded = Arc::new(AtomicU64::new(0));

    let eof_bg = Arc::clone(&eof);
    let cancel_bg = Arc::clone(&cancel);
    let seek_req_bg = Arc::clone(&seek_req_ms);
    let seek_gen_bg = Arc::clone(&seek_gen);
    let frames_bg = Arc::clone(&frames_decoded);

    thread::Builder::new()
        .name("cx-stream-decode".into())
        .spawn(move || {
            let mut sample_buf: Option<SampleBuffer<f32>> = None;
            while !cancel_bg.load(Ordering::Acquire) {
                let req = seek_req_bg.swap(u64::MAX, Ordering::AcqRel);
                if req != u64::MAX {
                    let target_time = Time::from(Duration::from_millis(req));
                    if format
                        .seek(
                            SeekMode::Coarse,
                            SeekTo::Time {
                                time: target_time,
                                track_id: Some(track_id),
                            },
                        )
                        .is_ok()
                    {
                        decoder.reset();
                        // Avisa al consumidor que descarte muestras previas si aún quedaban.
                        seek_gen_bg.fetch_add(1, Ordering::AcqRel);
                    }
                }
                let packet = match format.next_packet() {
                    Ok(pkt) => pkt,
                    Err(SymphoniaError::IoError(ref err))
                        if err.kind() == io::ErrorKind::UnexpectedEof =>
                    {
                        // Si llegó un seek justo al borde del EOF, reintenta en lugar de cerrar.
                        if seek_req_bg.load(Ordering::Acquire) != u64::MAX {
                            continue;
                        }
                        break;
                    }
                    Err(_) => break,
                };
                if packet.track_id() != track_id {
                    continue;
                }
                let decoded = match decoder.decode(&packet) {
                    Ok(d) => d,
                    Err(SymphoniaError::DecodeError(_)) => continue,
                    Err(_) => break,
                };
                let frames = decoded.frames() as u64;
                let spec = *decoded.spec();
                let capacity = decoded.capacity() as u64;
                let buf =
                    sample_buf.get_or_insert_with(|| SampleBuffer::<f32>::new(capacity, spec));
                buf.copy_interleaved_ref(decoded);
                let samples = buf.samples();

                push_all_samples(&mut producer, samples, &cancel_bg, &seek_req_bg);
                frames_bg.fetch_add(frames, Ordering::Relaxed);
            }
            eof_bg.store(true, Ordering::Release);
        })
        .map_err(|e| {
            AppError::Audio(format!(
                "No se pudo crear hilo decodificador de stream: {e}"
            ))
        })?;

    let info = TrackInfo {
        duration,
        sample_rate,
        channels,
        codec: Some("stream"),
        bits_per_sample: codec_params.bits_per_sample,
    };

    Ok((
        StreamPcmSource {
            consumer,
            eof,
            cancel,
            seek_req_ms,
            seek_gen,
            local_seek_gen: 0,
            seekable,
            buffer,
            sample_rate,
            channels,
            duration,
            _frames_decoded: frames_decoded,
        },
        info,
    ))
}

fn push_all_samples(
    producer: &mut HeapProd<f32>,
    samples: &[f32],
    cancel: &AtomicBool,
    seek_req: &AtomicU64,
) {
    let mut offset = 0;
    while offset < samples.len()
        && !cancel.load(Ordering::Acquire)
        && seek_req.load(Ordering::Acquire) == u64::MAX
    {
        let written = producer.push_slice(&samples[offset..]);
        if written == 0 {
            if producer.is_full() {
                thread::sleep(Duration::from_millis(4));
            }
        } else {
            offset += written;
        }
    }
}
