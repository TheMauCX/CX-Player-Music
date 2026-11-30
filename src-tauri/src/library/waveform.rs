//! Cálculo de envolvente de forma de onda (waveform) normalizada en `u8` (`0..=255`).

use std::path::Path;

use rodio::Source;

use crate::audio::source::decode_file;
use crate::error::AppResult;

/// Número por defecto de segmentos de waveform almacenados por pista.
pub const DEFAULT_WAVEFORM_BUCKETS: usize = 128;

/// Decodifica el archivo de audio en `path`, acumula los picos absolutos y los reagrupa
/// en `buckets` valores normalizados en el rango `0..=255` (`u8`).
pub fn compute_waveform_peaks(path: &Path, buckets: usize) -> AppResult<Vec<u8>> {
    if buckets == 0 {
        return Ok(Vec::new());
    }

    // Mismo decodificador que la reproducción: soporta FLAC, OGG, OPUS, M4A, MP3 y WAV.
    let samples = decode_file(path)?;

    let channels = usize::from(samples.channels().max(1));
    let max_intermediate = (buckets.saturating_mul(64)).max(1024);
    let mut block_peaks: Vec<f32> = Vec::with_capacity(max_intermediate);

    let mut frames_per_block = 1_usize;
    let mut current_frames_in_block = 0_usize;
    let mut current_channel_in_frame = 0_usize;
    let mut current_frame_peak = 0.0_f32;
    let mut current_block_peak = 0.0_f32;

    for sample in samples {
        let abs = if sample.is_finite() {
            sample.abs()
        } else {
            0.0
        };
        if abs > current_frame_peak {
            current_frame_peak = abs;
        }
        current_channel_in_frame += 1;

        if current_channel_in_frame >= channels {
            current_channel_in_frame = 0;
            if current_frame_peak > current_block_peak {
                current_block_peak = current_frame_peak;
            }
            current_frame_peak = 0.0;
            current_frames_in_block += 1;

            if current_frames_in_block >= frames_per_block {
                block_peaks.push(current_block_peak);
                current_block_peak = 0.0;
                current_frames_in_block = 0;

                if block_peaks.len() >= max_intermediate {
                    let half = block_peaks.len() / 2;
                    for i in 0..half {
                        block_peaks[i] = block_peaks[2 * i].max(block_peaks[2 * i + 1]);
                    }
                    block_peaks.truncate(half);
                    frames_per_block = frames_per_block.saturating_mul(2);
                }
            }
        }
    }

    if current_channel_in_frame > 0 && current_frame_peak > current_block_peak {
        current_block_peak = current_frame_peak;
        current_frames_in_block += 1;
    }
    if current_frames_in_block > 0 {
        block_peaks.push(current_block_peak);
    }

    if block_peaks.is_empty() {
        return Ok(vec![0_u8; buckets]);
    }

    let global_max = block_peaks.iter().copied().fold(0.0_f32, f32::max);
    if global_max <= f32::EPSILON {
        return Ok(vec![0_u8; buckets]);
    }

    let total_blocks = block_peaks.len();
    let mut out = Vec::with_capacity(buckets);
    for b in 0..buckets {
        let start = (b * total_blocks) / buckets;
        let end = ((b + 1) * total_blocks) / buckets;
        let peak = if start < end {
            block_peaks[start..end]
                .iter()
                .copied()
                .fold(0.0_f32, f32::max)
        } else {
            let idx = start.min(total_blocks - 1);
            block_peaks[idx]
        };
        let normalized = (peak / global_max).clamp(0.0, 1.0);
        out.push((normalized * 255.0).round() as u8);
    }

    Ok(out)
}

/// Convierte los bytes normalizados (`0..=255`) de un waveform a flotantes en `0.0..=1.0`.
pub fn waveform_bytes_to_f32(bytes: &[u8]) -> Vec<f32> {
    bytes.iter().map(|&b| f32::from(b) / 255.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn test_compute_waveform_peaks_and_f32_conversion() {
        let temp_wav = std::env::temp_dir().join(format!(
            "cx_waveform_test_{}_{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));

        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 8_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&temp_wav, spec).expect("create wav");
        // Primera mitad amplitud baja, segunda mitad amplitud alta
        for frame in 0..4_000 {
            let amp = if frame < 2_000 { 8_000.0 } else { 24_000.0 };
            let t = frame as f32 / 8_000.0;
            let sample = ((2.0 * PI * 220.0 * t).sin() * amp) as i16;
            writer.write_sample(sample).expect("write l");
            writer.write_sample(sample).expect("write r");
        }
        writer.finalize().expect("finalize");

        let peaks = compute_waveform_peaks(&temp_wav, DEFAULT_WAVEFORM_BUCKETS)
            .expect("compute_waveform_peaks");
        assert_eq!(peaks.len(), DEFAULT_WAVEFORM_BUCKETS);
        assert_eq!(peaks.iter().copied().max(), Some(255));

        let first_half_avg: f32 = peaks[..64].iter().map(|&v| f32::from(v)).sum::<f32>() / 64.0;
        let second_half_avg: f32 = peaks[64..].iter().map(|&v| f32::from(v)).sum::<f32>() / 64.0;
        assert!(
            second_half_avg > first_half_avg * 2.0,
            "La segunda mitad debe tener mayor amplitud: first={first_half_avg}, second={second_half_avg}"
        );

        let floats = waveform_bytes_to_f32(&peaks);
        assert_eq!(floats.len(), DEFAULT_WAVEFORM_BUCKETS);
        assert!(floats.iter().all(|&v| (0.0..=1.0).contains(&v)));
        assert!(floats.iter().any(|&v| (v - 1.0).abs() < 1e-5));

        let _ = std::fs::remove_file(&temp_wav);
    }
}

#[cfg(test)]
mod flac_waveform_tests {
    use super::*;

    #[test]
    fn computes_waveform_for_flac() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("tone.flac");
        let peaks = compute_waveform_peaks(&path, 16).expect("debe calcular la forma de onda");
        assert_eq!(peaks.len(), 16);
        assert!(peaks.iter().any(|&p| p > 0), "la señal no puede ser plana");
    }

    #[test]
    fn computes_waveform_for_opus() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("tone.opus");
        let peaks = compute_waveform_peaks(&path, DEFAULT_WAVEFORM_BUCKETS)
            .expect("debe calcular la forma de onda para opus");
        assert_eq!(peaks.len(), DEFAULT_WAVEFORM_BUCKETS);
        assert_eq!(peaks.iter().copied().max(), Some(255));
        assert!(peaks.iter().any(|&p| p > 0), "la señal no puede ser plana");
    }
}
