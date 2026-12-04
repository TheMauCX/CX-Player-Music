//! Procesado de señal (DSP) del motor: ecualizador paramétrico y modo mono.
//!
//! Reglas (`AGENTS.md`, `ipc.md` "Reglas DSP"): todo lo que corre en [`DspChain::process_frame`]
//! está en el *callback* de audio: sin `lock()`, sin asignaciones y sin `.unwrap()`. Los
//! coeficientes llegan precalculados por un ring buffer SPSC y los conmutadores por atómicos.

pub mod autoeq;
pub mod biquad;
pub mod eq;
pub mod speed;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_wp43;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use ringbuf::traits::{Consumer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

pub use autoeq::parse_autoeq;
pub use biquad::{BiquadCoeffs, BiquadState};
pub use eq::{compute_eq, validate_eq, EqCoefficients, EqProcessor, MAX_EQ_BANDS};
pub use speed::{SpeedMode, SpeedProcessor, MAX_SPEED, MIN_SPEED};

use crate::error::{AppError, AppResult};
use crate::state::DspConfig;

/// Duración máxima del crossfade (`DspConfig.crossfadeMs`, `ipc.md` §2.10).
pub const MAX_CROSSFADE_MS: u32 = 12_000;
/// Umbral de silencio para "saltar silencios" (-60 dBFS).
pub const SILENCE_THRESHOLD: f32 = 0.001;

/// Valida los rangos de [`DspConfig`] (`INVALID_INPUT` fuera de rango).
pub fn validate_dsp(config: &DspConfig) -> AppResult<()> {
    if config.crossfade_ms > MAX_CROSSFADE_MS {
        return Err(AppError::InvalidInput(format!(
            "crossfadeMs fuera de rango (0..{MAX_CROSSFADE_MS}): {}",
            config.crossfade_ms
        )));
    }
    if !config.speed.is_finite() || !(MIN_SPEED..=MAX_SPEED).contains(&config.speed) {
        return Err(AppError::InvalidInput(format!(
            "speed fuera de rango ({MIN_SPEED}..{MAX_SPEED}): {}",
            config.speed
        )));
    }
    Ok(())
}

/// Canales máximos procesados por el DSP (los demás pasan sin tocar).
pub const MAX_DSP_CHANNELS: usize = 8;
/// Duración de las rampas anti-clic (frames).
pub const RAMP_FRAMES: u32 = 64;
/// Capacidad de la cola SPSC de coeficientes por pista.
pub const EQ_QUEUE_CAPACITY: usize = 8;

/// Conmutadores DSP compartidos (solo atómicos) entre el hilo de control y el de audio.
#[derive(Debug)]
pub struct DspControls {
    eq_enabled: AtomicBool,
    mono: AtomicBool,
    /// Factor de velocidad (`f32` en bits); 1.0 = sin cambio.
    speed: AtomicU32,
    preserve_pitch: AtomicBool,
    skip_silence: AtomicBool,
}

impl Default for DspControls {
    fn default() -> Self {
        Self {
            eq_enabled: AtomicBool::new(false),
            mono: AtomicBool::new(false),
            speed: AtomicU32::new(1.0_f32.to_bits()),
            preserve_pitch: AtomicBool::new(true),
            skip_silence: AtomicBool::new(false),
        }
    }
}

impl DspControls {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Factor de velocidad acotado a `MIN_SPEED..=MAX_SPEED` (valores no finitos = 1.0).
    pub fn set_speed(&self, speed: f32) {
        let speed = if speed.is_finite() {
            speed.clamp(MIN_SPEED, MAX_SPEED)
        } else {
            1.0
        };
        self.speed.store(speed.to_bits(), Ordering::Relaxed);
    }

    pub fn speed(&self) -> f32 {
        f32::from_bits(self.speed.load(Ordering::Relaxed))
    }

    pub fn set_preserve_pitch(&self, preserve: bool) {
        self.preserve_pitch.store(preserve, Ordering::Relaxed);
    }

    pub fn preserve_pitch(&self) -> bool {
        self.preserve_pitch.load(Ordering::Relaxed)
    }

    pub fn set_skip_silence(&self, skip: bool) {
        self.skip_silence.store(skip, Ordering::Relaxed);
    }

    pub fn skip_silence(&self) -> bool {
        self.skip_silence.load(Ordering::Relaxed)
    }

