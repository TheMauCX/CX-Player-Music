//! Decodificador Opus puro en Rust integrado como `Decoder` de `symphonia`.
//!
//! Implementa RFC 6716 / RFC 7845 sobre `opus-decoder` (100% Rust seguro, sin FFI ni
//! dependencias externas del sistema), soportando streams mono/estéreo y multistream
//! (mapeo de canales familia 0 y 1), `output_gain` de `OpusHead` y recortes gapless.

use std::borrow::Cow;

use opus_decoder::{OpusDecoder, OpusMultistreamDecoder};
use symphonia::core::audio::{
    AsAudioBufferRef, AudioBuffer, AudioBufferRef, Channels, Signal, SignalSpec,
};
use symphonia::core::codecs::{
    CodecDescriptor, CodecParameters, Decoder, DecoderOptions, FinalizeResult, CODEC_TYPE_OPUS,
};
use symphonia::core::errors::{decode_error, unsupported_error, Result};
use symphonia::core::formats::Packet;
use symphonia::core::support_codec;

/// Tasa de muestreo estándar de salida de Opus según RFC 7845 (siempre 48 000 Hz).
pub const OPUS_SAMPLE_RATE: u32 = 48_000;

/// Firma mágica del paquete de cabecera de identificación Ogg Opus (`OpusHead`).
const OPUS_HEAD_MAGIC: &[u8; 8] = b"OpusHead";

/// Tamaño mínimo de una cabecera `OpusHead` válida (RFC 7845 §5.1).
const OPUS_HEAD_MIN_LEN: usize = 19;

/// Versión máxima soportada de encapsulación Ogg Opus (major = 0, minor = 0..=15).
const OPUS_MAPPING_VERSION_MAX: u8 = 0x0f;

/// Datos relevantes extraídos de `OpusHead`.
#[derive(Debug, Clone)]
struct OpusHead {
    channels: usize,
    pre_skip: u16,
    output_gain_q78: i16,
    mapping_family: u8,
    stream_count: usize,
    coupled_count: usize,
    channel_mapping: Vec<u8>,
}

/// Parsea `pre_skip` desde `params.extra_data` (`OpusHead`) o `params.delay`.
pub fn parse_opus_pre_skip(params: &CodecParameters) -> u16 {
    if let Some(extra) = params.extra_data.as_deref() {
        if extra.len() >= OPUS_HEAD_MIN_LEN && extra.get(..8) == Some(OPUS_HEAD_MAGIC.as_slice()) {
            if let (Some(&lo), Some(&hi)) = (extra.get(10), extra.get(11)) {
                return u16::from_le_bytes([lo, hi]);
            }
        }
    }
    params
        .delay
        .and_then(|d| u16::try_from(d).ok())
        .unwrap_or(0)
}

