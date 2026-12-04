import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

const invokeMock = vi.hoisted(() => vi.fn());
const listenMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
  convertFileSrc: (p: string) => p,
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: listenMock,
}));

import {
  DEFAULT_DSP_CONFIG,
  DEFAULT_EQ_STATE,
  DEFAULT_SETTINGS,
  IPC_EVENTS,
  eqDeletePreset,
  eqImportAutoeq,
  eqListPresets,
  eqSavePreset,
  historyDelete,
  historyQuery,
  libraryAnalyzeLoudness,
  libraryCancelLoudness,
  libraryFindDuplicates,
  libraryListArtistsV3,
  libraryListGenres,
  libraryListYears,
  libraryPurgeMissing,
  libraryRemoveTracks,
  listenAudioPath,
  listenLibraryWatch,
  listenLoudnessProgress,
  mockBus,
  playerGetAudioPath,
  playerSetDsp,
  playerSetEq,
  resetMockAudioV3,
  statsSummary,
  statsTopArtists,
  statsTopTracks,
  trackSetEqPreset,
  trackSetRating,
  type AudioPathInfo,
  type DspConfig,
  type EqState,
  type LoudnessProgressEvent,
} from './lib/ipc';
import { LibraryStore } from './lib/stores/library.svelte';
import { PlayerStore } from './lib/stores/player.svelte';
import { SettingsStore, mergeSettings, settingsStore } from './lib/stores/settings.svelte';

declare const process: { cwd: () => string };

function readWorkspaceFile(relPath: string): string {
  return fs.readFileSync(path.resolve(process.cwd(), relPath), 'utf-8');
}

/** El entorno de Vitest es Node: `isTauri()` detecta Tauri por `window.__TAURI_INTERNALS__`. */
function enableTauri(): void {
  Reflect.set(globalThis, 'window', { __TAURI_INTERNALS__: {} });
}

function disableTauri(): void {
  Reflect.deleteProperty(globalThis, 'window');
}

const SAMPLE_EQ: EqState = {
  enabled: true,
  presetId: null,
  preampDb: -3,
  bands: [{ kind: 'peaking', freqHz: 1000, gainDb: 4, q: 1 }],
};

