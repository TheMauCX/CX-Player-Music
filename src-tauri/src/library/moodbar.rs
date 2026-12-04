//! Moodbar: energía en 3 bandas (graves, medios, agudos) por segmento de la pista (WP47).
//!
//! Contrato (`docs/contracts/ipc.md` §2.14): longitud exacta `3 × 200`, valores en `0..=1`, con
//! disposición **segmento-mayor**: `[g0, m0, a0, g1, m1, a1, …]`. Se calcula con el mismo
//! decodificador que la reproducción y siempre desde un hilo de trabajo (nunca desde `cx-audio`).

use std::f64::consts::PI;
use std::path::Path;

use rodio::Source;

use crate::audio::source::decode_file;
use crate::error::AppResult;

/// Segmentos de la moodbar.
pub const MOODBAR_SEGMENTS: usize = 200;
/// Número de bandas por segmento (graves, medios, agudos).
pub const MOODBAR_BANDS: usize = 3;
/// Longitud total de `MoodbarData`.
pub const MOODBAR_LEN: usize = MOODBAR_SEGMENTS * MOODBAR_BANDS;

/// Frecuencia de corte entre graves y medios (Hz).
pub const LOW_MID_HZ: f64 = 250.0;
/// Frecuencia de corte entre medios y agudos (Hz).
pub const MID_HIGH_HZ: f64 = 4_000.0;

/// Fotogramas por bloque de acumulación de energía.
const BLOCK_FRAMES: usize = 1_024;
/// Una banda muy por debajo de la más fuerte se amplifica como mucho hasta este suelo relativo
/// (−20 dB), para que el ruido de filtro no se muestre como una banda activa.
const BAND_FLOOR_RATIO: f64 = 0.1;

/// Biquad Butterworth de 2.º orden (RBJ), forma directa II transpuesta.
#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn new(low_pass: bool, cutoff_hz: f64, sample_rate: f64) -> Self {
        // Mantiene el corte por debajo de Nyquist para que el filtro sea estable.
        let fc = cutoff_hz.min(sample_rate * 0.45).max(1.0);
        let w0 = 2.0 * PI * fc / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = if low_pass {
            ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0)
        } else {
            ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0)
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Filtro Linkwitz-Riley de 4.º orden: dos Butterworth de 2.º orden en cascada.
#[derive(Clone, Copy)]
struct Lr4 {
    stages: [Biquad; 2],
}