fn parse_opus_head(extra: &[u8]) -> Result<OpusHead> {
    if extra.len() < OPUS_HEAD_MIN_LEN {
        return decode_error("opus: cabecera OpusHead incompleta");
    }
    if extra.get(..8) != Some(OPUS_HEAD_MAGIC.as_slice()) {
        return decode_error("opus: firma mágica OpusHead inválida");
    }
    let version = extra.get(8).copied().unwrap_or(u8::MAX);
    if version > OPUS_MAPPING_VERSION_MAX {
        return unsupported_error("opus: versión de OpusHead no soportada");
    }
    let channels = usize::from(extra.get(9).copied().unwrap_or(0));
    if channels == 0 {
        return decode_error("opus: conteo de canales inválido (0)");
    }
    let pre_skip = match (extra.get(10), extra.get(11)) {
        (Some(&lo), Some(&hi)) => u16::from_le_bytes([lo, hi]),
        _ => return decode_error("opus: pre_skip incompleto"),
    };
    let output_gain_q78 = match (extra.get(16), extra.get(17)) {
        (Some(&lo), Some(&hi)) => i16::from_le_bytes([lo, hi]),
        _ => return decode_error("opus: output_gain incompleto"),
    };
    let mapping_family = extra.get(18).copied().unwrap_or(u8::MAX);

    match mapping_family {
        0 => {
            if channels > 2 {
                return decode_error("opus: familia de mapeo 0 solo admite 1 o 2 canales");
            }
            Ok(OpusHead {
                channels,
                pre_skip,
                output_gain_q78,
                mapping_family,
                stream_count: 1,
                coupled_count: usize::from(channels == 2),
                channel_mapping: if channels == 1 { vec![0] } else { vec![0, 1] },
            })
        }
        1 | 255 => {
            let needed = 21_usize.saturating_add(channels);
            if extra.len() < needed {
                return decode_error("opus: tabla de mapeo de canales incompleta");
            }
            let stream_count = usize::from(extra.get(19).copied().unwrap_or(0));
            let coupled_count = usize::from(extra.get(20).copied().unwrap_or(0));
            let mapping = extra
                .get(21..needed)
                .map(|s| s.to_vec())
                .unwrap_or_default();
            if stream_count == 0 || coupled_count > stream_count || mapping.len() != channels {
                return decode_error("opus: parámetros multistream inválidos");
            }
            Ok(OpusHead {
                channels,
                pre_skip,
                output_gain_q78,
                mapping_family,
                stream_count,
                coupled_count,
                channel_mapping: mapping,
            })
        }
        _ => unsupported_error("opus: familia de mapeo de canales no soportada"),
    }
}

/// Convierte el campo `output_gain` (Q7.8 dB, RFC 7845 §5.1) a factor lineal.
#[inline]
fn output_gain_linear(gain_q78: i16) -> f32 {
    if gain_q78 == 0 {
        1.0
    } else {
        10.0_f32.powf(f32::from(gain_q78) / (256.0 * 20.0))
    }
}

fn channels_mask_for_count(count: usize) -> Option<Channels> {
    match count {
        1 => Some(Channels::FRONT_LEFT),
        2 => Some(Channels::FRONT_LEFT | Channels::FRONT_RIGHT),
        3 => Some(Channels::FRONT_LEFT | Channels::FRONT_CENTRE | Channels::FRONT_RIGHT),
        4 => Some(
            Channels::FRONT_LEFT
                | Channels::FRONT_RIGHT
                | Channels::REAR_LEFT
                | Channels::REAR_RIGHT,
        ),
        5 => Some(
            Channels::FRONT_LEFT
                | Channels::FRONT_CENTRE
                | Channels::FRONT_RIGHT
                | Channels::REAR_LEFT
                | Channels::REAR_RIGHT,
        ),
        6 => Some(
            Channels::FRONT_LEFT
                | Channels::FRONT_CENTRE
                | Channels::FRONT_RIGHT
                | Channels::REAR_LEFT
                | Channels::REAR_RIGHT
                | Channels::LFE1,
        ),
        7 => Some(
            Channels::FRONT_LEFT
                | Channels::FRONT_CENTRE
                | Channels::FRONT_RIGHT
                | Channels::SIDE_LEFT
                | Channels::SIDE_RIGHT
                | Channels::REAR_CENTRE
                | Channels::LFE1,
        ),
        8 => Some(
            Channels::FRONT_LEFT
                | Channels::FRONT_CENTRE
                | Channels::FRONT_RIGHT
                | Channels::SIDE_LEFT
                | Channels::SIDE_RIGHT
                | Channels::REAR_LEFT
                | Channels::REAR_RIGHT
                | Channels::LFE1,
        ),
        _ => None,
    }
}

enum OpusInner {
    Single(Box<OpusDecoder>),
    Multi(OpusMultistreamDecoder),
}

