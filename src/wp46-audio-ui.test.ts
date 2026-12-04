import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

declare const process: { cwd: () => string };

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
  convertFileSrc: (p: string) => p,
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(),
}));

import {
  EQ_BAND_KINDS,
  EQ_MAX_BANDS,
  EQ_MAX_FREQ_HZ,
  EQ_MAX_GAIN_DB,
  EQ_MAX_PREAMP_DB,
  EQ_MAX_Q,
  EQ_MIN_FREQ_HZ,
  EQ_MIN_GAIN_DB,
  EQ_MIN_PREAMP_DB,
  EQ_MIN_Q,
  bandIgnoresGain,
  bandResponseDb,
  biquadMagnitudeDb,
  clampBand,
  clampPreamp,
  combinedCurve,
  combinedResponseDb,
  createBand,
  designBiquad,
  formatFreq,
  formatGain,
  freqToRatio,
  gainToRatio,
  isStableBiquad,
  logFrequencies,
  ratioToFreq,
  ratioToGain,
  suggestNewBandFreq,
} from './lib/eq-math';
import {
  DEFAULT_DSP_CONFIG,
  eqSavePreset,
  playerSetDsp,
  playerSetEq,
  resetMockAudioV3,
  type DspConfig,
  type EqBand,
  type EqState,
} from './lib/ipc';
import { PlayerStore } from './lib/stores/player.svelte';
import { settingsStore } from './lib/stores/settings.svelte';

const HASH = String.fromCharCode(35);
const FS = 48000;

function readWorkspaceFile(rel: string): string {
  // Normaliza CRLF → LF: en Windows (CI) el checkout puede convertir los saltos de línea.
  return (fs.readFileSync(path.resolve(process.cwd(), rel), 'utf-8') as string).replace(
    /\r\n/g,
    '\n',
  );
}

