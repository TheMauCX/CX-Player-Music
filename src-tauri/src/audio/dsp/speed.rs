//! Velocidad de reproducción dentro del *callback* de audio.
//!
//! - [`SpeedMode::Resample`]: remuestreo con interpolación lineal (cambia el tono).
//! - [`SpeedMode::Stretch`]: estiramiento temporal WSOLA propio (conserva el tono).
//!
//! Todos los búferes se reservan en [`SpeedProcessor::new`] (hilo de control, al construir la
//! fuente); [`SpeedProcessor::next_frame`] no asigna, no bloquea y no entra en pánico.

use std::f32::consts::PI;

use super::MAX_DSP_CHANNELS;

/// Velocidad mínima admitida (`DspConfig.speed`).
pub const MIN_SPEED: f32 = 0.5;
/// Velocidad máxima admitida (`DspConfig.speed`).
pub const MAX_SPEED: f32 = 2.0;

/// Ventana WSOLA completa (dos saltos de síntesis).
const WINDOW_SECS: f64 = 0.030;
/// Tolerancia de búsqueda del mejor solapamiento (± segundos).
const TOLERANCE_SECS: f64 = 0.008;
/// Paso de la búsqueda gruesa (frames) y del submuestreo de la correlación.
const COARSE_STEP: usize = 4;
/// Radio de la búsqueda fina alrededor del mejor candidato grueso.
const FINE_RADIUS: usize = COARSE_STEP;

/// Algoritmo de cambio de velocidad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedMode {
    /// Interpolación lineal: más rápido = más agudo.
    Resample,
    /// WSOLA: conserva el tono.
    Stretch,
}

impl SpeedMode {
    pub fn from_preserve_pitch(preserve_pitch: bool) -> Self {
        if preserve_pitch {
            Self::Stretch
        } else {
            Self::Resample
        }
    }
}

/// Procesador de velocidad por fuente. Lee frames intercalados con un cierre `read` y entrega
/// frames de salida a la frecuencia original.
pub struct SpeedProcessor {
    channels: usize,
    mode: Option<SpeedMode>,
    eof: bool,
    // Remuestreo lineal
    rs_a: [f32; MAX_DSP_CHANNELS],
    rs_b: [f32; MAX_DSP_CHANNELS],
    rs_t: f64,
    rs_primed: bool,
    // WSOLA
    hop: usize,
    tolerance: usize,
    window: Vec<f32>,
    input: Vec<f32>,
    capacity: usize,
    in_frames: usize,
    nominal: f64,
    natural: usize,
    first_block: bool,
    flushed: bool,
    tail: Vec<f32>,
    out: Vec<f32>,
    out_len: usize,
    out_pos: usize,
}

