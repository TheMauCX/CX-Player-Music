/**
 * Matemáticas del ecualizador paramétrico para la UI (WP46).
 *
 * Los coeficientes biquad usan exactamente las mismas fórmulas del *Audio EQ Cookbook* que el motor
 * (`src-tauri/src/audio/dsp/biquad.rs`), incluidas las mismas cotas de seguridad, de modo que la
 * curva dibujada coincide con lo que se escucha. Módulo puro: sin DOM ni IPC.
 */

import type { EqBand, EqBandKind } from './ipc/types';

/** Límites del contrato `EqBand` / `EqState` (`docs/contracts/ipc.md` §2.10). */
export const EQ_MIN_FREQ_HZ = 20;
export const EQ_MAX_FREQ_HZ = 20000;
export const EQ_MIN_GAIN_DB = -24;
export const EQ_MAX_GAIN_DB = 24;
export const EQ_MIN_Q = 0.1;
export const EQ_MAX_Q = 10;
export const EQ_MIN_PREAMP_DB = -24;
export const EQ_MAX_PREAMP_DB = 12;
export const EQ_MAX_BANDS = 10;

/** Frecuencia de muestreo con la que se evalúa la respuesta dibujada. */
export const EQ_DISPLAY_SAMPLE_RATE = 48000;

export const EQ_BAND_KINDS: readonly EqBandKind[] = [
  'peaking',
  'lowShelf',
  'highShelf',
  'lowPass',
  'highPass',
];

export const EQ_BAND_KIND_LABELS: Readonly<Record<EqBandKind, string>> = {
  peaking: 'Campana',
  lowShelf: 'Estante grave',
  highShelf: 'Estante agudo',
  lowPass: 'Paso bajo',
  highPass: 'Paso alto',
};

/** Coeficientes normalizados (`a0 = 1`) de un biquad. */
export interface BiquadCoeffs {
  b0: number;
  b1: number;
  b2: number;
  a1: number;
  a2: number;
}

export const IDENTITY_BIQUAD: Readonly<BiquadCoeffs> = { b0: 1, b1: 0, b2: 0, a1: 0, a2: 0 };

function isFiniteCoeffs(c: BiquadCoeffs): boolean {
  return (
    Number.isFinite(c.b0) &&
    Number.isFinite(c.b1) &&
    Number.isFinite(c.b2) &&
    Number.isFinite(c.a1) &&
    Number.isFinite(c.a2)
  );
}

/**
 * Diseña un biquad del tipo `kind` centrado en `freqHz` (Audio EQ Cookbook).
 * `gainDb` se ignora en paso bajo/alto. Misma acotación que el motor: frecuencia entre 1 Hz y
 * 0.49·fs, Q mínimo 0.01; ante valores no finitos devuelve la identidad.
 */
export function designBiquad(
  kind: EqBandKind,
  freqHz: number,
  gainDb: number,
  q: number,
  sampleRate: number = EQ_DISPLAY_SAMPLE_RATE,
): BiquadCoeffs {
  const fs = Math.max(1, sampleRate);
  const f0 = Math.min(Math.max(freqHz, 1), fs * 0.49);
  const qq = Math.max(q, 0.01);
  const w0 = (2 * Math.PI * f0) / fs;
  const sinW0 = Math.sin(w0);
  const cosW0 = Math.cos(w0);
  const alpha = sinW0 / (2 * qq);
  const a = Math.pow(10, gainDb / 40);

  let b0: number;
  let b1: number;
  let b2: number;
  let a0: number;
  let a1: number;
  let a2: number;

  switch (kind) {
    case 'peaking':
      b0 = 1 + alpha * a;
      b1 = -2 * cosW0;
      b2 = 1 - alpha * a;
      a0 = 1 + alpha / a;
      a1 = -2 * cosW0;
      a2 = 1 - alpha / a;
      break;
    case 'lowShelf': {
      const t = 2 * Math.sqrt(a) * alpha;
      b0 = a * (a + 1 - (a - 1) * cosW0 + t);
      b1 = 2 * a * (a - 1 - (a + 1) * cosW0);
      b2 = a * (a + 1 - (a - 1) * cosW0 - t);
      a0 = a + 1 + (a - 1) * cosW0 + t;
      a1 = -2 * (a - 1 + (a + 1) * cosW0);
      a2 = a + 1 + (a - 1) * cosW0 - t;
      break;
    }
    case 'highShelf': {
      const t = 2 * Math.sqrt(a) * alpha;
      b0 = a * (a + 1 + (a - 1) * cosW0 + t);
      b1 = -2 * a * (a - 1 + (a + 1) * cosW0);
      b2 = a * (a + 1 + (a - 1) * cosW0 - t);
      a0 = a + 1 - (a - 1) * cosW0 + t;
      a1 = 2 * (a - 1 - (a + 1) * cosW0);
      a2 = a + 1 - (a - 1) * cosW0 - t;
      break;
    }
    case 'lowPass':
      b0 = (1 - cosW0) / 2;
      b1 = 1 - cosW0;
      b2 = (1 - cosW0) / 2;
      a0 = 1 + alpha;
      a1 = -2 * cosW0;
      a2 = 1 - alpha;
      break;
    case 'highPass':
      b0 = (1 + cosW0) / 2;
      b1 = -(1 + cosW0);
      b2 = (1 + cosW0) / 2;
      a0 = 1 + alpha;
      a1 = -2 * cosW0;
      a2 = 1 - alpha;
      break;
  }

  if (!Number.isFinite(a0) || Math.abs(a0) < Number.EPSILON) return { ...IDENTITY_BIQUAD };
  const coeffs: BiquadCoeffs = { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 };
  return isFiniteCoeffs(coeffs) ? coeffs : { ...IDENTITY_BIQUAD };
}