describe('WP46 eq-math: coeficientes biquad (Audio EQ Cookbook, mismas fórmulas que el motor)', () => {
  it('paso bajo Butterworth de 1 kHz a 48 kHz coincide con los coeficientes conocidos', () => {
    // Valores de referencia (bilineal de 2.º orden, p. ej. scipy.signal.butter(2, 1000 / 24000)).
    const c = designBiquad('lowPass', 1000, 0, Math.SQRT1_2, FS);
    expect(c.b0).toBeCloseTo(0.00391613, 6);
    expect(c.b1).toBeCloseTo(0.00783225, 6);
    expect(c.b2).toBeCloseTo(0.00391613, 6);
    expect(c.a1).toBeCloseTo(-1.81534108, 6);
    expect(c.a2).toBeCloseTo(0.83100559, 6);
  });

  it('paso bajo y paso alto atenúan 3.01 dB en la frecuencia de corte con Q = 1/√2', () => {
    const lp = designBiquad('lowPass', 2000, 0, Math.SQRT1_2, FS);
    const hp = designBiquad('highPass', 2000, 0, Math.SQRT1_2, FS);
    expect(biquadMagnitudeDb(lp, 2000, FS)).toBeCloseTo(-3.0103, 2);
    expect(biquadMagnitudeDb(hp, 2000, FS)).toBeCloseTo(-3.0103, 2);
    expect(biquadMagnitudeDb(lp, 20, FS)).toBeCloseTo(0, 2);
    expect(biquadMagnitudeDb(hp, 20000, FS)).toBeCloseTo(0, 0);
    expect(biquadMagnitudeDb(lp, 20000, FS)).toBeLessThan(-30);
    expect(biquadMagnitudeDb(hp, 20, FS)).toBeLessThan(-30);
  });

  it('una campana tiene exactamente su ganancia en el centro y 0 dB lejos de él', () => {
    for (const gain of [-12, -3, 0, 4.5, 12]) {
      const c = designBiquad('peaking', 1000, gain, 1, FS);
      expect(biquadMagnitudeDb(c, 1000, FS)).toBeCloseTo(gain, 6);
      expect(biquadMagnitudeDb(c, 20, FS)).toBeCloseTo(0, 1);
    }
    const flat = designBiquad('peaking', 1000, 0, 1, FS);
    expect(flat.b0).toBeCloseTo(1, 12);
    expect(flat.b1).toBeCloseTo(flat.a1, 12);
    expect(flat.b2).toBeCloseTo(flat.a2, 12);
  });

  it('una campana más estrecha (Q alto) afecta a menos frecuencias que una ancha', () => {
    const narrow = designBiquad('peaking', 1000, 6, 8, FS);
    const wide = designBiquad('peaking', 1000, 6, 0.5, FS);
    expect(biquadMagnitudeDb(narrow, 2000, FS)).toBeLessThan(biquadMagnitudeDb(wide, 2000, FS));
  });

  it('los estantes llegan a su ganancia completa en su extremo y a 0 dB en el opuesto', () => {
    const low = designBiquad('lowShelf', 200, 6, 0.7, FS);
    const high = designBiquad('highShelf', 6000, 6, 0.7, FS);
    expect(biquadMagnitudeDb(low, 20, FS)).toBeCloseTo(6, 1);
    expect(biquadMagnitudeDb(low, 16000, FS)).toBeCloseTo(0, 1);
    expect(biquadMagnitudeDb(high, 20, FS)).toBeCloseTo(0, 1);
    expect(biquadMagnitudeDb(high, 20000, FS)).toBeGreaterThan(5.5);
    // Punto medio del estante = mitad de la ganancia (en dB).
    expect(biquadMagnitudeDb(low, 200, FS)).toBeCloseTo(3, 1);
    expect(biquadMagnitudeDb(high, 6000, FS)).toBeCloseTo(3, 1);
  });

  it('todos los tipos son estables y finitos en todo el rango del contrato', () => {
    const freqs = [EQ_MIN_FREQ_HZ, 100, 1000, 10000, EQ_MAX_FREQ_HZ];
    const gains = [EQ_MIN_GAIN_DB, 0, EQ_MAX_GAIN_DB];
    const qs = [EQ_MIN_Q, 1, EQ_MAX_Q];
    for (const kind of EQ_BAND_KINDS) {
      for (const f of freqs) {
        for (const g of gains) {
          for (const q of qs) {
            for (const rate of [44100, 48000, 96000]) {
              const c = designBiquad(kind, f, g, q, rate);
              expect(isStableBiquad(c), `${kind} ${f} Hz ${g} dB Q ${q} @${rate}`).toBe(true);
              expect(Number.isFinite(biquadMagnitudeDb(c, 1000, rate))).toBe(true);
            }
          }
        }
      }
    }
  });

  it('acota frecuencias fuera de rango igual que el motor (sin NaN) y entradas no finitas dan identidad', () => {
    const above = designBiquad('peaking', 40000, 6, 1, FS);
    expect(Number.isFinite(above.b0)).toBe(true);
    expect(isStableBiquad(above)).toBe(true);
    const nan = designBiquad('peaking', Number.NaN, 6, 1, FS);
    expect(nan).toEqual({ b0: 1, b1: 0, b2: 0, a1: 0, a2: 0 });
  });

  it('la paso bajo/alto ignora la ganancia', () => {
    const a = designBiquad('lowPass', 1000, 0, 1, FS);
    const b = designBiquad('lowPass', 1000, 20, 1, FS);
    expect(b).toEqual(a);
    expect(bandIgnoresGain('lowPass')).toBe(true);
    expect(bandIgnoresGain('highPass')).toBe(true);
    expect(bandIgnoresGain('peaking')).toBe(false);
  });

  it('la respuesta combinada suma bandas y preamplificación (filtros en serie)', () => {
    const bands: EqBand[] = [
      { kind: 'peaking', freqHz: 100, gainDb: 6, q: 1 },
      { kind: 'peaking', freqHz: 5000, gainDb: -4, q: 1 },
    ];
    const total = combinedResponseDb(bands, -2, 100, FS);
    const expected = -2 + bandResponseDb(bands[0], 100, FS) + bandResponseDb(bands[1], 100, FS);
    expect(total).toBeCloseTo(expected, 10);
    expect(combinedResponseDb([], -6, 1000, FS)).toBeCloseTo(-6, 10);
    expect(combinedResponseDb(bands, 0, 100, FS)).toBeGreaterThan(5.5);
  });

  it('combinedCurve muestrea 20 Hz..20 kHz en escala logarítmica', () => {
    const { freqs, db } = combinedCurve([], 3, 5);
    expect(freqs).toHaveLength(5);
    expect(db).toEqual([3, 3, 3, 3, 3]);
    expect(freqs[0]).toBeCloseTo(20, 6);
    expect(freqs[4]).toBeCloseTo(20000, 4);
    // Misma razón entre puntos consecutivos = escala logarítmica.
    const r1 = freqs[1] / freqs[0];
    const r2 = freqs[3] / freqs[2];
    expect(r1).toBeCloseTo(r2, 6);
    expect(logFrequencies(2)).toHaveLength(2);
  });
});