impl Lr4 {
    fn new(low_pass: bool, cutoff_hz: f64, sample_rate: f64) -> Self {
        let stage = Biquad::new(low_pass, cutoff_hz, sample_rate);
        Self {
            stages: [stage, stage],
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let first = self.stages[0].process(x);
        self.stages[1].process(first)
    }
}

/// Energía acumulada de un bloque: suma de cuadrados por banda y fotogramas contados.
#[derive(Clone, Copy, Default)]
struct BlockEnergy {
    sums: [f64; MOODBAR_BANDS],
    frames: u32,
}

/// Calcula la moodbar de unas muestras intercaladas (`channels` canales a `sample_rate` Hz).
/// Devuelve siempre [`MOODBAR_LEN`] valores en `0..=1` (ceros si no hay señal).
pub fn compute_moodbar_from_samples<I>(samples: I, channels: u16, sample_rate: u32) -> Vec<f32>
where
    I: Iterator<Item = f32>,
{
    let channels = usize::from(channels.max(1));
    let rate = f64::from(sample_rate.max(1));

    let mut low = Lr4::new(true, LOW_MID_HZ, rate);
    let mut mid_hp = Lr4::new(false, LOW_MID_HZ, rate);
    let mut mid_lp = Lr4::new(true, MID_HIGH_HZ, rate);
    let mut high = Lr4::new(false, MID_HIGH_HZ, rate);

    let mut blocks: Vec<BlockEnergy> = Vec::new();
    let mut block = BlockEnergy::default();
    let mut frame_sum = 0.0_f64;
    let mut in_frame = 0_usize;

    for sample in samples {
        let value = if sample.is_finite() {
            f64::from(sample)
        } else {
            0.0
        };
        frame_sum += value;
        in_frame += 1;
        if in_frame < channels {
            continue;
        }
        let mono = frame_sum / channels as f64;
        frame_sum = 0.0;
        in_frame = 0;

        let l = low.process(mono);
        let m = mid_lp.process(mid_hp.process(mono));
        let h = high.process(mono);
        block.sums[0] += l * l;
        block.sums[1] += m * m;
        block.sums[2] += h * h;
        block.frames += 1;
        if block.frames as usize >= BLOCK_FRAMES {
            blocks.push(block);
            block = BlockEnergy::default();
        }
    }
    if block.frames > 0 {
        blocks.push(block);
    }

    segments_from_blocks(&blocks)
}

/// Reagrupa los bloques en [`MOODBAR_SEGMENTS`] segmentos (RMS por banda) y normaliza a `0..=1`.
fn segments_from_blocks(blocks: &[BlockEnergy]) -> Vec<f32> {
    let mut out = vec![0.0_f32; MOODBAR_LEN];
    if blocks.is_empty() {
        return out;
    }

    let total = blocks.len();
    let mut rms = vec![[0.0_f64; MOODBAR_BANDS]; MOODBAR_SEGMENTS];
    for (segment, slot) in rms.iter_mut().enumerate() {
        let start = (segment * total / MOODBAR_SEGMENTS).min(total - 1);
        let end = ((segment + 1) * total / MOODBAR_SEGMENTS).clamp(start + 1, total);
        let mut sums = [0.0_f64; MOODBAR_BANDS];
        let mut frames = 0_u64;
        for b in &blocks[start..end] {
            for (acc, v) in sums.iter_mut().zip(b.sums) {
                *acc += v;
            }
            frames += u64::from(b.frames);
        }
        if frames > 0 {
            for (dst, sum) in slot.iter_mut().zip(sums) {
                *dst = (sum / frames as f64).sqrt();
            }
        }
    }

    let mut band_max = [0.0_f64; MOODBAR_BANDS];
    for slot in &rms {
        for (max, v) in band_max.iter_mut().zip(slot) {
            *max = max.max(*v);
        }
    }
    let global_max = band_max.iter().copied().fold(0.0_f64, f64::max);
    if global_max <= 1e-9 {
        return out;
    }

    for (segment, slot) in rms.iter().enumerate() {
        for band in 0..MOODBAR_BANDS {
            let reference = band_max[band].max(global_max * BAND_FLOOR_RATIO);
            out[segment * MOODBAR_BANDS + band] = (slot[band] / reference).clamp(0.0, 1.0) as f32;
        }
    }
    out
}

/// Decodifica `path` y calcula su moodbar. Bloqueante: llamar solo desde un hilo de trabajo.
pub fn compute_moodbar(path: &Path) -> AppResult<Vec<f32>> {
    let source = decode_file(path)?;
    let channels = source.channels();
    let sample_rate = source.sample_rate();
    Ok(compute_moodbar_from_samples(source, channels, sample_rate))
}

/// Cuantiza la moodbar a un `u8` por valor para guardarla en `track.moodbar` (600 bytes).
pub fn encode_moodbar(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect()
}

/// Inversa de [`encode_moodbar`]; `None` si el blob no tiene exactamente [`MOODBAR_LEN`] bytes.
pub fn decode_moodbar(bytes: &[u8]) -> Option<Vec<f32>> {
    if bytes.len() != MOODBAR_LEN {
        return None;
    }
    Some(bytes.iter().map(|&b| f32::from(b) / 255.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, rate: u32, seconds: f64, amp: f64) -> Vec<f32> {
        let n = (f64::from(rate) * seconds) as usize;
        (0..n)
            .map(|i| (amp * (2.0 * PI * freq * i as f64 / f64::from(rate)).sin()) as f32)
            .collect()
    }

    fn assert_valid(data: &[f32]) {
        assert_eq!(data.len(), 600);
        assert!(data
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
    }

    #[test]
    fn test_moodbar_length_600_and_values_in_range() {
        let mut samples = sine(100.0, 44_100, 1.0, 0.5);
        samples.extend(sine(8_000.0, 44_100, 1.0, 0.5));
        let data = compute_moodbar_from_samples(samples.into_iter(), 1, 44_100);
        assert_valid(&data);
    }

    #[test]
    fn test_moodbar_separates_bands_over_time() {
        // Primera mitad: tono grave. Segunda mitad: tono agudo.
        let mut samples = sine(100.0, 44_100, 2.0, 0.5);
        samples.extend(sine(8_000.0, 44_100, 2.0, 0.5));
        let data = compute_moodbar_from_samples(samples.into_iter(), 1, 44_100);
        assert_valid(&data);

        let early = 20 * MOODBAR_BANDS; // segmento 20
        let late = 180 * MOODBAR_BANDS; // segmento 180
        assert!(data[early] > 0.9, "graves al inicio: {}", data[early]);
        assert!(
            data[early + 2] < 0.1,
            "agudos al inicio: {}",
            data[early + 2]
        );
        assert!(data[late + 2] > 0.9, "agudos al final: {}", data[late + 2]);
        assert!(data[late] < 0.1, "graves al final: {}", data[late]);
    }

    #[test]
    fn test_moodbar_silence_and_empty_input_are_zero_with_exact_length() {
        let silence = vec![0.0_f32; 44_100];
        let data = compute_moodbar_from_samples(silence.into_iter(), 2, 44_100);
        assert_valid(&data);
        assert!(data.iter().all(|v| *v == 0.0));

        let empty = compute_moodbar_from_samples(std::iter::empty(), 2, 44_100);
        assert_valid(&empty);
        assert!(empty.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn test_moodbar_short_track_still_has_600_values() {
        // Menos bloques que segmentos.
        let samples = sine(1_000.0, 8_000, 0.3, 0.4);
        let data = compute_moodbar_from_samples(samples.into_iter(), 1, 8_000);
        assert_valid(&data);
        assert!(data.iter().any(|v| *v > 0.0));
    }

    #[test]
    fn test_moodbar_ignores_non_finite_samples_and_mixes_channels() {
        let mut samples = vec![f32::NAN, f32::INFINITY, -f32::INFINITY, 0.25];
        samples.extend(
            sine(500.0, 22_050, 0.5, 0.5)
                .into_iter()
                .flat_map(|s| [s, s]),
        );
        let data = compute_moodbar_from_samples(samples.into_iter(), 2, 22_050);
        assert_valid(&data);
    }

    #[test]
    fn test_encode_decode_roundtrip_and_invalid_blob() {
        let values: Vec<f32> = (0..MOODBAR_LEN).map(|i| (i % 256) as f32 / 255.0).collect();
        let bytes = encode_moodbar(&values);
        assert_eq!(bytes.len(), MOODBAR_LEN);
        let decoded = decode_moodbar(&bytes).expect("valid blob");
        for (a, b) in values.iter().zip(&decoded) {
            assert!((a - b).abs() < 0.003);
        }
        assert!(decode_moodbar(&bytes[..599]).is_none());
    }

    #[test]
    fn test_compute_moodbar_from_wav_file() {
        let path = std::env::temp_dir().join(format!(
            "cx_moodbar_test_{}_{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 22_050,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).expect("create wav");
        for s in sine(300.0, 22_050, 1.0, 0.6) {
            writer.write_sample((s * 30_000.0) as i16).expect("write");
        }
        writer.finalize().expect("finalize");

        let data = compute_moodbar(&path).expect("moodbar");
        let _ = std::fs::remove_file(&path);
        assert_valid(&data);
        assert!(data.iter().any(|v| *v > 0.5));
    }
}
