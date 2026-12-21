//! Análisis espectral FFT en tiempo real para el visualizador (WP14).
//!
//! Lee muestras del consumidor SPSC lock-free ([`TapStream`]), aplica ventana Hann
//! precalculada de `2048` muestras, calcula FFT de `2048` puntos con `rustfft`,
//! agrupa en `64` bandas logarítmicas (`20 Hz` – `16 kHz`), normaliza en escala dB
//! a `0.0..=1.0` y aplica suavizado exponencial asimétrico (ataque rápido, decaimiento suave).
//!
//! Cero `.unwrap()`, cero `.expect()` y cero asignaciones dinámicas por frame en el bucle caliente.

use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ringbuf::traits::Consumer;
use ringbuf::HeapCons;
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::error::{AppError, AppResult};

use super::engine::TapStream;

/// Tamaño de la ventana FFT (muestras mono).
pub const FFT_SIZE: usize = 2048;
/// Número de bandas logarítmicas emitidas en `viz://bands`.
pub const NUM_BANDS: usize = 64;
/// Frecuencia mínima del espectro (Hz).
pub const MIN_FREQ: f32 = 20.0;
/// Frecuencia máxima del espectro (Hz).
pub const MAX_FREQ: f32 = 16_000.0;
/// Piso de ruido en decibelios para la normalización `0.0..=1.0`.
pub const MIN_DB: f32 = -60.0;
/// Techo en decibelios para la normalización `0.0..=1.0`.
pub const MAX_DB: f32 = 0.0;
/// Coeficiente de ataque del suavizado exponencial (respuesta rápida a transitorios).
pub const ATTACK_ALPHA: f32 = 0.65;
/// Coeficiente de decaimiento del suavizado exponencial (caída visual suave).
pub const DECAY_ALPHA: f32 = 0.18;
/// Periodo de emisión del analizador (~35.7 Hz, dentro del rango 30–45 Hz).
pub const ANALYZER_INTERVAL: Duration = Duration::from_millis(28);
/// Espera en reposo cuando `viz_enabled == false` o el reproductor no está en `Playing`.
/// Es solo una red de seguridad: `set_playing`, `set_viz_enabled` y `wake_analyzer` despiertan al
/// hilo al instante, así que en reposo se despierta 1 vez por segundo en lugar de 20.
const IDLE_PARK_DURATION: Duration = Duration::from_millis(1_000);

/// Hilo del analizador de la app, para despertarlo desde el comando `viz_set_enabled`.
static ANALYZER_THREAD: std::sync::OnceLock<thread::Thread> = std::sync::OnceLock::new();

/// Despierta al hilo del analizador (p. ej. al activar un visualizador desde el frontend).
pub fn wake_analyzer() {
    if let Some(t) = ANALYZER_THREAD.get() {
        t.unpark();
    }
}

/// Precalcula una ventana Hann de `FFT_SIZE` (`2048`) muestras.
pub fn precalculate_hann_window() -> [f32; FFT_SIZE] {
    let mut window = [0.0_f32; FFT_SIZE];
    let denom = (FFT_SIZE.saturating_sub(1)).max(1) as f32;
    for (i, slot) in window.iter_mut().enumerate() {
        let phase = (2.0 * PI * (i as f32)) / denom;
        *slot = 0.5 * (1.0 - phase.cos());
    }
    window
}

/// Devuelve los límites `(f_low, f_high)` en Hz para la banda logarítmica `band` (`0..64`).
#[inline]
pub fn band_frequency_bounds(band: usize) -> (f32, f32) {
    let clamped = band.min(NUM_BANDS.saturating_sub(1));
    let ratio = MAX_FREQ / MIN_FREQ;
    let low = MIN_FREQ * ratio.powf(clamped as f32 / NUM_BANDS as f32);
    let high = MIN_FREQ * ratio.powf((clamped + 1) as f32 / NUM_BANDS as f32);
    (low, high)
}

