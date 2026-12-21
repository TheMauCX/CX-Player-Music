//! Ecualizador paramétrico de hasta [`MAX_EQ_BANDS`] bandas.
//!
//! [`compute_eq`] valida el estado y calcula los coeficientes FUERA del hilo de audio en un
//! [`EqCoefficients`] `Copy` de tamaño fijo. [`EqProcessor`] los aplica en el hilo de audio con
//! estado por canal en arrays fijos y un fundido corto entre juegos de coeficientes.

use crate::error::{AppError, AppResult};
use crate::state::{EqBand, EqBandKind, EqState};

use super::biquad::{BiquadCoeffs, BiquadState};
use super::{MAX_DSP_CHANNELS, RAMP_FRAMES};

/// Número máximo de bandas del ecualizador (contrato §2.10).
pub const MAX_EQ_BANDS: usize = 10;
/// Rango de frecuencia central admitido (Hz).
pub const EQ_FREQ_RANGE: (f32, f32) = (20.0, 20_000.0);
/// Rango de ganancia por banda admitido (dB).
pub const EQ_GAIN_RANGE: (f32, f32) = (-24.0, 24.0);
/// Rango de Q admitido.
pub const EQ_Q_RANGE: (f32, f32) = (0.1, 10.0);
/// Rango de preamplificación admitido (dB).
pub const EQ_PREAMP_RANGE: (f32, f32) = (-24.0, 12.0);

const FLAT_BAND: EqBand = EqBand {
    kind: EqBandKind::Peaking,
    freq_hz: 1_000.0,
    gain_db: 0.0,
    q: 1.0,
};

/// Juego de coeficientes precalculado para una frecuencia de muestreo concreta.
///
/// Es `Copy` y de tamaño fijo: viaja al hilo de audio por un ring buffer SPSC sin asignar.
/// Conserva las bandas de origen (`specs`) para poder recalcularse si cambia la frecuencia
/// de muestreo de la pista.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqCoefficients {
    pub bands: [BiquadCoeffs; MAX_EQ_BANDS],
    /// Preamplificación lineal.
    pub preamp: f32,
    /// Número de bandas válidas en `bands`.
    pub len: usize,
    /// Índices en `bands` que no son filtros identidad (omite bandas en 0 dB al procesar).
    active_indices: [usize; MAX_EQ_BANDS],
    active_len: usize,
    pub specs: [EqBand; MAX_EQ_BANDS],
    pub preamp_db: f32,
    pub sample_rate: u32,
}

impl Default for EqCoefficients {
    fn default() -> Self {
        Self {
            bands: [BiquadCoeffs::IDENTITY; MAX_EQ_BANDS],
            preamp: 1.0,
            len: 0,
            active_indices: [0; MAX_EQ_BANDS],
            active_len: 0,
            specs: [FLAT_BAND; MAX_EQ_BANDS],
            preamp_db: 0.0,
            sample_rate: 0,
        }
    }
}

impl EqCoefficients {
    fn from_specs(
        specs: [EqBand; MAX_EQ_BANDS],
        len: usize,
        preamp_db: f32,
        sample_rate: u32,
    ) -> Self {
        let len = len.min(MAX_EQ_BANDS);
        let mut bands = [BiquadCoeffs::IDENTITY; MAX_EQ_BANDS];
        let mut active_indices = [0_usize; MAX_EQ_BANDS];
        let mut active_len = 0_usize;
        for (idx, (coeffs, band)) in bands.iter_mut().zip(specs.iter()).take(len).enumerate() {
            let gain = match band.kind {
                EqBandKind::LowPass | EqBandKind::HighPass => 0.0,
                _ => band.gain_db,
            };
            let is_identity = !matches!(band.kind, EqBandKind::LowPass | EqBandKind::HighPass)
                && gain.abs() < 1e-4;
            if is_identity {
                *coeffs = BiquadCoeffs::IDENTITY;
            } else {
                *coeffs = BiquadCoeffs::design(band.kind, band.freq_hz, gain, band.q, sample_rate);
                active_indices[active_len] = idx;
                active_len += 1;
            }
        }
        let preamp = 10.0_f32.powf(preamp_db / 20.0);
        Self {
            bands,
            preamp: if preamp.is_finite() { preamp } else { 1.0 },
            len,
            active_indices,
            active_len,
            specs,
            preamp_db,
            sample_rate,
        }
    }

    /// Devuelve los coeficientes recalculados para `sample_rate` (o una copia si no cambia).
    pub fn with_sample_rate(&self, sample_rate: u32) -> Self {
        if sample_rate == 0 || sample_rate == self.sample_rate {
            *self
        } else {
            Self::from_specs(self.specs, self.len, self.preamp_db, sample_rate)
        }
    }