describe('WP46 eq-math: mapeo de la curva, rangos y formato', () => {
  it('el eje de frecuencia es logarítmico y reversible', () => {
    expect(freqToRatio(20)).toBeCloseTo(0, 12);
    expect(freqToRatio(20000)).toBeCloseTo(1, 12);
    // 632 Hz ≈ media geométrica de 20 y 20000 → centro del eje.
    expect(freqToRatio(Math.sqrt(20 * 20000))).toBeCloseTo(0.5, 12);
    for (const f of [20, 31.5, 440, 1000, 9999, 20000]) {
      expect(ratioToFreq(freqToRatio(f))).toBeCloseTo(f, 6);
    }
    expect(freqToRatio(5)).toBe(0);
    expect(freqToRatio(1e6)).toBe(1);
  });

  it('el eje de ganancia va de +24 (arriba) a -24 dB (abajo) y es reversible', () => {
    expect(gainToRatio(EQ_MAX_GAIN_DB)).toBe(0);
    expect(gainToRatio(0)).toBe(0.5);
    expect(gainToRatio(EQ_MIN_GAIN_DB)).toBe(1);
    for (const g of [-24, -7.5, 0, 3.3, 24]) {
      expect(ratioToGain(gainToRatio(g))).toBeCloseTo(g, 10);
    }
    expect(ratioToGain(-1)).toBe(EQ_MAX_GAIN_DB);
    expect(ratioToGain(2)).toBe(EQ_MIN_GAIN_DB);
  });

  it('clampBand deja siempre las bandas dentro de los rangos del contrato', () => {
    const wild = clampBand({ kind: 'peaking', freqHz: 1e6, gainDb: 99, q: 99 });
    expect(wild).toEqual({
      kind: 'peaking',
      freqHz: EQ_MAX_FREQ_HZ,
      gainDb: EQ_MAX_GAIN_DB,
      q: EQ_MAX_Q,
    });
    const low = clampBand({ kind: 'lowShelf', freqHz: -5, gainDb: -99, q: 0 });
    expect(low).toEqual({
      kind: 'lowShelf',
      freqHz: EQ_MIN_FREQ_HZ,
      gainDb: EQ_MIN_GAIN_DB,
      q: EQ_MIN_Q,
    });
    const nan = clampBand({
      kind: 'peaking',
      freqHz: Number.NaN,
      gainDb: Number.NaN,
      q: Number.NaN,
    });
    expect(nan.freqHz).toBe(EQ_MIN_FREQ_HZ);
    expect(nan.gainDb).toBe(EQ_MIN_GAIN_DB);
    expect(nan.q).toBe(EQ_MIN_Q);
  });

  it('límites del EQ: máx. 10 bandas, preamp -24..12 dB', () => {
    expect(EQ_MAX_BANDS).toBe(10);
    expect(EQ_MIN_PREAMP_DB).toBe(-24);
    expect(EQ_MAX_PREAMP_DB).toBe(12);
    expect(clampPreamp(-99)).toBe(-24);
    expect(clampPreamp(99)).toBe(12);
    expect(clampPreamp(-6.5)).toBe(-6.5);
  });

  it('suggestNewBandFreq elige el mayor hueco entre bandas y createBand es neutra', () => {
    const empty = suggestNewBandFreq([]);
    expect(empty).toBeGreaterThan(500);
    expect(empty).toBeLessThan(700);
    const bands: EqBand[] = [
      { kind: 'peaking', freqHz: 20, gainDb: 0, q: 1 },
      { kind: 'peaking', freqHz: 200, gainDb: 0, q: 1 },
    ];
    const next = suggestNewBandFreq(bands);
    expect(next).toBeGreaterThan(200);
    const band = createBand('peaking', next);
    expect(band.gainDb).toBe(0);
    expect(band.q).toBe(1);
    expect(band.freqHz).toBeGreaterThanOrEqual(EQ_MIN_FREQ_HZ);
  });

  it('formatFreq y formatGain', () => {
    expect(formatFreq(250)).toBe('250 Hz');
    expect(formatFreq(1000)).toBe('1 kHz');
    expect(formatFreq(1500)).toBe('1.5 kHz');
    expect(formatFreq(16000)).toBe('16 kHz');
    expect(formatGain(3)).toBe('+3.0 dB');
    expect(formatGain(-1.5)).toBe('-1.5 dB');
    expect(formatGain(0)).toBe('0.0 dB');
  });
});