/// Devuelve el índice de banda logarítmica (`0..64`) al que pertenece `freq_hz`.
#[inline]
pub fn frequency_to_band(freq_hz: f32) -> usize {
    if !freq_hz.is_finite() || freq_hz <= MIN_FREQ {
        return 0;
    }
    if freq_hz >= MAX_FREQ {
        return NUM_BANDS - 1;
    }
    let norm = (freq_hz / MIN_FREQ).ln() / (MAX_FREQ / MIN_FREQ).ln();
    let idx = (norm * (NUM_BANDS as f32)).floor();
    if idx.is_finite() && idx >= 0.0 {
        (idx as usize).min(NUM_BANDS - 1)
    } else {
        0
    }
}

/// Convierte una amplitud lineal normalizada (`0.0..=1.0`) a escala dB normalizada en `0.0..=1.0`.
#[inline]
pub fn amplitude_to_normalized_db(amplitude: f32) -> f32 {
    if !amplitude.is_finite() || amplitude <= 1e-6 {
        return 0.0;
    }
    let db = 20.0 * amplitude.log10();
    if db <= MIN_DB {
        return 0.0;
    }
    ((db - MIN_DB) / (MAX_DB - MIN_DB)).clamp(0.0, 1.0)
}

#[derive(Clone, Copy)]
enum BandMapping {
    Range { start: usize, end: usize },
    Interp { k0: usize, k1: usize, frac: f32 },
}

fn build_band_mappings(sample_rate: u32) -> [BandMapping; NUM_BANDS] {
    let sr = (sample_rate.max(1)) as f32;
    let bin_hz = sr / (FFT_SIZE as f32);
    let nyquist_bin = FFT_SIZE / 2;
    let mut mappings = [BandMapping::Range { start: 1, end: 1 }; NUM_BANDS];
    for (band_idx, slot) in mappings.iter_mut().enumerate() {
        let (f_low, f_high) = band_frequency_bounds(band_idx);
        let k_low = f_low / bin_hz;
        let k_high = f_high / bin_hz;

        let start_bin = (k_low.ceil() as usize).clamp(1, nyquist_bin);
        let end_bin = (k_high.floor() as usize).clamp(1, nyquist_bin);

        *slot = if start_bin <= end_bin {
            BandMapping::Range {
                start: start_bin,
                end: end_bin,
            }
        } else {
            let k_center = 0.5 * (k_low + k_high);
            let k0 = (k_center.floor() as usize).clamp(1, nyquist_bin);
            let k1 = (k0 + 1).min(nyquist_bin);
            let frac = (k_center - (k0 as f32)).clamp(0.0, 1.0);
            BandMapping::Interp { k0, k1, frac }
        };
    }
    mappings
}

/// Analizador espectral FFT de `2048` puntos sin asignaciones dinámicas por frame.
pub struct SpectrumAnalyzer {
    fft: Arc<dyn Fft<f32>>,
    window: [f32; FFT_SIZE],
    sample_ring: [f32; FFT_SIZE],
    ring_write_pos: usize,
    fft_buffer: Vec<Complex<f32>>,
    fft_scratch: Vec<Complex<f32>>,
    magnitudes: Vec<f32>,
    band_mappings: [BandMapping; NUM_BANDS],
    smoothed_bands: [f32; NUM_BANDS],
    sample_rate: u32,
    channels: u16,
    channel_sum: f32,
    channel_count: u16,
}