impl SpeedProcessor {
    /// Reserva los búferes para `channels` canales a `sample_rate` (fuera del hilo de audio).
    pub fn new(sample_rate: u32, channels: u16) -> Self {
        let channels = usize::from(channels).clamp(1, MAX_DSP_CHANNELS);
        let rate = f64::from(sample_rate.max(1));
        let hop = ((rate * WINDOW_SECS / 2.0).round() as usize).max(32);
        let tolerance = ((rate * TOLERANCE_SECS).round() as usize).max(8);
        let w = 2 * hop;
        // Periodo de Hann: la suma de dos ventanas desplazadas `hop` es exactamente 1.
        let window = (0..w)
            .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / w as f32).cos())
            .collect();
        let capacity = 2 * (w + hop + 2 * tolerance) + 16;
        Self {
            channels,
            mode: None,
            eof: false,
            rs_a: [0.0; MAX_DSP_CHANNELS],
            rs_b: [0.0; MAX_DSP_CHANNELS],
            rs_t: 0.0,
            rs_primed: false,
            hop,
            tolerance,
            window,
            input: vec![0.0; capacity * channels],
            capacity,
            in_frames: 0,
            nominal: 0.0,
            natural: 0,
            first_block: true,
            flushed: false,
            tail: vec![0.0; hop * channels],
            out: vec![0.0; hop * channels],
            out_len: 0,
            out_pos: 0,
        }
    }

    /// `true` si el procesador se creó para al menos `channels` canales.
    pub fn supports(&self, channels: usize) -> bool {
        channels <= self.channels
    }

    /// `true` si hay estado intermedio (se está aplicando un cambio de velocidad).
    pub fn is_active(&self) -> bool {
        self.mode.is_some()
    }

    /// Descarta todo el estado intermedio (seek, cambio de modo o vuelta a 1.0×).
    pub fn reset(&mut self) {
        self.mode = None;
        self.eof = false;
        self.rs_primed = false;
        self.rs_t = 0.0;
        self.in_frames = 0;
        self.nominal = 0.0;
        self.natural = 0;
        self.first_block = true;
        self.flushed = false;
        self.tail.fill(0.0);
        self.out_len = 0;
        self.out_pos = 0;
    }

    /// Produce el siguiente frame de salida en `out[..channels]`.
    ///
    /// `read` rellena un frame de entrada y devuelve `false` al final de la pista.
    /// Devuelve `false` cuando no quedan frames.
    #[inline]
    pub fn next_frame<F>(
        &mut self,
        mut read: F,
        speed: f32,
        mode: SpeedMode,
        out: &mut [f32],
    ) -> bool
    where
        F: FnMut(&mut [f32]) -> bool,
    {
        if self.mode != Some(mode) {
            self.reset();
            self.mode = Some(mode);
        }
        let speed = if speed.is_finite() {
            f64::from(speed.clamp(MIN_SPEED, MAX_SPEED))
        } else {
            1.0
        };
        match mode {
            SpeedMode::Resample => self.resample_next(&mut read, speed, out),
            SpeedMode::Stretch => loop {
                if self.out_pos < self.out_len {
                    let ch = self.channels;
                    let start = self.out_pos * ch;
                    if let Some(frame) = self.out.get(start..start + ch) {
                        for (o, s) in out.iter_mut().zip(frame.iter()) {
                            *o = *s;
                        }
                    }
                    self.out_pos += 1;
                    return true;
                }
                if !self.produce_block(&mut read, speed) {
                    return false;
                }
            },
        }
    }

    fn resample_next<F>(&mut self, read: &mut F, speed: f64, out: &mut [f32]) -> bool
    where
        F: FnMut(&mut [f32]) -> bool,
    {
        let ch = self.channels;
        if !self.rs_primed {
            let Some(a) = self.rs_a.get_mut(..ch) else {
                return false;
            };
            if !read(a) {
                return false;
            }
            let ok_b = match self.rs_b.get_mut(..ch) {
                Some(b) => read(b),
                None => false,
            };
            if !ok_b {
                self.rs_b = self.rs_a;
                self.eof = true;
            }
            self.rs_t = 0.0;
            self.rs_primed = true;
        }
        while self.rs_t >= 1.0 {
            if self.eof {
                return false;
            }
            self.rs_a = self.rs_b;
            let ok = match self.rs_b.get_mut(..ch) {
                Some(b) => read(b),
                None => false,
            };
            if !ok {
                self.eof = true;
                return false;
            }
            self.rs_t -= 1.0;
        }
        let t = self.rs_t as f32;
        for ((o, a), b) in out
            .iter_mut()
            .zip(self.rs_a.iter())
            .zip(self.rs_b.iter())
            .take(ch)
        {
            *o = *a + (*b - *a) * t;
        }
        self.rs_t += speed;
        true
    }

    /// Lee frames de entrada hasta tener `upto` en el búfer (o hasta el final de la pista).
    fn fill<F>(&mut self, read: &mut F, upto: usize)
    where
        F: FnMut(&mut [f32]) -> bool,
    {
        let ch = self.channels;
        let upto = upto.min(self.capacity);
        while self.in_frames < upto && !self.eof {
            let start = self.in_frames * ch;
            let ok = match self.input.get_mut(start..start + ch) {
                Some(frame) => read(frame),
                None => false,
            };
            if !ok {
                self.eof = true;
                break;
            }
            self.in_frames += 1;
        }
    }

    /// Similitud (correlación normalizada, mezcla mono) entre la entrada en `cand` y la
    /// continuación natural del segmento anterior.
    fn score(&self, cand: usize, stride: usize) -> f32 {
        let ch = self.channels;
        let mut dot = 0.0_f32;
        let mut energy = 0.0_f32;
        let mut i = 0;
        while i < self.hop {
            let a = (cand + i) * ch;
            let b = (self.natural + i) * ch;
            let (Some(x), Some(y)) = (self.input.get(a..a + ch), self.input.get(b..b + ch)) else {
                break;
            };
            let xs: f32 = x.iter().sum();
            let ys: f32 = y.iter().sum();
            dot += xs * ys;
            energy += xs * xs;
            i += stride;
        }
        dot / (energy + 1e-9).sqrt()
    }

    /// Busca el inicio del segmento que mejor continúa la salida, en `nom ± tolerance`.
    fn search(&self, nom: usize, w: usize) -> usize {
        if self.natural + self.hop > self.in_frames || self.in_frames < w {
            return nom;
        }
        let lo = nom.saturating_sub(self.tolerance);
        let hi = (nom + self.tolerance).min(self.in_frames - w);
        if lo >= hi {
            return nom.min(hi);
        }
        let mut best = lo;
        let mut best_score = f32::NEG_INFINITY;
        let mut c = lo;
        while c <= hi {
            let s = self.score(c, COARSE_STEP);
            if s > best_score {
                best_score = s;
                best = c;
            }
            c += COARSE_STEP;
        }
        let fine_lo = best.saturating_sub(FINE_RADIUS).max(lo);
        let fine_hi = (best + FINE_RADIUS).min(hi);
        let mut best_fine = best;
        let mut best_fine_score = f32::NEG_INFINITY;
        for c in fine_lo..=fine_hi {
            let s = self.score(c, 1);
            if s > best_fine_score {
                best_fine_score = s;
                best_fine = c;
            }
        }
        best_fine
    }

    /// Sintetiza `hop` frames de salida (solapamiento-suma de ventanas de Hann).
    fn produce_block<F>(&mut self, read: &mut F, speed: f64) -> bool
    where
        F: FnMut(&mut [f32]) -> bool,
    {
        let ch = self.channels;
        let hop = self.hop;
        let w = 2 * hop;

        // Compactar: descartar la entrada que ya no puede volver a usarse (sin asignar).
        let nom = self.nominal.max(0.0) as usize;
        let low = if self.first_block {
            nom
        } else {
            nom.saturating_sub(self.tolerance).min(self.natural)
        }
        .min(self.in_frames);
        if low > 0 {
            self.input.copy_within(low * ch..self.in_frames * ch, 0);
            self.in_frames -= low;
            self.nominal -= low as f64;
            self.natural = self.natural.saturating_sub(low);
        }

        let nom = self.nominal.max(0.0) as usize;
        let need = if self.first_block {
            nom + w
        } else {
            (nom + self.tolerance + w).max(self.natural + hop)
        };
        self.fill(read, need);

        let cand = if self.first_block {
            nom
        } else {
            self.search(nom, w)
        };
        if cand + w > self.in_frames {
            // Final de la pista: se entrega la cola del último segmento y se termina.
            if self.flushed || self.first_block {
                return false;
            }
            self.flushed = true;
            let (out, tail) = (&mut self.out, &self.tail);
            for (o, t) in out.iter_mut().zip(tail.iter()) {
                *o = *t;
            }
            self.out_len = hop;
            self.out_pos = 0;
            return true;
        }

        let (Some(seg), Some((head_w, tail_w))) = (
            self.input.get(cand * ch..(cand + w) * ch),
            self.window.split_at_checked(hop),
        ) else {
            return false;
        };
        let (seg_head, seg_tail) = seg.split_at(hop * ch);
        for i in 0..hop {
            let wh = head_w.get(i).copied().unwrap_or(0.0);
            let wt = tail_w.get(i).copied().unwrap_or(0.0);
            for k in 0..ch {
                let idx = i * ch + k;
                let x_head = seg_head.get(idx).copied().unwrap_or(0.0);
                let x_tail = seg_tail.get(idx).copied().unwrap_or(0.0);
                let prev = self.tail.get(idx).copied().unwrap_or(0.0);
                if let Some(o) = self.out.get_mut(idx) {
                    // El primer bloque sale tal cual (equivale a una ventana previa completa).
                    *o = if self.first_block {
                        x_head
                    } else {
                        prev + wh * x_head
                    };
                }
                if let Some(t) = self.tail.get_mut(idx) {
                    *t = wt * x_tail;
                }
            }
        }
        self.out_len = hop;
        self.out_pos = 0;
        self.natural = cand + hop;
        self.nominal += hop as f64 * speed;
        self.first_block = false;
        true
    }
}