impl OpusInner {
    fn decode(
        &mut self,
        packet: &[u8],
        pcm: &mut [i16],
    ) -> std::result::Result<usize, &'static str> {
        match self {
            Self::Single(dec) => dec
                .decode(packet, pcm, false)
                .map_err(|_| "opus: paquete inválido"),
            Self::Multi(dec) => dec
                .decode(packet, pcm, false)
                .map_err(|_| "opus: paquete multistream inválido"),
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Single(dec) => dec.reset(),
            Self::Multi(dec) => dec.reset(),
        }
    }
}

/// Adaptador `symphonia::core::codecs::Decoder` para audio Opus.
pub struct OpusSymDecoder {
    params: CodecParameters,
    inner: OpusInner,
    channels: usize,
    output_gain: f32,
    pcm_i16: Vec<i16>,
    buf: AudioBuffer<f32>,
}

impl Decoder for OpusSymDecoder {
    fn try_new(params: &CodecParameters, _options: &DecoderOptions) -> Result<Self> {
        if params.codec != CODEC_TYPE_OPUS {
            return unsupported_error("opus: codec no soportado");
        }

        let head = match params.extra_data.as_deref() {
            Some(extra) if !extra.is_empty() => parse_opus_head(extra)?,
            _ => {
                let channels = params.channels.map_or(2, |c| c.count());
                if channels == 0 || channels > 2 {
                    return unsupported_error("opus: canales no soportados sin OpusHead");
                }
                OpusHead {
                    channels,
                    pre_skip: params
                        .delay
                        .and_then(|d| u16::try_from(d).ok())
                        .unwrap_or(0),
                    output_gain_q78: 0,
                    mapping_family: 0,
                    stream_count: 1,
                    coupled_count: usize::from(channels == 2),
                    channel_mapping: if channels == 1 { vec![0] } else { vec![0, 1] },
                }
            }
        };

        let inner = if head.mapping_family == 0 {
            let dec = OpusDecoder::new(OPUS_SAMPLE_RATE, head.channels).map_err(|_| {
                symphonia::core::errors::Error::DecodeError("opus: inicialización fallida")
            })?;
            OpusInner::Single(Box::new(dec))
        } else {
            let dec = OpusMultistreamDecoder::new(
                OPUS_SAMPLE_RATE,
                head.channels,
                head.stream_count,
                head.coupled_count,
                &head.channel_mapping,
            )
            .map_err(|_| {
                symphonia::core::errors::Error::DecodeError(
                    "opus: inicialización multistream fallida",
                )
            })?;
            OpusInner::Multi(dec)
        };

        let channels_mask = match params.channels {
            Some(ch) if ch.count() == head.channels => ch,
            _ => channels_mask_for_count(head.channels).ok_or(
                symphonia::core::errors::Error::Unsupported("opus: canales no soportados"),
            )?,
        };

        let mut updated_params = params.clone();
        updated_params
            .with_sample_rate(OPUS_SAMPLE_RATE)
            .with_channels(channels_mask)
            .with_delay(u32::from(head.pre_skip));

        let spec = SignalSpec::new(OPUS_SAMPLE_RATE, channels_mask);
        let max_frames = OpusDecoder::MAX_FRAME_SIZE_48K;
        let pcm_len = max_frames.checked_mul(head.channels).ok_or(
            symphonia::core::errors::Error::Unsupported("opus: demasiados canales"),
        )?;

        Ok(Self {
            params: updated_params,
            inner,
            channels: head.channels,
            output_gain: output_gain_linear(head.output_gain_q78),
            pcm_i16: vec![0_i16; pcm_len],
            buf: AudioBuffer::new(max_frames as u64, spec),
        })
    }