    pub fn set_eq_enabled(&self, enabled: bool) {
        self.eq_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn eq_enabled(&self) -> bool {
        self.eq_enabled.load(Ordering::Relaxed)
    }

    pub fn set_mono(&self, mono: bool) {
        self.mono.store(mono, Ordering::Relaxed);
    }

    pub fn mono(&self) -> bool {
        self.mono.load(Ordering::Relaxed)
    }
}

/// Crea la cola SPSC por la que el hilo de control entrega coeficientes a una fuente.
pub fn eq_queue() -> (HeapProd<EqCoefficients>, HeapCons<EqCoefficients>) {
    HeapRb::<EqCoefficients>::new(EQ_QUEUE_CAPACITY).split()
}

/// Lo que necesita una fuente para aplicar el DSP: cola de coeficientes, juego inicial y conmutadores.
pub struct DspLink {
    coeffs: Option<HeapCons<EqCoefficients>>,
    initial: EqCoefficients,
    controls: Arc<DspControls>,
}

impl DspLink {
    pub fn new(
        coeffs: HeapCons<EqCoefficients>,
        initial: EqCoefficients,
        controls: Arc<DspControls>,
    ) -> Self {
        Self {
            coeffs: Some(coeffs),
            initial,
            controls,
        }
    }

    /// Enlace inactivo: EQ y mono desactivados, salida idéntica a la entrada.
    pub fn bypass() -> Self {
        Self {
            coeffs: None,
            initial: EqCoefficients::default(),
            controls: DspControls::new(),
        }
    }
}

#[inline]
fn approach(value: f32, target: f32, step: f32) -> f32 {
    if value < target {
        (value + step).min(target)
    } else if value > target {
        (value - step).max(target)
    } else {
        value
    }
}

/// Cadena DSP por pista que corre dentro del *callback* de audio.
pub struct DspChain {
    coeffs_rx: Option<HeapCons<EqCoefficients>>,
    controls: Arc<DspControls>,
    eq: EqProcessor,
    eq_mix: f32,
    mono_mix: f32,
}

impl DspChain {
    /// Se construye en el hilo de control; recalcula el juego inicial para `sample_rate`.
    pub fn new(link: DspLink, sample_rate: u32) -> Self {
        let initial = link.initial.with_sample_rate(sample_rate);
        Self {
            eq_mix: if link.controls.eq_enabled() { 1.0 } else { 0.0 },
            mono_mix: if link.controls.mono() { 1.0 } else { 0.0 },
            coeffs_rx: link.coeffs,
            controls: link.controls,
            eq: EqProcessor::new(initial),
        }
    }

    /// Coeficientes activos (diagnóstico y tests).
    pub fn coefficients(&self) -> &EqCoefficients {
        self.eq.coefficients()
    }

    /// Conmutadores compartidos (velocidad, silencios, mono, EQ).
    pub fn controls(&self) -> &DspControls {
        &self.controls
    }

    /// Procesa un frame intercalado en el sitio. Sin asignaciones, sin bloqueos, sin pánicos.
    ///
    /// Con EQ y mono desactivados (y sus rampas terminadas) no modifica ninguna muestra.
    #[inline]
    pub fn process_frame(&mut self, frame: &mut [f32]) {
        if let Some(rx) = self.coeffs_rx.as_mut() {
            let mut latest = None;
            while let Some(coeffs) = rx.try_pop() {
                latest = Some(coeffs);
            }
            if let Some(coeffs) = latest {
                if self.eq_mix > 0.0 {
                    self.eq.update(coeffs);
                } else {
                    self.eq.replace(coeffs);
                }
            }
        }

        let step = 1.0 / RAMP_FRAMES as f32;

        let mono_target = if self.controls.mono() { 1.0 } else { 0.0 };
        self.mono_mix = approach(self.mono_mix, mono_target, step);
        if self.mono_mix > 0.0 {
            if let [left, right, ..] = frame {
                let avg = (*left + *right) * 0.5;
                *left += self.mono_mix * (avg - *left);
                *right += self.mono_mix * (avg - *right);
            }
        }

        let eq_target = if self.controls.eq_enabled() { 1.0 } else { 0.0 };
        let was_off = self.eq_mix <= 0.0;
        self.eq_mix = approach(self.eq_mix, eq_target, step);
        if self.eq_mix > 0.0 {
            if was_off {
                self.eq.reset();
            }
            let mut dry = [0.0_f32; MAX_DSP_CHANNELS];
            for (d, s) in dry.iter_mut().zip(frame.iter()) {
                *d = *s;
            }
            self.eq.process_frame(frame);
            if self.eq_mix < 1.0 {
                for (wet, d) in frame.iter_mut().zip(dry.iter()) {
                    *wet = *d + self.eq_mix * (*wet - *d);
                }
            }
        }
    }
}