describe('WP44: IPC v3 de biblioteca y audio', () => {
  describe('1. Wrappers: comando y argumentos de §3.1 (modo Tauri)', () => {
    beforeEach(() => {
      enableTauri();
      invokeMock.mockReset();
      invokeMock.mockResolvedValue(undefined);
      listenMock.mockReset();
    });

    afterEach(() => {
      disableTauri();
    });

    it('track_set_rating y library_list_artists con includeFeatured', async () => {
      await trackSetRating(5, 4);
      expect(invokeMock).toHaveBeenLastCalledWith('track_set_rating', { id: 5, value: 4 });
      await trackSetRating(5, null);
      expect(invokeMock).toHaveBeenLastCalledWith('track_set_rating', { id: 5, value: null });
      await libraryListArtistsV3(true);
      expect(invokeMock).toHaveBeenLastCalledWith('library_list_artists', {
        includeFeatured: true,
      });
      await libraryListArtistsV3();
      expect(invokeMock).toHaveBeenLastCalledWith('library_list_artists', {
        includeFeatured: false,
      });
    });

    it('rechaza valoraciones fuera de 1..5 sin invocar al backend', async () => {
      await expect(trackSetRating(1, 6)).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      await expect(trackSetRating(1, 0)).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      expect(invokeMock).not.toHaveBeenCalled();
    });

    it('listados y mantenimiento de la biblioteca', async () => {
      await libraryListGenres();
      expect(invokeMock).toHaveBeenLastCalledWith('library_list_genres');
      await libraryListYears();
      expect(invokeMock).toHaveBeenLastCalledWith('library_list_years');
      await libraryFindDuplicates();
      expect(invokeMock).toHaveBeenLastCalledWith('library_find_duplicates');
      await libraryPurgeMissing();
      expect(invokeMock).toHaveBeenLastCalledWith('library_purge_missing', { ids: null });
      await libraryPurgeMissing([3, 4]);
      expect(invokeMock).toHaveBeenLastCalledWith('library_purge_missing', { ids: [3, 4] });
      await libraryRemoveTracks([5, 6]);
      expect(invokeMock).toHaveBeenLastCalledWith('library_remove_tracks', { ids: [5, 6] });
    });

    it('sonoridad: library_analyze_loudness y library_cancel_loudness', async () => {
      await libraryAnalyzeLoudness([1, 2], false);
      expect(invokeMock).toHaveBeenLastCalledWith('library_analyze_loudness', {
        trackIds: [1, 2],
        onlyMissing: false,
      });
      await libraryAnalyzeLoudness(undefined, true);
      expect(invokeMock).toHaveBeenLastCalledWith('library_analyze_loudness', {
        trackIds: null,
        onlyMissing: true,
      });
      await libraryCancelLoudness();
      expect(invokeMock).toHaveBeenLastCalledWith('library_cancel_loudness');
    });

    it('historial y estadísticas con argumentos planos', async () => {
      await historyQuery({ offset: 0, limit: 50, includeSkipped: true, trackId: 9 });
      expect(invokeMock).toHaveBeenLastCalledWith('history_query', {
        offset: 0,
        limit: 50,
        includeSkipped: true,
        trackId: 9,
      });
      await historyDelete([1, 2, 3]);
      expect(invokeMock).toHaveBeenLastCalledWith('history_delete', { eventIds: [1, 2, 3] });
      await statsTopTracks({ from: 10, to: 20, limit: 5 });
      expect(invokeMock).toHaveBeenLastCalledWith('stats_top_tracks', {
        from: 10,
        to: 20,
        limit: 5,
      });
      await statsTopArtists({ limit: 3 });
      expect(invokeMock).toHaveBeenLastCalledWith('stats_top_artists', { limit: 3 });
      await statsSummary({ from: 1 });
      expect(invokeMock).toHaveBeenLastCalledWith('stats_summary', { from: 1 });
      await statsSummary();
      expect(invokeMock).toHaveBeenLastCalledWith('stats_summary', {});
    });

    it('presets de ecualizador', async () => {
      await eqListPresets();
      expect(invokeMock).toHaveBeenLastCalledWith('eq_list_presets');
      const preset = { id: null, name: 'Mío', preampDb: -2, bands: SAMPLE_EQ.bands };
      await eqSavePreset(preset);
      expect(invokeMock).toHaveBeenLastCalledWith('eq_save_preset', { preset });
      await eqDeletePreset(12);
      expect(invokeMock).toHaveBeenLastCalledWith('eq_delete_preset', { id: 12 });
      await eqImportAutoeq('C:\\eq\\ParametricEQ.txt');
      expect(invokeMock).toHaveBeenLastCalledWith('eq_import_autoeq', {
        path: 'C:\\eq\\ParametricEQ.txt',
        name: null,
      });
      await eqImportAutoeq('C:\\eq\\x.txt', 'Casco');
      expect(invokeMock).toHaveBeenLastCalledWith('eq_import_autoeq', {
        path: 'C:\\eq\\x.txt',
        name: 'Casco',
      });
    });

    it('player_set_eq, track_set_eq_preset, player_set_dsp y player_get_audio_path', async () => {
      await playerSetEq(SAMPLE_EQ);
      expect(invokeMock).toHaveBeenLastCalledWith('player_set_eq', { state: SAMPLE_EQ });
      await trackSetEqPreset(7, 3);
      expect(invokeMock).toHaveBeenLastCalledWith('track_set_eq_preset', { id: 7, presetId: 3 });
      await trackSetEqPreset(7, null);
      expect(invokeMock).toHaveBeenLastCalledWith('track_set_eq_preset', {
        id: 7,
        presetId: null,
      });
      const config: DspConfig = { ...DEFAULT_DSP_CONFIG, crossfadeMs: 4000, mono: true };
      await playerSetDsp(config);
      expect(invokeMock).toHaveBeenLastCalledWith('player_set_dsp', { config });
      await playerGetAudioPath();
      expect(invokeMock).toHaveBeenLastCalledWith('player_get_audio_path');
    });

    it('eventos v3: library://watch, loudness://progress y player://audio-path', async () => {
      listenMock.mockImplementation(async (_name: string, handler: (e: unknown) => void) => {
        handler({ payload: { marker: _name } });
        return () => {};
      });
      const seen: unknown[] = [];
      await listenLibraryWatch((e) => seen.push(e));
      await listenLoudnessProgress((e) => seen.push(e));
      await listenAudioPath((e) => seen.push(e));
      expect(listenMock.mock.calls.map((c) => c[0])).toEqual([
        IPC_EVENTS.LIBRARY_WATCH,
        IPC_EVENTS.LOUDNESS_PROGRESS,
        IPC_EVENTS.AUDIO_PATH,
      ]);
      expect(seen).toEqual([
        { marker: 'library://watch' },
        { marker: 'loudness://progress' },
        { marker: 'player://audio-path' },
      ]);
    });
  });

  describe('2. Mocks deterministas (modo navegador)', () => {
    beforeEach(() => {
      disableTauri();
      invokeMock.mockReset();
      resetMockAudioV3();
    });

    it('no invoca a Tauri y devuelve datos con la forma del contrato', async () => {
      const genres = await libraryListGenres();
      expect(genres.length).toBeGreaterThan(0);
      for (const g of genres) {
        expect(typeof g.genre).toBe('string');
        expect(g.trackCount).toBeGreaterThan(0);
      }
      const years = await libraryListYears();
      for (const y of years) {
        if (y.year !== null) expect(y.decade).toBe(Math.floor(y.year / 10) * 10);
        else expect(y.decade).toBeNull();
      }
      const dups = await libraryFindDuplicates();
      for (const group of dups) {
        expect(group.trackIds.length).toBeGreaterThanOrEqual(2);
        expect([...group.trackIds].sort((a, b) => a - b)).toEqual(group.trackIds);
      }
      expect(await libraryPurgeMissing()).toBe(0);
      expect(invokeMock).not.toHaveBeenCalled();
    });

    it('son deterministas entre llamadas', async () => {
      expect(await libraryListGenres()).toEqual(await libraryListGenres());
      expect(await historyQuery({ offset: 0, limit: 20 })).toEqual(
        await historyQuery({ offset: 0, limit: 20 }),
      );
      expect(await statsSummary()).toEqual(await statsSummary());
    });

    it('historial: paginación, filtros y exclusión de saltadas', async () => {
      const all = await historyQuery({ offset: 0, limit: 500, includeSkipped: true });
      const valid = await historyQuery({ offset: 0, limit: 500 });
      expect(all.total).toBeGreaterThan(valid.total);
      expect(valid.items.every((e) => !e.skipped)).toBe(true);
      const page = await historyQuery({ offset: 2, limit: 3, includeSkipped: true });
      expect(page.total).toBe(all.total);
      expect(page.items).toEqual(all.items.slice(2, 5));
      for (let i = 1; i < all.items.length; i += 1) {
        expect(all.items[i - 1].playedAt).toBeGreaterThanOrEqual(all.items[i].playedAt);
      }
      const capped = await historyQuery({ offset: 0, limit: 9999, includeSkipped: true });
      expect(capped.items.length).toBeLessThanOrEqual(500);
      const one = all.items[0];
      const byTrack = await historyQuery({
        offset: 0,
        limit: 50,
        includeSkipped: true,
        trackId: one.trackId,
      });
      expect(byTrack.items.every((e) => e.trackId === one.trackId)).toBe(true);
    });

    it('estadísticas: longitudes 24 y 7 y rankings coherentes', async () => {
      const summary = await statsSummary({});
      expect(summary.playsByHour).toHaveLength(24);
      expect(summary.playsByWeekday).toHaveLength(7);
      expect(summary.playsByHour.reduce((a, b) => a + b, 0)).toBe(summary.totalPlays);
      expect(summary.topTracks.length).toBeLessThanOrEqual(10);
      expect(summary.topArtists.length).toBeLessThanOrEqual(10);
      const tracks = await statsTopTracks({ limit: 3 });
      expect(tracks).toEqual(summary.topTracks.slice(0, 3));
      const artists = await statsTopArtists({ limit: 2 });
      expect(artists).toEqual(summary.topArtists.slice(0, 2));
      expect(await historyDelete([1])).toBe(0);
    });

    it('EQ: presets integrados protegidos y CRUD de presets de usuario', async () => {
      const presets = await eqListPresets();
      expect(presets.some((p) => p.source === 'builtin')).toBe(true);
      const builtin = presets.find((p) => p.source === 'builtin');
      expect(builtin).toBeDefined();
      await expect(
        eqSavePreset({ id: builtin?.id, name: 'x', preampDb: 0, bands: [] }),
      ).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      await expect(eqDeletePreset(builtin?.id ?? 0)).rejects.toMatchObject({
        code: 'INVALID_INPUT',
      });
      const created = await eqSavePreset({ name: ' Mío ', preampDb: -1, bands: SAMPLE_EQ.bands });
      expect(created.source).toBe('user');
      expect(created.name).toBe('Mío');
      const updated = await eqSavePreset({
        id: created.id,
        name: 'Mío 2',
        preampDb: -2,
        bands: [],
      });
      expect(updated.id).toBe(created.id);
      const imported = await eqImportAutoeq('C:\\eq\\Casco ParametricEQ.txt');
      expect(imported.source).toBe('autoeq');
      expect(imported.name).toBe('Casco ParametricEQ');
      await eqDeletePreset(created.id);
      expect((await eqListPresets()).some((p) => p.id === created.id)).toBe(false);
    });

    it('player_set_eq y player_set_dsp validan rangos y emiten player://audio-path', async () => {
      const paths: AudioPathInfo[] = [];
      const unlisten = await listenAudioPath((info) => paths.push(info));
      await expect(playerSetEq({ ...SAMPLE_EQ, preampDb: 30 })).rejects.toMatchObject({
        code: 'INVALID_INPUT',
      });
      await expect(
        playerSetEq({ ...SAMPLE_EQ, bands: Array.from({ length: 11 }, () => SAMPLE_EQ.bands[0]) }),
      ).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      const eq = await playerSetEq(SAMPLE_EQ);
      expect(eq).toEqual(SAMPLE_EQ);
      expect(paths).toHaveLength(1);
      expect((await playerGetAudioPath()).bitPerfect).toBe(false);

      await expect(playerSetDsp({ ...DEFAULT_DSP_CONFIG, speed: 2.5 })).rejects.toMatchObject({
        code: 'INVALID_INPUT',
      });
      await expect(
        playerSetDsp({ ...DEFAULT_DSP_CONFIG, crossfadeMs: 13000 }),
      ).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      const dsp = await playerSetDsp({ ...DEFAULT_DSP_CONFIG, mono: true });
      expect(dsp.mono).toBe(true);
      expect(paths).toHaveLength(2);
      unlisten();
    });

    it('la ruta de audio mock refleja el procesado activo', async () => {
      await playerSetEq({ ...DEFAULT_EQ_STATE, bands: [] });
      await playerSetDsp({ ...DEFAULT_DSP_CONFIG });
      const flat = await playerGetAudioPath();
      expect(flat.bitPerfect).toBe(true);
      expect(flat.stages.length).toBeGreaterThan(0);
      expect(
        flat.stages.every((s) => typeof s.label === 'string' && typeof s.detail === 'string'),
      ).toBe(true);
    });

    it('la carga de sonoridad mock emite loudness://progress', async () => {
      const events: LoudnessProgressEvent[] = [];
      const unlisten = await listenLoudnessProgress((e) => events.push(e));
      await libraryAnalyzeLoudness([1, 2, 3], true);
      expect(events.map((e) => e.phase)).toEqual(['working', 'done']);
      expect(events[1]).toMatchObject({ done: 3, total: 3 });
      unlisten();
      mockBus.clear();
    });
  });

  describe('3. Stores con runes', () => {
    beforeEach(() => {
      disableTauri();
      resetMockAudioV3();
    });

    it('settingsStore fusiona los valores v3 por defecto, también los objetos anidados', () => {
      const merged = mergeSettings({ theme: 'light', dsp: { crossfadeMs: 2000 } as DspConfig });
      expect(merged.theme).toBe('light');
      expect(merged.dsp).toEqual({ ...DEFAULT_DSP_CONFIG, crossfadeMs: 2000 });
      expect(merged.eq).toEqual(DEFAULT_EQ_STATE);
      expect(merged.watchFolders).toBe(true);
      expect(merged.playCountThresholdPct).toBe(50);
      expect(merged.subsonicServer?.port).toBe(4533);
      expect(merged.globalShortcutsEnabled).toBe(false);
    });

    it('settingsStore.load aplica DEFAULT_SETTINGS v3', async () => {
      const store = new SettingsStore();
      await store.load();
      expect(store.settings.eq).toEqual(DEFAULT_SETTINGS.eq);
      expect(store.perTrackEq).toBe(true);
      expect(store.watchFolders).toBe(true);
      expect(store.naturalSort).toBe(true);
    });

    it('libraryStore: valoración, géneros, años, historial y estadísticas', async () => {
      const store = new LibraryStore();
      await store.setRating(11, 5);
      expect(store.ratingFor(11)).toBe(5);
      expect(store.ratingFor(12, 3)).toBe(3);
      await store.setRating(11, null);
      expect(store.ratingFor(11, 4)).toBeNull();

      expect((await store.loadGenres()).length).toBeGreaterThan(0);
      expect(store.genres.length).toBeGreaterThan(0);
      await store.loadYears();
      expect(store.years.length).toBeGreaterThan(0);
      await store.findDuplicates();
      expect(Array.isArray(store.duplicates)).toBe(true);

      await store.loadHistory({ offset: 0, limit: 10, includeSkipped: true });
      expect(store.history).toHaveLength(10);
      const firstId = store.history[0].eventId;
      await store.deleteHistory([firstId]);
      expect(store.history.some((e) => e.eventId === firstId)).toBe(false);

      await store.loadStats({});
      expect(store.stats?.playsByHour).toHaveLength(24);
    });

    it('libraryStore reacciona a loudness://progress y library://watch', async () => {
      const store = new LibraryStore();
      await store.init();
      mockBus.emit<LoudnessProgressEvent>(IPC_EVENTS.LOUDNESS_PROGRESS, {
        phase: 'working',
        done: 1,
        total: 4,
        currentTrackId: 2,
        message: null,
      });
      expect(store.loudnessProgress?.done).toBe(1);
      mockBus.emit(IPC_EVENTS.LIBRARY_WATCH, { rootId: 1, added: 2, updated: 0, removed: 1 });
      expect(store.lastWatchEvent).toEqual({ rootId: 1, added: 2, updated: 0, removed: 1 });
      store.destroy();
    });

    it('playerStore: EQ, DSP y ruta de audio se sincronizan con settingsStore', async () => {
      const store = new PlayerStore();
      await store.init();
      expect(store.audioPath).not.toBeNull();

      const applied = await store.setEq(SAMPLE_EQ);
      expect(applied).toEqual(SAMPLE_EQ);
      expect(store.eq).toEqual(SAMPLE_EQ);
      expect(settingsStore.eq).toEqual(SAMPLE_EQ);
      expect(store.audioPath?.bitPerfect).toBe(false);

      await store.setDsp({ speed: 1.25 });
      expect(store.dsp.speed).toBe(1.25);
      expect(settingsStore.dsp.speed).toBe(1.25);
      // El EQ guardado no se pierde al cambiar solo el DSP.
      expect(settingsStore.eq).toEqual(SAMPLE_EQ);

      const presets = await store.loadEqPresets();
      expect(presets.length).toBeGreaterThan(0);
      const user = await store.saveEqPreset({ name: 'Mi preset', preampDb: 0, bands: [] });
      expect(store.eqPresets.some((p) => p.id === user.id)).toBe(true);
      await store.setEq({ ...SAMPLE_EQ, presetId: user.id });
      await store.deleteEqPreset(user.id);
      expect(store.eq.presetId).toBeNull();
      expect(store.eqPresets.some((p) => p.id === user.id)).toBe(false);
      store.destroy();
    });
  });

  describe('4. Estática: frontera IPC, Ajustes y registro de comandos', () => {
    const COMMANDS = [
      'track_set_rating',
      'library_list_genres',
      'library_list_years',
      'library_find_duplicates',
      'library_purge_missing',
      'library_remove_tracks',
      'library_analyze_loudness',
      'library_cancel_loudness',
      'history_query',
      'history_delete',
      'stats_top_tracks',
      'stats_top_artists',
      'stats_summary',
      'eq_list_presets',
      'eq_save_preset',
      'eq_delete_preset',
      'eq_import_autoeq',
      'player_set_eq',
      'track_set_eq_preset',
      'player_set_dsp',
      'player_get_audio_path',
    ];

    it('todos los comandos están en generate_handler! y tienen wrapper TS', () => {
      const lib = readWorkspaceFile('src-tauri/src/lib.rs');
      const wrappers =
        readWorkspaceFile('src/lib/ipc/library-v3.ts') +
        readWorkspaceFile('src/lib/ipc/audio-v3.ts');
      for (const cmd of COMMANDS) {
        expect(lib, `lib.rs debe registrar ${cmd}`).toMatch(
          new RegExp(`commands::(library_v3|audio_v3)::${cmd},`),
        );
        expect(wrappers, `falta wrapper para ${cmd}`).toContain(`'${cmd}'`);
      }
    });

    it('library_list_artists acepta includeFeatured y queue_add el modo afterLastInserted', () => {
      const commands = readWorkspaceFile('src-tauri/src/commands.rs');
      expect(commands).toContain('include_featured: Option<bool>');
      expect(commands).toContain('list_artists_v3');
      const types = readWorkspaceFile('src/lib/ipc/types.ts');
      expect(types).toContain("'afterLastInserted'");
    });

    it('ningún componente ni vista importa @tauri-apps/*', () => {
      const dirs = ['src/lib/components', 'src/lib/components/settings', 'src/views'];
      for (const dir of dirs) {
        const entries: string[] = fs.readdirSync(path.resolve(process.cwd(), dir));
        for (const entry of entries.filter((e) => e.endsWith('.svelte'))) {
          const src = readWorkspaceFile(`${dir}/${entry}`);
          expect(src, `${dir}/${entry}`).not.toMatch(/@tauri-apps\//);
        }
      }
    });

    it('las cuatro secciones vacías de Ajustes existen y se montan en orden', () => {
      const titles: Record<string, string> = {
        LibrarySettings: 'Biblioteca',
        AudioSettings: 'Audio',
        VisualSettings: 'Letras y visual',
        IntegrationSettings: 'Integraciones',
      };
      for (const [name, title] of Object.entries(titles)) {
        const src = readWorkspaceFile(`src/lib/components/settings/${name}.svelte`);
        expect(src).toContain('<section');
        expect(src).toContain(`>${title}</h2>`);
        expect(src).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
      }
      const view = readWorkspaceFile('src/views/SettingsView.svelte');
      const order = [
        '<LibrarySettings />',
        '<AudioSettings />',
        '<VisualSettings />',
        '<IntegrationSettings />',
      ].map((tag) => view.indexOf(tag));
      expect(order.every((i) => i >= 0)).toBe(true);
      expect([...order].sort((a, b) => a - b)).toEqual(order);
    });

    it('index.ts re-exporta los wrappers v3 sin quitar lo existente', () => {
      const index = readWorkspaceFile('src/lib/ipc/index.ts');
      expect(index).toContain("export * from './types';");
      expect(index).toContain("export * from './client';");
      expect(index).toContain("export * from './library-v3';");
      expect(index).toContain("export * from './audio-v3';");
    });
  });
});