/** `true` si los polos están dentro del círculo unidad (triángulo de estabilidad). */
export function isStableBiquad(c: BiquadCoeffs): boolean {
  return Math.abs(c.a2) < 1 && Math.abs(c.a1) < 1 + c.a2;
}

/** Respuesta en magnitud (dB) de un biquad en `freqHz`. */
export function biquadMagnitudeDb(
  c: BiquadCoeffs,
  freqHz: number,
  sampleRate: number = EQ_DISPLAY_SAMPLE_RATE,
): number {
  const w = (2 * Math.PI * freqHz) / Math.max(1, sampleRate);
  const s1 = Math.sin(w);
  const c1 = Math.cos(w);
  const s2 = Math.sin(2 * w);
  const c2 = Math.cos(2 * w);
  const numRe = c.b0 + c.b1 * c1 + c.b2 * c2;
  const numIm = -(c.b1 * s1 + c.b2 * s2);
  const denRe = 1 + c.a1 * c1 + c.a2 * c2;
  const denIm = -(c.a1 * s1 + c.a2 * s2);
  const num = Math.hypot(numRe, numIm);
  const den = Math.max(Math.hypot(denRe, denIm), Number.MIN_VALUE);
  return 20 * Math.log10(Math.max(num / den, Number.MIN_VALUE));
}

/** Respuesta (dB) de una sola banda en `freqHz`. */
export function bandResponseDb(
  band: EqBand,
  freqHz: number,
  sampleRate: number = EQ_DISPLAY_SAMPLE_RATE,
): number {
  const coeffs = designBiquad(band.kind, band.freqHz, band.gainDb, band.q, sampleRate);
  return biquadMagnitudeDb(coeffs, freqHz, sampleRate);
}

/**
 * Respuesta combinada (dB) de todas las bandas más la preamplificación en `freqHz`.
 * Los filtros están en serie, por lo que las respuestas en dB se suman.
 */
export function combinedResponseDb(
  bands: readonly EqBand[],
  preampDb: number,
  freqHz: number,
  sampleRate: number = EQ_DISPLAY_SAMPLE_RATE,
): number {
  let total = preampDb;
  for (const band of bands) total += bandResponseDb(band, freqHz, sampleRate);
  return total;
}

/** Frecuencias espaciadas logarítmicamente entre 20 Hz y 20 kHz (`count` ≥ 2). */
export function logFrequencies(count: number): number[] {
  const n = Math.max(2, Math.floor(count));
  const out: number[] = [];
  for (let i = 0; i < n; i++) out.push(ratioToFreq(i / (n - 1)));
  return out;
}

/**
 * Curva combinada muestreada: `count` puntos log-espaciados con su respuesta en dB.
 * Los coeficientes se calculan una sola vez por banda.
 */
export function combinedCurve(
  bands: readonly EqBand[],
  preampDb: number,
  count: number,
  sampleRate: number = EQ_DISPLAY_SAMPLE_RATE,
): { freqs: number[]; db: number[] } {
  const freqs = logFrequencies(count);
  const coeffs = bands.map((b) => designBiquad(b.kind, b.freqHz, b.gainDb, b.q, sampleRate));
  const db = freqs.map((f) => {
    let total = preampDb;
    for (const c of coeffs) total += biquadMagnitudeDb(c, f, sampleRate);
    return total;
  });
  return { freqs, db };
}

const LOG_MIN = Math.log(EQ_MIN_FREQ_HZ);
const LOG_SPAN = Math.log(EQ_MAX_FREQ_HZ) - LOG_MIN;

