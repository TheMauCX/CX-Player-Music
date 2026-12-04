//! Importación de perfiles AutoEQ en formato "ParametricEQ.txt".
//!
//! ```text
//! Preamp: -6.2 dB
//! Filter 1: ON LSC Fc 105 Hz Gain 6.5 dB Q 0.70
//! Filter 2: ON PK Fc 2000 Hz Gain -1.9 dB Q 1.87
//! Filter 3: OFF PK Fc 3000 Hz Gain 0.0 dB Q 1.00
//! ```

use crate::error::{AppError, AppResult};
use crate::state::{EqBand, EqBandKind};

use super::eq::{validate_eq, MAX_EQ_BANDS};

/// Q por defecto cuando el filtro no la declara (Butterworth).
const DEFAULT_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn parse_number(token: Option<&str>, what: &str, line_no: usize) -> AppResult<f32> {
    token
        .map(|t| t.trim_end_matches(','))
        .and_then(|t| t.parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .ok_or_else(|| {
            AppError::InvalidInput(format!(
                "AutoEQ: valor de {what} inválido en la línea {line_no}"
            ))
        })
}

fn parse_kind(token: &str, line_no: usize) -> AppResult<EqBandKind> {
    match token.to_ascii_uppercase().as_str() {
        "PK" | "PEQ" => Ok(EqBandKind::Peaking),
        "LSC" | "LS" | "LSQ" => Ok(EqBandKind::LowShelf),
        "HSC" | "HS" | "HSQ" => Ok(EqBandKind::HighShelf),
        "LP" | "LPQ" => Ok(EqBandKind::LowPass),
        "HP" | "HPQ" => Ok(EqBandKind::HighPass),
        other => Err(AppError::InvalidInput(format!(
            "AutoEQ: tipo de filtro no admitido '{other}' en la línea {line_no}"
        ))),
    }
}

/// Analiza un "ParametricEQ.txt" de AutoEQ y devuelve `(preamp_db, bandas)`.
///
/// Ignora los filtros `OFF`; más de [`MAX_EQ_BANDS`] filtros activos o valores fuera de
/// rango producen `INVALID_INPUT`.
pub fn parse_autoeq(text: &str) -> AppResult<(f32, Vec<EqBand>)> {
    let mut preamp_db: Option<f32> = None;
    let mut bands: Vec<EqBand> = Vec::new();
    let mut saw_filter = false;

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((head, rest)) = line.split_once(':') else {
            continue;
        };
        let head = head.trim().to_ascii_lowercase();

        if head == "preamp" {
            let mut tokens = rest.split_whitespace();
            preamp_db = Some(parse_number(tokens.next(), "preamplificación", line_no)?);
            continue;
        }
        if !head.starts_with("filter") {
            continue;
        }
        saw_filter = true;

        let mut tokens = rest.split_whitespace();
        let state = tokens.next().unwrap_or_default().to_ascii_uppercase();
        if state == "OFF" {
            continue;
        }
        if state != "ON" {
            return Err(AppError::InvalidInput(format!(
                "AutoEQ: estado de filtro inválido en la línea {line_no}"
            )));
        }
        let kind = parse_kind(tokens.next().unwrap_or_default(), line_no)?;

        let mut freq_hz: Option<f32> = None;
        let mut gain_db = 0.0_f32;
        let mut q = DEFAULT_Q;
        while let Some(key) = tokens.next() {
            match key.to_ascii_lowercase().as_str() {
                "fc" => freq_hz = Some(parse_number(tokens.next(), "frecuencia", line_no)?),
                "gain" => gain_db = parse_number(tokens.next(), "ganancia", line_no)?,
                "q" => q = parse_number(tokens.next(), "Q", line_no)?,
                // Unidades ("Hz", "dB") y claves desconocidas se ignoran.
                _ => {}
            }
        }
        let freq_hz = freq_hz.ok_or_else(|| {
            AppError::InvalidInput(format!("AutoEQ: falta Fc en la línea {line_no}"))
        })?;

        if bands.len() >= MAX_EQ_BANDS {
            return Err(AppError::InvalidInput(format!(
                "AutoEQ: el perfil tiene más de {MAX_EQ_BANDS} filtros activos"
            )));
        }
        bands.push(EqBand {
            kind,
            freq_hz,
            gain_db,
            q,
        });
    }

    if preamp_db.is_none() && !saw_filter {
        return Err(AppError::InvalidInput(
            "El archivo no parece un ParametricEQ.txt de AutoEQ".into(),
        ));
    }
    let preamp_db = preamp_db.unwrap_or(0.0);
    validate_eq(preamp_db, &bands)?;
    Ok((preamp_db, bands))
}