describe('WP46 límites de rango frente a la capa IPC (mocks)', () => {
  beforeEach(() => resetMockAudioV3());
  afterEach(() => resetMockAudioV3());

  it('toda banda saneada con clampBand es aceptada por player_set_eq (mock)', async () => {
    const bands = EQ_BAND_KINDS.map((kind) => clampBand({ kind, freqHz: 1e5, gainDb: -80, q: 50 }));
    const state: EqState = { enabled: true, presetId: null, preampDb: clampPreamp(40), bands };
    await expect(playerSetEq(state)).resolves.toMatchObject({ enabled: true, preampDb: 12 });
  });

  it('el IPC rechaza lo que la UI nunca debe enviar (11 bandas, preamp, Q)', async () => {
    const band: EqBand = { kind: 'peaking', freqHz: 1000, gainDb: 0, q: 1 };
    const eleven: EqState = {
      enabled: true,
      presetId: null,
      preampDb: 0,
      bands: Array.from({ length: 11 }, () => ({ ...band })),
    };
    await expect(playerSetEq(eleven)).rejects.toMatchObject({ code: 'INVALID_INPUT' });
    await expect(
      playerSetEq({ enabled: true, presetId: null, preampDb: 13, bands: [] }),
    ).rejects.toMatchObject({ code: 'INVALID_INPUT' });
    await expect(
      playerSetEq({ enabled: true, presetId: null, preampDb: 0, bands: [{ ...band, q: 11 }] }),
    ).rejects.toMatchObject({ code: 'INVALID_INPUT' });
  });

  it('rangos del DSP: crossfade 0..12000 ms y velocidad 0.5..2.0', async () => {
    const ok: DspConfig = { ...DEFAULT_DSP_CONFIG, crossfadeMs: 12000, speed: 2 };
    await expect(playerSetDsp(ok)).resolves.toMatchObject({ crossfadeMs: 12000, speed: 2 });
    await expect(playerSetDsp({ ...ok, crossfadeMs: 12500 })).rejects.toMatchObject({
      code: 'INVALID_INPUT',
    });
    await expect(playerSetDsp({ ...ok, speed: 0.4 })).rejects.toMatchObject({
      code: 'INVALID_INPUT',
    });
    await expect(playerSetDsp({ ...DEFAULT_DSP_CONFIG, speed: 0.5 })).resolves.toMatchObject({
      speed: 0.5,
    });
  });

  it('los presets integrados no se editan ni se borran; los de usuario sí', async () => {
    const store = new PlayerStore();
    const presets = await store.loadEqPresets();
    const builtin = presets.find((p) => p.source === 'builtin');
    expect(builtin).toBeDefined();
    await expect(
      eqSavePreset({ id: builtin!.id, name: 'x', preampDb: 0, bands: [] }),
    ).rejects.toMatchObject({ code: 'INVALID_INPUT' });
    await expect(store.deleteEqPreset(builtin!.id)).rejects.toMatchObject({
      code: 'INVALID_INPUT',
    });

    const saved = await store.saveEqPreset({
      id: null,
      name: 'Mi preset',
      preampDb: -3,
      bands: [{ kind: 'peaking', freqHz: 1000, gainDb: 3, q: 1 }],
    });
    expect(saved.source).toBe('user');
    expect(store.eqPresets.some((p) => p.id === saved.id)).toBe(true);
    await store.deleteEqPreset(saved.id);
    expect(store.eqPresets.some((p) => p.id === saved.id)).toBe(false);
  });

  it('PlayerStore.setEq / setDsp actualizan el estado y los ajustes locales', async () => {
    const store = new PlayerStore();
    const eq = await store.setEq({
      enabled: true,
      presetId: null,
      preampDb: -2,
      bands: [{ kind: 'highShelf', freqHz: 8000, gainDb: 2, q: 0.7 }],
    });
    expect(store.eq).toEqual(eq);
    expect(settingsStore.eq.enabled).toBe(true);

    const dsp = await store.setDsp({ speed: 1.25, mono: true });
    expect(dsp.speed).toBe(1.25);
    expect(store.dsp.mono).toBe(true);
    expect(store.dsp.crossfadeMs).toBe(0);
    expect(settingsStore.dsp.speed).toBe(1.25);

    // La ruta de audio se actualiza por el evento mock `player://audio-path`.
    const path = await store.loadAudioPath();
    expect(path?.bitPerfect).toBe(false);
    await store.setEq({ enabled: false, presetId: null, preampDb: 0, bands: [] });
    await store.setDsp({ speed: 1, mono: false });
    expect((await store.loadAudioPath())?.bitPerfect).toBe(true);
  });
});