    fn supported_codecs() -> &'static [CodecDescriptor] {
        &[support_codec!(CODEC_TYPE_OPUS, "opus", "Opus (Pure Rust)")]
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.buf.clear();
    }

    fn codec_params(&self) -> &CodecParameters {
        &self.params
    }

    fn decode(&mut self, packet: &Packet) -> Result<AudioBufferRef<'_>> {
        self.buf.clear();

        if packet.data.is_empty() {
            return Ok(AudioBufferRef::F32(Cow::Borrowed(&self.buf)));
        }

        let decoded_frames = match self.inner.decode(&packet.data, &mut self.pcm_i16) {
            Ok(frames) => frames,
            Err(msg) => return decode_error(msg),
        };

        let trim_start = (packet.trim_start() as usize).min(decoded_frames);
        let trim_end = (packet.trim_end() as usize).min(decoded_frames.saturating_sub(trim_start));
        let out_frames = decoded_frames.saturating_sub(trim_start + trim_end);

        if out_frames == 0 {
            return Ok(AudioBufferRef::F32(Cow::Borrowed(&self.buf)));
        }
        if out_frames > self.buf.capacity() {
            return decode_error("opus: frame decodificado excede la capacidad máxima");
        }

        self.buf.render_reserved(Some(out_frames));
        let channels = self.channels;
        let scale = self.output_gain / 32_768.0_f32;

        for ch in 0..channels {
            let dst = self.buf.chan_mut(ch);
            for (idx, dst_sample) in dst.iter_mut().enumerate() {
                let src_idx = (trim_start + idx) * channels + ch;
                let sample = self.pcm_i16.get(src_idx).copied().unwrap_or(0);
                *dst_sample = f32::from(sample) * scale;
            }
        }

        Ok(self.buf.as_audio_buffer_ref())
    }

    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }

    fn last_decoded(&self) -> AudioBufferRef<'_> {
        self.buf.as_audio_buffer_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_opus_head(channels: u8, pre_skip: u16, gain_q78: i16, family: u8) -> Vec<u8> {
        let mut head = Vec::with_capacity(19);
        head.extend_from_slice(b"OpusHead");
        head.push(1); // version
        head.push(channels);
        head.extend_from_slice(&pre_skip.to_le_bytes());
        head.extend_from_slice(&48_000_u32.to_le_bytes());
        head.extend_from_slice(&gain_q78.to_le_bytes());
        head.push(family);
        head
    }

    #[test]
    fn parses_valid_opus_head_and_rejects_invalid_headers() {
        let stereo = make_opus_head(2, 312, -512, 0);
        let parsed = parse_opus_head(&stereo).expect("cabecera estéreo válida");
        assert_eq!(parsed.channels, 2);
        assert_eq!(parsed.pre_skip, 312);
        assert_eq!(parsed.output_gain_q78, -512);
        assert_eq!(parsed.mapping_family, 0);

        // Familia 1 (multistream 5.1)
        let mut surround = make_opus_head(6, 384, 0, 1);
        surround.push(4); // stream_count
        surround.push(2); // coupled_count
        surround.extend_from_slice(&[0, 4, 1, 2, 3, 5]);
        let parsed_multi = parse_opus_head(&surround).expect("cabecera multistream válida");
        assert_eq!(parsed_multi.channels, 6);
        assert_eq!(parsed_multi.stream_count, 4);
        assert_eq!(parsed_multi.coupled_count, 2);

        // Cabeceras inválidas
        assert!(parse_opus_head(b"OpusHead").is_err());
        assert!(parse_opus_head(&make_opus_head(0, 0, 0, 0)).is_err());
        assert!(parse_opus_head(&make_opus_head(3, 0, 0, 0)).is_err());
        assert!(parse_opus_head(&make_opus_head(2, 0, 0, 2)).is_err());
    }

    #[test]
    fn output_gain_q78_converts_accurately() {
        assert!((output_gain_linear(0) - 1.0).abs() < 1e-6);
        // -6.0 dB = -6 * 256 = -1536 => ~0.5012
        let minus_6db = output_gain_linear(-1536);
        assert!((minus_6db - 0.501_187).abs() < 1e-3, "gain={minus_6db}");
        // +6.0 dB = +1536 => ~1.9953
        let plus_6db = output_gain_linear(1536);
        assert!((plus_6db - 1.995_262).abs() < 1e-3, "gain={plus_6db}");
    }
}