/** Posición horizontal normalizada (0..1) de una frecuencia en escala logarítmica. */
export function freqToRatio(freqHz: number): number {
  const f = Math.min(Math.max(freqHz, EQ_MIN_FREQ_HZ), EQ_MAX_FREQ_HZ);
  return (Math.log(f) - LOG_MIN) / LOG_SPAN;
}

/** Inversa de `freqToRatio`. */
export function ratioToFreq(ratio: number): number {
  const r = Math.min(Math.max(ratio, 0), 1);
  return Math.exp(LOG_MIN + r * LOG_SPAN);
}

/** Posición vertical normalizada (0 = arriba/+24 dB, 1 = abajo/−24 dB). */
export function gainToRatio(gainDb: number): number {
  const g = Math.min(Math.max(gainDb, EQ_MIN_GAIN_DB), EQ_MAX_GAIN_DB);
  return (EQ_MAX_GAIN_DB - g) / (EQ_MAX_GAIN_DB - EQ_MIN_GAIN_DB);
}

/** Inversa de `gainToRatio`. */
export function ratioToGain(ratio: number): number {
  const r = Math.min(Math.max(ratio, 0), 1);
  return EQ_MAX_GAIN_DB - r * (EQ_MAX_GAIN_DB - EQ_MIN_GAIN_DB);
}

export function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return Math.min(Math.max(value, min), max);
}

/** Redondea a `step` (p. ej. 0.1 dB) evitando ruido de coma flotante. */
export function roundTo(value: number, step: number): number {
  const decimals = Math.max(0, Math.ceil(-Math.log10(step)));
  return Number((Math.round(value / step) * step).toFixed(decimals));
}

export function clampFreq(freqHz: number): number {
  return clamp(freqHz, EQ_MIN_FREQ_HZ, EQ_MAX_FREQ_HZ);
}

export function clampGain(gainDb: number): number {
  return clamp(gainDb, EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB);
}

export function clampQ(q: number): number {
  return clamp(q, EQ_MIN_Q, EQ_MAX_Q);
}

export function clampPreamp(preampDb: number): number {
  return clamp(preampDb, EQ_MIN_PREAMP_DB, EQ_MAX_PREAMP_DB);
}

/** Devuelve la banda con todos sus campos dentro de los rangos del contrato. */
export function clampBand(band: EqBand): EqBand {
  return {
    kind: band.kind,
    freqHz: roundTo(clampFreq(band.freqHz), 0.1),
    gainDb: roundTo(clampGain(band.gainDb), 0.1),
    q: roundTo(clampQ(band.q), 0.01),
  };
}

/** `true` si el tipo de filtro ignora la ganancia (paso bajo/alto). */
export function bandIgnoresGain(kind: EqBandKind): boolean {
  return kind === 'lowPass' || kind === 'highPass';
}

/**
 * Frecuencia sugerida para una banda nueva: el punto medio (en escala log) del mayor hueco entre
 * las bandas existentes y los extremos del rango audible.
 */
export function suggestNewBandFreq(bands: readonly EqBand[]): number {
  const ratios = bands.map((b) => freqToRatio(b.freqHz)).sort((a, b) => a - b);
  const edges = [0, ...ratios, 1];
  let bestGap = -1;
  let bestMid = 0.5;
  for (let i = 0; i < edges.length - 1; i++) {
    const gap = edges[i + 1] - edges[i];
    if (gap > bestGap) {
      bestGap = gap;
      bestMid = (edges[i] + edges[i + 1]) / 2;
    }
  }
  return roundTo(ratioToFreq(bestMid), 1);
}

/** Banda nueva neutra (ganancia 0 dB) del tipo indicado. */
export function createBand(kind: EqBandKind, freqHz: number): EqBand {
  return clampBand({ kind, freqHz, gainDb: 0, q: kind === 'peaking' ? 1 : 0.71 });
}

/** Etiqueta corta de frecuencia: `250 Hz`, `1.5 kHz`. */
export function formatFreq(freqHz: number): string {
  if (freqHz >= 1000) {
    const k = freqHz / 1000;
    return `${Number.isInteger(k) ? k : k.toFixed(k >= 10 ? 1 : 2).replace(/\.?0+$/, '')} kHz`;
  }
  return `${Math.round(freqHz)} Hz`;
}

/** Etiqueta de ganancia con signo: `+3.0 dB`, `-1.5 dB`. */
export function formatGain(gainDb: number): string {
  const v = roundTo(gainDb, 0.1);
  return `${v > 0 ? '+' : ''}${v.toFixed(1)} dB`;
}