describe('WP46 reglas de UI en los archivos nuevos y modificados', () => {
  const targets = [
    'src/lib/components/EqPanel.svelte',
    'src/lib/components/EqCurveCanvas.svelte',
    'src/lib/components/AudioPathPanel.svelte',
    'src/lib/components/settings/AudioSettings.svelte',
    'src/lib/components/PlayerBar.svelte',
    'src/lib/components/TrackInfoDrawer.svelte',
    'src/lib/eq-math.ts',
  ];

  it('cero colores hex/rgb()/hsl() literales fuera de tokens.css', () => {
    const hexRegex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b', 'g');
    const rgbRegex = /\brgba?\(\s*\d+/gi;
    const hslRegex = /\bhsla?\(\s*\d+/gi;
    for (const rel of targets) {
      const content = readWorkspaceFile(rel);
      expect(content.match(hexRegex), `${rel} hex`).toBeNull();
      expect(content.match(rgbRegex), `${rel} rgb`).toBeNull();
      expect(content.match(hslRegex), `${rel} hsl`).toBeNull();
    }
  });

  it('solo runes de Svelte 5, sin box-shadow animado y sin @tauri-apps/* en componentes', () => {
    const transitionBoxShadow = /transition(?:-property)?\s*:[^;{}]*box-shadow[^;{}]*/gi;
    for (const rel of targets) {
      const content = readWorkspaceFile(rel);
      expect(content, rel).not.toMatch(/\bexport\s+let\b/);
      expect(content, rel).not.toMatch(/^\s*\$:/m);
      expect(content, rel).not.toContain('createEventDispatcher');
      expect(content, rel).not.toMatch(/\b(?:writable|readable)\s*\(/);
      expect(content.match(transitionBoxShadow), `${rel} anima box-shadow`).toBeNull();
      expect(content, rel).not.toContain('@tauri-apps/');
    }
  });

  it('el lienzo lee sus colores de los tokens con getComputedStyle', () => {
    const canvas = readWorkspaceFile('src/lib/components/EqCurveCanvas.svelte');
    expect(canvas).toContain('getComputedStyle');
    expect(canvas).toContain('--eq-curve');
    expect(canvas).toContain('role="slider"');
    expect(canvas).toContain('tabindex="0"');
  });

  it('los tokens --eq-* usados existen en tokens.css para los 3 estilos', () => {
    const tokens = readWorkspaceFile('src/lib/styles/tokens.css');
    const used = new Set<string>();
    for (const rel of targets) {
      for (const m of readWorkspaceFile(rel).matchAll(/var\((--eq-[a-z-]+)/g)) used.add(m[1]);
    }
    for (const name of [
      '--eq-grid',
      '--eq-grid-label',
      '--eq-zero-line',
      '--eq-curve',
      '--eq-curve-fill',
      '--eq-curve-off',
      '--eq-handle-fill',
      '--eq-handle-ink',
      '--eq-handle-ring',
      '--eq-handle-ring-active',
    ]) {
      used.add(name);
    }
    const blockOf = (selector: string): string => {
      const start = tokens.indexOf(selector);
      expect(start, `bloque ${selector}`).toBeGreaterThan(-1);
      return tokens.slice(start, tokens.indexOf('\n}\n', start));
    };
    const neumorphic = blockOf(":root,\n[data-theme='dark'] {");
    for (const name of used) {
      expect(neumorphic, `${name} en neumorphic`).toContain(`${name}:`);
    }
    // retro-jp y bw redefinen los tokens que cambian su aspecto; el resto se hereda por var().
    const retro = blockOf("[data-style='retro-jp'],\n[data-style='retro-jp'][data-theme='dark'] {");
    const bw = blockOf("[data-style='bw'],\n[data-style='bw'][data-theme='dark'] {");
    for (const block of [retro, bw]) {
      expect(block).toContain('--eq-curve:');
      expect(block).toContain('--eq-handle-fill:');
      expect(block).toContain('--eq-handle-ink:');
      expect(block).toContain('--eq-handle-ring:');
    }
    // Todos los valores son referencias var(): sin literales de color.
    const eqLines = tokens.split('\n').filter((l) => /^\s*--eq-/.test(l));
    expect(eqLines.length).toBeGreaterThanOrEqual(10);
    for (const line of eqLines) expect(line).toMatch(/:\s*var\(--[a-z-]+\);/);
  });

  it('AudioSettings cubre los ajustes del WP y marca la conservación de tono como experimental', () => {
    const src = readWorkspaceFile('src/lib/components/settings/AudioSettings.svelte');
    expect(src).toContain('<EqPanel');
    for (const key of [
      'crossfadeMs',
      'crossfadeOnManualSkip',
      'skipSilence',
      'speed',
      'preservePitch',
      'mono',
      'pauseOnHeadphoneDisconnect',
      'followDefaultDevice',
      'analyzeLoudness',
      'cancelLoudness',
    ]) {
      expect(src, key).toContain(key);
    }
    expect(src).toMatch(/Experimental/);
    expect(src).toContain('min={0.5}');
    expect(src).toContain('max={12}');
    expect(src).toContain('max={2}');
    // Solo pistas sin ReplayGain.
    expect(src).toContain('analyzeLoudness(null, true)');
  });

  it('PlayerBar expone EQ, velocidad y ruta de audio; el drawer solo añade el selector de preset', () => {
    const bar = readWorkspaceFile('src/lib/components/PlayerBar.svelte');
    expect(bar).toContain('<EqPanel compact');
    expect(bar).toContain('<AudioPathPanel');
    expect(bar).toContain('speedActive');
    const drawer = readWorkspaceFile('src/lib/components/TrackInfoDrawer.svelte');
    expect(drawer).toContain('setTrackEqPreset');
    expect(drawer).toContain('track-eq-preset-select');
  });
});
