/**
 * Wrappers IPC v3 de audio: ecualizador, DSP y ruta de audio (`docs/contracts/ipc.md` §3.1 y §4).
 * Fuera de Tauri (navegador/Vitest) usan un estado mock en memoria y datos deterministas.
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { cloneMockEqPresets, getMockAudioPath, MOCK_AUTOEQ_PRESET_BANDS } from '../mock/data';
import { isTauri, mockBus } from './client';
import {
  DEFAULT_DSP_CONFIG,
  DEFAULT_EQ_STATE,
  IPC_EVENTS,
  type AudioPathInfo,
  type DspConfig,
  type EqPreset,
  type EqPresetInput,
  type EqState,
} from './types';

let mockEqPresets: EqPreset[] = cloneMockEqPresets();
let mockEqState: EqState = { ...DEFAULT_EQ_STATE, bands: [] };
let mockDspConfig: DspConfig = { ...DEFAULT_DSP_CONFIG };
let mockTrackEqPresets = new Map<number, number | null>();
let mockNextPresetId = 1000;

/** Restablece el estado mock de audio (tests). */
export function resetMockAudioV3(): void {
  mockEqPresets = cloneMockEqPresets();
  mockEqState = { ...DEFAULT_EQ_STATE, bands: [] };
  mockDspConfig = { ...DEFAULT_DSP_CONFIG };
  mockTrackEqPresets = new Map();
  mockNextPresetId = 1000;
}

function invalidInput(message: string): { code: 'INVALID_INPUT'; message: string } {
  return { code: 'INVALID_INPUT', message };
}

function validateEqState(state: EqState): void {
  if (state.bands.length > 10) throw invalidInput('Máximo 10 bandas.');
  if (state.preampDb < -24 || state.preampDb > 12) {
    throw invalidInput('El preamp debe estar entre -24 y 12 dB.');
  }
  for (const band of state.bands) {
    if (band.freqHz < 20 || band.freqHz > 20000) throw invalidInput('Frecuencia fuera de rango.');
    if (band.q < 0.1 || band.q > 10) throw invalidInput('Q fuera de rango.');
    if (band.gainDb < -24 || band.gainDb > 24) throw invalidInput('Ganancia fuera de rango.');
  }
}

function validateDspConfig(config: DspConfig): void {
  if (config.crossfadeMs < 0 || config.crossfadeMs > 12000) {
    throw invalidInput('El crossfade debe estar entre 0 y 12000 ms.');
  }
  if (config.speed < 0.5 || config.speed > 2.0) {
    throw invalidInput('La velocidad debe estar entre 0.5 y 2.0.');
  }
}

export async function eqListPresets(): Promise<EqPreset[]> {
  if (!isTauri()) {
    return mockEqPresets.map((p) => ({ ...p, bands: p.bands.map((b) => ({ ...b })) }));
  }
  return invoke<EqPreset[]>('eq_list_presets');
}

export async function eqSavePreset(preset: EqPresetInput): Promise<EqPreset> {
  if (!isTauri()) {
    if (preset.name.trim().length === 0) throw invalidInput('El nombre no puede estar vacío.');
    if (preset.bands.length > 10) throw invalidInput('Máximo 10 bandas.');
    if (preset.id !== null && preset.id !== undefined) {
      const idx = mockEqPresets.findIndex((p) => p.id === preset.id);
      if (idx < 0) throw { code: 'NOT_FOUND', message: 'Preset inexistente.' };
      if (mockEqPresets[idx].source === 'builtin') {
        throw invalidInput('Los presets integrados no se pueden modificar.');
      }
      const updated: EqPreset = {
        ...mockEqPresets[idx],
        name: preset.name.trim(),
        preampDb: preset.preampDb,
        bands: preset.bands.map((b) => ({ ...b })),
      };
      mockEqPresets[idx] = updated;
      return { ...updated };
    }
    const created: EqPreset = {
      id: mockNextPresetId++,
      name: preset.name.trim(),
      preampDb: preset.preampDb,
      bands: preset.bands.map((b) => ({ ...b })),
      source: 'user',
      createdAt: 1733000000,
    };
    mockEqPresets.push(created);
    return { ...created };
  }
  return invoke<EqPreset>('eq_save_preset', { preset });
}