impl SpectrumAnalyzer {
    /// Crea un analizador con buffers prealocados para `sample_rate` y `channels`.
    pub fn new(sample_rate: u32, channels: u16) -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let scratch_len = fft.get_inplace_scratch_len();
        let sample_rate = sample_rate.max(1);
        Self {
            fft,
            window: precalculate_hann_window(),
            sample_ring: [0.0; FFT_SIZE],
            ring_write_pos: 0,
            fft_buffer: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            fft_scratch: vec![Complex::new(0.0, 0.0); scratch_len],
            magnitudes: vec![0.0; FFT_SIZE / 2 + 1],
            band_mappings: build_band_mappings(sample_rate),
            smoothed_bands: [0.0; NUM_BANDS],
            sample_rate,
            channels: channels.max(1),
            channel_sum: 0.0,
            channel_count: 0,
        }
    }

    /// Actualiza el formato de entrada al cambiar de pista.
    pub fn set_stream_format(&mut self, sample_rate: u32, channels: u16) {
        let next_sr = sample_rate.max(1);
        if next_sr != self.sample_rate {
            self.sample_rate = next_sr;
            self.band_mappings = build_band_mappings(next_sr);
        }
        self.channels = channels.max(1);
        self.channel_sum = 0.0;
        self.channel_count = 0;
    }

    /// Reinicia el buffer circular y las bandas suavizadas a cero.
    pub fn reset(&mut self) {
        self.sample_ring.fill(0.0);
        self.ring_write_pos = 0;
        self.smoothed_bands.fill(0.0);
        self.channel_sum = 0.0;
        self.channel_count = 0;
    }

    /// Inserta una muestra mono en el buffer deslizante de `2048` muestras.
    #[inline]
    pub fn push_mono_sample(&mut self, sample: f32) {
        let clean = if sample.is_finite() { sample } else { 0.0 };
        self.sample_ring[self.ring_write_pos] = clean;
        self.ring_write_pos = (self.ring_write_pos + 1) & (FFT_SIZE - 1);
    }

    /// Inserta muestras intercaladas (`channels`), promediándolas a mono.
    pub fn push_interleaved_samples<I>(&mut self, samples: I) -> usize
    where
        I: IntoIterator<Item = f32>,
    {
        let ch = self.channels.max(1);
        let inv_ch = 1.0 / f32::from(ch);
        let mut frames = 0_usize;
        for sample in samples {
            let clean = if sample.is_finite() { sample } else { 0.0 };
            self.channel_sum += clean;
            self.channel_count += 1;
            if self.channel_count >= ch {
                self.push_mono_sample(self.channel_sum * inv_ch);
                self.channel_sum = 0.0;
                self.channel_count = 0;
                frames += 1;
            }
        }
        frames
    }

    /// Drena de forma lock-free todas las muestras disponibles en el `HeapCons<f32>`.
    pub fn consume_from_ringbuf(&mut self, consumer: &mut HeapCons<f32>) -> usize {
        let ch = self.channels.max(1);
        let inv_ch = 1.0 / f32::from(ch);
        let mut frames = 0_usize;
        while let Some(sample) = consumer.try_pop() {
            let clean = if sample.is_finite() { sample } else { 0.0 };
            self.channel_sum += clean;
            self.channel_count += 1;
            if self.channel_count >= ch {
                self.push_mono_sample(self.channel_sum * inv_ch);
                self.channel_sum = 0.0;
                self.channel_count = 0;
                frames += 1;
            }
        }
        frames
    }

    /// Calcula las 64 bandas logarítmicas (`0.0..=1.0`) sobre la ventana actual de `2048` muestras.
    pub fn compute_bands(&mut self) -> &[f32; NUM_BANDS] {
        // 1. Multiplicar el buffer circular por la ventana Hann precalculada
        for (i, slot) in self.fft_buffer.iter_mut().enumerate() {
            let ring_idx = (self.ring_write_pos + i) & (FFT_SIZE - 1);
            let windowed = self.sample_ring[ring_idx] * self.window[i];
            *slot = Complex::new(windowed, 0.0);
        }

        // 2. Ejecutar FFT in-place usando scratch prealocado (cero allocs)
        self.fft
            .process_with_scratch(&mut self.fft_buffer, &mut self.fft_scratch);

        // 3. Magnitud lineal unilateral compensando ganancia coherente de ventana Hann (0.5)
        let scale = 4.0 / (FFT_SIZE as f32);
        for (k, mag_slot) in self.magnitudes.iter_mut().enumerate() {
            if let Some(c) = self.fft_buffer.get(k) {
                *mag_slot = c.norm() * scale;
            } else {
                *mag_slot = 0.0;
            }
        }

        // 4. Agrupar en 64 bandas logarítmicas (tabla precalculada) y aplicar filtro asimétrico
        for (mapping, smoothed_slot) in self
            .band_mappings
            .iter()
            .zip(self.smoothed_bands.iter_mut())
        {
            let band_amp = match *mapping {
                BandMapping::Range { start, end } => {
                    let mut peak = 0.0_f32;
                    for k in start..=end {
                        if let Some(&m) = self.magnitudes.get(k) {
                            if m > peak {
                                peak = m;
                            }
                        }
                    }
                    peak
                }
                BandMapping::Interp { k0, k1, frac } => {
                    let m0 = self.magnitudes.get(k0).copied().unwrap_or(0.0);
                    let m1 = self.magnitudes.get(k1).copied().unwrap_or(0.0);
                    m0 * (1.0 - frac) + m1 * frac
                }
            };

            let target = amplitude_to_normalized_db(band_amp);
            let prev = *smoothed_slot;
            let alpha = if target >= prev {
                ATTACK_ALPHA
            } else {
                DECAY_ALPHA
            };
            let next = (prev + alpha * (target - prev)).clamp(0.0, 1.0);
            *smoothed_slot = if next < 1e-4 { 0.0 } else { next };
        }

        &self.smoothed_bands
    }

    /// Devuelve la última lectura de las 64 bandas suavizadas.
    pub fn bands(&self) -> &[f32; NUM_BANDS] {
        &self.smoothed_bands
    }
}