    /// Bandas de origen activas.
    pub fn band_specs(&self) -> &[EqBand] {
        let len = self.len.min(MAX_EQ_BANDS);
        &self.specs[..len]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

fn check_range(value: f32, (min, max): (f32, f32), what: &str) -> AppResult<()> {
    if value.is_finite() && value >= min && value <= max {
        Ok(())
    } else {
        Err(AppError::InvalidInput(format!(
            "{what} fuera de rango ({min}..{max}): {value}"
        )))
    }
}

/// Valida preamplificación y bandas según los rangos de `ipc.md` §2.10.
pub fn validate_eq(preamp_db: f32, bands: &[EqBand]) -> AppResult<()> {
    if bands.len() > MAX_EQ_BANDS {
        return Err(AppError::InvalidInput(format!(
            "El ecualizador admite como máximo {MAX_EQ_BANDS} bandas (recibidas {})",
            bands.len()
        )));
    }
    check_range(preamp_db, EQ_PREAMP_RANGE, "Preamplificación (dB)")?;
    for (i, band) in bands.iter().enumerate() {
        let n = i + 1;
        check_range(
            band.freq_hz,
            EQ_FREQ_RANGE,
            &format!("Banda {n}: frecuencia (Hz)"),
        )?;
        check_range(band.q, EQ_Q_RANGE, &format!("Banda {n}: Q"))?;
        if !matches!(band.kind, EqBandKind::LowPass | EqBandKind::HighPass) {
            check_range(
                band.gain_db,
                EQ_GAIN_RANGE,
                &format!("Banda {n}: ganancia (dB)"),
            )?;
        }
    }
    Ok(())
}

/// Valida `state` y calcula sus coeficientes para `sample_rate` (fuera del hilo de audio).
///
/// `state.enabled` no se usa aquí: la activación viaja aparte (`AudioCommand::SetEqEnabled`).
pub fn compute_eq(state: &EqState, sample_rate: u32) -> AppResult<EqCoefficients> {
    if sample_rate == 0 {
        return Err(AppError::InvalidInput(
            "Frecuencia de muestreo inválida para el ecualizador".into(),
        ));
    }
    validate_eq(state.preamp_db, &state.bands)?;
    let mut specs = [FLAT_BAND; MAX_EQ_BANDS];
    for (slot, band) in specs.iter_mut().zip(state.bands.iter()) {
        *slot = *band;
    }
    Ok(EqCoefficients::from_specs(
        specs,
        state.bands.len(),
        state.preamp_db,
        sample_rate,
    ))
}

type ChannelStates = [[BiquadState; MAX_EQ_BANDS]; MAX_DSP_CHANNELS];

const EMPTY_STATES: ChannelStates = [[BiquadState::ZERO; MAX_EQ_BANDS]; MAX_DSP_CHANNELS];

/// Procesador del ecualizador para el hilo de audio (sin asignaciones, sin bloqueos).
pub struct EqProcessor {
    current: EqCoefficients,
    state: ChannelStates,
    previous: EqCoefficients,
    prev_state: ChannelStates,
    /// Frames restantes del fundido entre `previous` y `current`.
    xfade_left: u32,
}

#[inline]
fn run_bank(coeffs: &EqCoefficients, states: &mut [BiquadState; MAX_EQ_BANDS], x: f64) -> f64 {
    let mut y = x * f64::from(coeffs.preamp);
    for &idx in coeffs.active_indices.iter().take(coeffs.active_len) {
        if let (Some(c), Some(st)) = (coeffs.bands.get(idx), states.get_mut(idx)) {
            y = st.process(c, y);
        }
    }
    y
}

impl EqProcessor {
    pub fn new(coeffs: EqCoefficients) -> Self {
        Self {
            current: coeffs,
            state: EMPTY_STATES,
            previous: coeffs,
            prev_state: EMPTY_STATES,
            xfade_left: 0,
        }
    }

    pub fn coefficients(&self) -> &EqCoefficients {
        &self.current
    }

    /// Cambia a `coeffs` con un fundido de [`RAMP_FRAMES`] frames (evita clics).
    pub fn update(&mut self, coeffs: EqCoefficients) {
        self.previous = self.current;
        self.prev_state = self.state;
        self.current = coeffs;
        self.xfade_left = RAMP_FRAMES;
    }

    /// Sustituye los coeficientes sin fundido y limpia el estado.
    pub fn replace(&mut self, coeffs: EqCoefficients) {
        self.current = coeffs;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.state = EMPTY_STATES;
        self.prev_state = EMPTY_STATES;
        self.xfade_left = 0;
    }

    /// Procesa un frame intercalado en el sitio (canales por encima de `MAX_DSP_CHANNELS` no se tocan).
    #[inline]
    pub fn process_frame(&mut self, frame: &mut [f32]) {
        if self.xfade_left == 0 {
            if self.current.active_len == 0 && (self.current.preamp - 1.0).abs() < 1e-6 {
                return;
            }
            for (sample, states) in frame.iter_mut().zip(self.state.iter_mut()) {
                *sample = run_bank(&self.current, states, f64::from(*sample)) as f32;
            }
            return;
        }
        let t = f64::from(self.xfade_left) / f64::from(RAMP_FRAMES);
        for ((sample, states), prev_states) in frame
            .iter_mut()
            .zip(self.state.iter_mut())
            .zip(self.prev_state.iter_mut())
        {
            let x = f64::from(*sample);
            let new = run_bank(&self.current, states, x);
            let old = run_bank(&self.previous, prev_states, x);
            *sample = (new + t * (old - new)) as f32;
        }
        self.xfade_left -= 1;
    }
}