export async function eqDeletePreset(id: number): Promise<void> {
  if (!isTauri()) {
    const found = mockEqPresets.find((p) => p.id === id);
    if (!found) throw { code: 'NOT_FOUND', message: 'Preset inexistente.' };
    if (found.source === 'builtin') {
      throw invalidInput('Los presets integrados no se pueden borrar.');
    }
    mockEqPresets = mockEqPresets.filter((p) => p.id !== id);
    if (mockEqState.presetId === id) mockEqState = { ...mockEqState, presetId: null };
    return;
  }
  return invoke<void>('eq_delete_preset', { id });
}

/** Importa un archivo "ParametricEQ.txt" de AutoEQ como preset (`name` nulo = nombre del archivo). */
export async function eqImportAutoeq(path: string, name?: string | null): Promise<EqPreset> {
  if (!isTauri()) {
    const stem = (path.split(/[\\/]/).pop() ?? 'AutoEQ').replace(/\.[^.]+$/, '');
    const created: EqPreset = {
      id: mockNextPresetId++,
      name: name?.trim() || stem,
      preampDb: -6.2,
      bands: MOCK_AUTOEQ_PRESET_BANDS.map((b) => ({ ...b })),
      source: 'autoeq',
      createdAt: 1733000000,
    };
    mockEqPresets.push(created);
    return { ...created };
  }
  return invoke<EqPreset>('eq_import_autoeq', { path, name: name ?? null });
}

/** Valida, aplica en vivo y persiste el EQ activo (`Settings.eq`). */
export async function playerSetEq(state: EqState): Promise<EqState> {
  if (!isTauri()) {
    validateEqState(state);
    mockEqState = { ...state, bands: state.bands.map((b) => ({ ...b })) };
    mockBus.emit<AudioPathInfo>(
      IPC_EVENTS.AUDIO_PATH,
      getMockAudioPath(mockEqState, mockDspConfig),
    );
    return { ...mockEqState, bands: mockEqState.bands.map((b) => ({ ...b })) };
  }
  return invoke<EqState>('player_set_eq', { state });
}

/** Asigna (o quita con `null`) el preset de EQ propio de una pista. */
export async function trackSetEqPreset(id: number, presetId: number | null): Promise<void> {
  if (!isTauri()) {
    mockTrackEqPresets.set(id, presetId);
    return;
  }
  return invoke<void>('track_set_eq_preset', { id, presetId });
}

/** Valida rangos, aplica en vivo y persiste el DSP (`Settings.dsp`, incluye mono). */
export async function playerSetDsp(config: DspConfig): Promise<DspConfig> {
  if (!isTauri()) {
    validateDspConfig(config);
    mockDspConfig = { ...config };
    mockBus.emit<AudioPathInfo>(
      IPC_EVENTS.AUDIO_PATH,
      getMockAudioPath(mockEqState, mockDspConfig),
    );
    return { ...mockDspConfig };
  }
  return invoke<DspConfig>('player_set_dsp', { config });
}

export async function playerGetAudioPath(): Promise<AudioPathInfo> {
  if (!isTauri()) {
    return getMockAudioPath(mockEqState, mockDspConfig);
  }
  return invoke<AudioPathInfo>('player_get_audio_path');
}

export async function listenAudioPath(cb: (info: AudioPathInfo) => void): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<AudioPathInfo>(IPC_EVENTS.AUDIO_PATH, cb);
  }
  return listen<AudioPathInfo>(IPC_EVENTS.AUDIO_PATH, (e) => cb(e.payload));
}