/// Trabajador en hilo dedicado que consume `TapStream` y emite `viz://bands` a ~35 Hz
/// únicamente cuando `viz_enabled` e `is_playing` son `true`.
pub struct AnalyzerWorker {
    viz_enabled: Arc<AtomicBool>,
    is_playing: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AnalyzerWorker {
    /// Lanza el hilo `cx-viz-analyzer`.
    pub fn spawn<F>(
        taps_rx: Receiver<TapStream>,
        viz_enabled: Arc<AtomicBool>,
        is_playing: Arc<AtomicBool>,
        emit_fn: F,
    ) -> AppResult<Self>
    where
        F: FnMut(&[f32; NUM_BANDS]) + Send + 'static,
    {
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_viz = Arc::clone(&viz_enabled);
        let thread_playing = Arc::clone(&is_playing);
        let thread_shutdown = Arc::clone(&shutdown);

        let thread = thread::Builder::new()
            .name("cx-viz-analyzer".into())
            .spawn(move || {
                run_analyzer_loop(
                    taps_rx,
                    thread_viz,
                    thread_playing,
                    thread_shutdown,
                    emit_fn,
                );
            })
            .map_err(|e| {
                AppError::Internal(format!("No se pudo crear el hilo del analizador FFT: {e}"))
            })?;

        let _ = ANALYZER_THREAD.set(thread.thread().clone());

        Ok(Self {
            viz_enabled,
            is_playing,
            shutdown,
            thread: Some(thread),
        })
    }

    /// Actualiza el estado `is_playing` y despierta al hilo si pasa a `true`.
    pub fn set_playing(&self, playing: bool) {
        self.is_playing.store(playing, Ordering::Relaxed);
        if playing {
            self.notify();
        }
    }

    /// Actualiza `viz_enabled` y despierta al hilo si pasa a `true`.
    pub fn set_viz_enabled(&self, enabled: bool) {
        self.viz_enabled.store(enabled, Ordering::Relaxed);
        if enabled {
            self.notify();
        }
    }

    /// Despierta inmediatamente al hilo del analizador si estaba aparcado.
    pub fn notify(&self) {
        if let Some(handle) = &self.thread {
            handle.thread().unpark();
        }
    }

    /// Detiene el hilo del analizador y espera su finalización limpia.
    pub fn shutdown(mut self) -> AppResult<()> {
        self.shutdown_inner()
    }

    fn shutdown_inner(&mut self) -> AppResult<()> {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(handle) = self.thread.take() {
            handle.thread().unpark();
            handle
                .join()
                .map_err(|_| AppError::Internal("El hilo del analizador terminó con pánico".into()))
        } else {
            Ok(())
        }
    }
}

impl Drop for AnalyzerWorker {
    fn drop(&mut self) {
        let _ = self.shutdown_inner();
    }
}

fn run_analyzer_loop<F>(
    taps_rx: Receiver<TapStream>,
    viz_enabled: Arc<AtomicBool>,
    is_playing: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    mut emit_fn: F,
) where
    F: FnMut(&[f32; NUM_BANDS]),
{
    let mut analyzer = SpectrumAnalyzer::new(44_100, 2);
    let mut current_tap: Option<TapStream> = None;
    let mut emitted_silence = false;

    while !shutdown.load(Ordering::Relaxed) {
        loop {
            match taps_rx.try_recv() {
                Ok(new_tap) => {
                    analyzer.set_stream_format(new_tap.sample_rate, new_tap.channels);
                    current_tap = Some(new_tap);
                    emitted_silence = false;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if current_tap.is_none() {
                        return;
                    }
                    break;
                }
            }
        }

        let active = viz_enabled.load(Ordering::Relaxed) && is_playing.load(Ordering::Relaxed);
        if !active {
            if let Some(tap) = current_tap.as_mut() {
                while tap.consumer.try_pop().is_some() {}
            }
            emitted_silence = false;
            thread::park_timeout(IDLE_PARK_DURATION);
            continue;
        }

        if let Some(tap) = current_tap.as_mut() {
            let _ = analyzer.consume_from_ringbuf(&mut tap.consumer);
            let bands = analyzer.compute_bands();
            let all_zero = bands.iter().all(|&b| b == 0.0);
            if !all_zero || !emitted_silence {
                emit_fn(bands);
                emitted_silence = all_zero;
            }
        }

        thread::sleep(ANALYZER_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::sync::Arc;
    use std::time::Duration;

    use ringbuf::traits::{Producer, Split};
    use ringbuf::HeapRb;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn argmax(slice: &[f32]) -> Result<(usize, f32), Box<dyn std::error::Error>> {
        let mut best_idx = 0_usize;
        let mut best_val = f32::NEG_INFINITY;
        for (i, &v) in slice.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best_idx = i;
            }
        }
        if best_val.is_finite() {
            Ok((best_idx, best_val))
        } else {
            Err("El slice no contiene valores finitos".into())
        }
    }

    #[test]
    fn silence_produces_64_zero_bands() {
        let mut analyzer = SpectrumAnalyzer::new(44_100, 1);
        analyzer.push_interleaved_samples(std::iter::repeat_n(0.0_f32, FFT_SIZE));
        let bands = analyzer.compute_bands();
        assert_eq!(bands.len(), NUM_BANDS);
        for (idx, &value) in bands.iter().enumerate() {
            assert!(
                value == 0.0,
                "La banda {idx} debía ser 0.0 en silencio, pero fue {value}"
            );
        }
    }

    #[test]
    fn sine_440hz_and_4000hz_peak_in_expected_logarithmic_bands() -> TestResult {
        let sample_rate = 44_100_u32;

        // 1. Onda senoidal pura de 440 Hz
        let mut analyzer_440 = SpectrumAnalyzer::new(sample_rate, 1);
        let samples_440 = (0..FFT_SIZE).map(|n| {
            let t = (n as f32) / (sample_rate as f32);
            (2.0 * PI * 440.0 * t).sin()
        });
        analyzer_440.push_interleaved_samples(samples_440);
        let bands_440 = *analyzer_440.compute_bands();

        let expected_band_440 = frequency_to_band(440.0);
        let (peak_band_440, peak_val_440) = argmax(&bands_440)?;
        assert_eq!(
            peak_band_440, expected_band_440,
            "440 Hz debía tener su pico en la banda {expected_band_440}, pero fue {peak_band_440}"
        );
        assert!(
            peak_val_440 > 0.5,
            "El pico de 440 Hz debe superar 0.5, fue {peak_val_440}"
        );

        // 2. Onda senoidal pura de 4000 Hz
        let mut analyzer_4k = SpectrumAnalyzer::new(sample_rate, 1);
        let samples_4k = (0..FFT_SIZE).map(|n| {
            let t = (n as f32) / (sample_rate as f32);
            (2.0 * PI * 4_000.0 * t).sin()
        });
        analyzer_4k.push_interleaved_samples(samples_4k);
        let bands_4k = *analyzer_4k.compute_bands();

        let expected_band_4k = frequency_to_band(4_000.0);
        let (peak_band_4k, peak_val_4k) = argmax(&bands_4k)?;
        assert_eq!(
            peak_band_4k, expected_band_4k,
            "4000 Hz debía tener su pico en la banda {expected_band_4k}, pero fue {peak_band_4k}"
        );
        assert!(
            peak_val_4k > 0.5,
            "El pico de 4000 Hz debe superar 0.5, fue {peak_val_4k}"
        );
        assert!(peak_band_4k > peak_band_440);

        Ok(())
    }

    #[test]
    fn worker_sleeps_with_zero_events_when_disabled_or_paused() -> TestResult {
        let (tap_tx, tap_rx) = mpsc::channel::<TapStream>();
        let (mut prod, cons) = HeapRb::<f32>::new(FFT_SIZE * 4).split();
        for n in 0..(FFT_SIZE * 2) {
            let t = (n as f32) / 44_100.0;
            let _ = prod.try_push((2.0 * PI * 440.0 * t).sin());
        }
        tap_tx.send(TapStream {
            consumer: cons,
            sample_rate: 44_100,
            channels: 1,
        })?;

        let viz_enabled = Arc::new(AtomicBool::new(false));
        let is_playing = Arc::new(AtomicBool::new(true));
        let emitted_count = Arc::new(AtomicUsize::new(0));
        let emitted_clone = Arc::clone(&emitted_count);

        let worker = AnalyzerWorker::spawn(
            tap_rx,
            Arc::clone(&viz_enabled),
            Arc::clone(&is_playing),
            move |bands| {
                if bands.len() == NUM_BANDS {
                    emitted_clone.fetch_add(1, Ordering::Relaxed);
                }
            },
        )?;

        // Con viz_enabled = false y playing = true -> 0 eventos emitidos
        std::thread::sleep(Duration::from_millis(90));
        assert_eq!(emitted_count.load(Ordering::Relaxed), 0);

        // Con viz_enabled = true y playing = false -> 0 eventos emitidos
        worker.set_playing(false);
        worker.set_viz_enabled(true);
        std::thread::sleep(Duration::from_millis(90));
        assert_eq!(emitted_count.load(Ordering::Relaxed), 0);

        // Con viz_enabled = true y playing = true -> emite eventos viz://bands
        for n in 0..FFT_SIZE {
            let t = (n as f32) / 44_100.0;
            let _ = prod.try_push((2.0 * PI * 440.0 * t).sin());
        }
        worker.set_playing(true);
        std::thread::sleep(Duration::from_millis(90));
        assert!(emitted_count.load(Ordering::Relaxed) >= 1);

        worker.shutdown()?;
        Ok(())
    }
}
