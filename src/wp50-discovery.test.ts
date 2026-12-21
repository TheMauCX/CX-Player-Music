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
  IPC_EVENTS,
  REPEAT_N_MAX,
  bookmarkAdd,
  bookmarkList,
  bookmarkRemove,
  discoveryOnThisDay,
  discoverySimilar,
  mockBus,
  queueAdd,
  queueSetRepeatN,
  resetMockDiscovery,
  validateRepeatN,
  wrappedGet,
  type QueueState,
  type WrappedReport,
} from './lib/ipc';
import { QueueStore } from './lib/stores/queue.svelte';
import { sortBookmarks, bookmarkDisplayName } from './lib/components/BookmarksPopover.svelte';
import { defaultWrappedYear, yearsAgoLabel } from './views/DiscoverView.svelte';
import {
  WRAPPED_CANVAS_HEIGHT,
  WRAPPED_CANVAS_WIDTH,
  buildWrappedCards,
  drawWrappedImage,
  fitText,
  isWrappedEmpty,
  monthName,
  readPalette,
  wrappedYears,
} from './views/WrappedView.svelte';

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

const HASH = String.fromCharCode(35);

const EMPTY_REPORT: WrappedReport = {
  from: null,
  to: null,
  totalPlays: 0,
  totalListenedMs: 0,
  uniqueTracks: 0,
  uniqueArtists: 0,
  topTracks: [],
  topArtists: [],
  topGenres: [],
  playsByHour: new Array<number>(24).fill(0),
  playsByWeekday: new Array<number>(7).fill(0),
  year: 2024,
  topMonth: null,
  longestStreakDays: 0,
  newDiscoveries: 0,
  firstTrackId: null,
};

const FULL_REPORT: WrappedReport = {
  ...EMPTY_REPORT,
  totalPlays: 1_234,
  totalListenedMs: 3 * 3_600_000 + 12 * 60_000,
  uniqueTracks: 80,
  uniqueArtists: 20,
  topTracks: [{ trackId: 7, plays: 42, listenedMs: 1 }],
  topArtists: [{ artist: 'Artista Uno', plays: 99, listenedMs: 1 }],
  topGenres: [{ genre: 'Rock', plays: 300, listenedMs: 1 }],
  topMonth: 3,
  longestStreakDays: 9,
  newDiscoveries: 15,
  firstTrackId: 3,
};

describe('WP50: descubrimiento, repetir N, inserción encadenada y marcadores', () => {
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

    it('wrapped_get, discovery_on_this_day y discovery_similar', async () => {
      await wrappedGet(2024);
      expect(invokeMock).toHaveBeenLastCalledWith('wrapped_get', { year: 2024 });
      await discoveryOnThisDay();
      expect(invokeMock).toHaveBeenLastCalledWith('discovery_on_this_day', { date: null });
      await discoveryOnThisDay(1_700_000_000);
      expect(invokeMock).toHaveBeenLastCalledWith('discovery_on_this_day', { date: 1_700_000_000 });
      await discoverySimilar(5, 20);
      expect(invokeMock).toHaveBeenLastCalledWith('discovery_similar', { trackId: 5, limit: 20 });
    });

    it('queue_set_repeat_n acepta 1..99 o null', async () => {
      await queueSetRepeatN(3);
      expect(invokeMock).toHaveBeenLastCalledWith('queue_set_repeat_n', { count: 3 });
      await queueSetRepeatN(null);
      expect(invokeMock).toHaveBeenLastCalledWith('queue_set_repeat_n', { count: null });
      await queueSetRepeatN(REPEAT_N_MAX);
      expect(invokeMock).toHaveBeenLastCalledWith('queue_set_repeat_n', { count: REPEAT_N_MAX });
    });

    it('marcadores: bookmark_list, bookmark_add y bookmark_remove', async () => {
      await bookmarkList(9);
      expect(invokeMock).toHaveBeenLastCalledWith('bookmark_list', { trackId: 9 });
      await bookmarkAdd(9, 42_000.4, 'Solo');
      expect(invokeMock).toHaveBeenLastCalledWith('bookmark_add', {
        trackId: 9,
        positionMs: 42_000,
        label: 'Solo',
      });
      await bookmarkAdd(9, 1_000);
      expect(invokeMock).toHaveBeenLastCalledWith('bookmark_add', {
        trackId: 9,
        positionMs: 1_000,
        label: null,
      });
      await bookmarkRemove(4);
      expect(invokeMock).toHaveBeenLastCalledWith('bookmark_remove', { id: 4 });
    });

    it('queue_add acepta el modo afterLastInserted', async () => {
      await queueAdd([1, 2], 'afterLastInserted');
      expect(invokeMock).toHaveBeenLastCalledWith('queue_add', {
        trackIds: [1, 2],
        mode: 'afterLastInserted',
      });
    });

    it('rechaza argumentos inválidos sin invocar al backend', async () => {
      for (const bad of [0, 100, 1.5, -1]) {
        await expect(queueSetRepeatN(bad)).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      }
      await expect(wrappedGet(1900)).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      await expect(wrappedGet(2024.5)).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      await expect(bookmarkAdd(1, -1)).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      expect(invokeMock).not.toHaveBeenCalled();
    });

    it('validateRepeatN solo acepta enteros 1..99 o null', () => {
      expect(() => validateRepeatN(null)).not.toThrow();
      expect(() => validateRepeatN(1)).not.toThrow();
      expect(() => validateRepeatN(99)).not.toThrow();
      expect(() => validateRepeatN(0)).toThrow();
      expect(() => validateRepeatN(100)).toThrow();
    });
  });

  describe('2. Mocks deterministas (modo navegador)', () => {
    beforeEach(() => {
      disableTauri();
      resetMockDiscovery();
    });

    it('wrapped_get devuelve siempre lo mismo y respeta la forma del contrato', async () => {
      const a = await wrappedGet(2024);
      const b = await wrappedGet(2024);
      expect(a).toEqual(b);
      expect(a.year).toBe(2024);
      expect(a.playsByHour).toHaveLength(24);
      expect(a.playsByWeekday).toHaveLength(7);
      expect(a.totalPlays).toBeGreaterThan(0);
      expect(a.topMonth).toBe(11);
      expect(a.longestStreakDays).toBeGreaterThanOrEqual(1);
    });

    it('un año sin historial es un informe vacío, no un error', async () => {
      const report = await wrappedGet(2001);
      expect(isWrappedEmpty(report)).toBe(true);
      expect(report.topMonth).toBeNull();
      expect(report.firstTrackId).toBeNull();
      expect(report.longestStreakDays).toBe(0);
      expect(report.newDiscoveries).toBe(0);
    });

    it('"En este día" es determinista por fecha y agrupa por años atrás', async () => {
      const date = 1_700_000_000;
      const a = await discoveryOnThisDay(date);
      const b = await discoveryOnThisDay(date);
      expect(a).toEqual(b);
      expect(a.map((g) => g.yearsAgo)).toEqual([1, 2, 3]);
      for (const group of a) {
        expect(group.trackIds.length).toBeGreaterThan(0);
        expect(new Set(group.trackIds).size).toBe(group.trackIds.length);
      }
    });

    it('similares: sin la propia pista, sin repetidos y respetando el límite', async () => {
      const ids = await discoverySimilar(10, 20);
      expect(ids).toHaveLength(20);
      expect(ids).not.toContain(10);
      expect(new Set(ids).size).toBe(ids.length);
      expect(await discoverySimilar(10, 20)).toEqual(ids);
      expect(await discoverySimilar(10, 0)).toEqual([]);
      expect((await discoverySimilar(10, 5)).length).toBe(5);
    });

    it('marcadores: añadir, listar ordenados, renombrar (alta + baja) y borrar', async () => {
      expect(await bookmarkList(1)).toEqual([]);
      const late = await bookmarkAdd(1, 90_000, '  Solo  ');
      const early = await bookmarkAdd(1, 10_000);
      await bookmarkAdd(2, 5_000, 'Otra pista');
      expect(late.label).toBe('Solo');
      expect(early.label).toBeNull();

      const list = await bookmarkList(1);
      expect(list.map((b) => b.positionMs)).toEqual([10_000, 90_000]);

      // El contrato no tiene "renombrar": se crea con la etiqueta nueva y se borra el antiguo.
      const renamed = await bookmarkAdd(1, early.positionMs, 'Intro');
      await bookmarkRemove(early.id);
      expect((await bookmarkList(1)).map((b) => b.label)).toEqual(['Intro', 'Solo']);
      expect(renamed.id).not.toBe(early.id);

      await expect(bookmarkRemove(early.id)).rejects.toMatchObject({ code: 'NOT_FOUND' });
      await bookmarkRemove(late.id);
      expect(await bookmarkList(1)).toHaveLength(1);
      expect(await bookmarkList(2)).toHaveLength(1);
    });

    it('ordenar y nombrar marcadores es estable y amable', () => {
      const sorted = sortBookmarks([
        { id: 3, trackId: 1, positionMs: 500, label: null, createdAt: 0 },
        { id: 2, trackId: 1, positionMs: 100, label: '  ', createdAt: 0 },
        { id: 1, trackId: 1, positionMs: 100, label: 'A', createdAt: 0 },
      ]);
      expect(sorted.map((b) => b.id)).toEqual([1, 2, 3]);
      expect(bookmarkDisplayName(sorted[0])).toBe('A');
      expect(bookmarkDisplayName(sorted[1])).toBe('Marcador');
    });
  });

  describe('3. Estado de la cola (QueueStore)', () => {
    let store: QueueStore;

    beforeEach(() => {
      disableTauri();
      store = new QueueStore();
    });

    afterEach(() => {
      store.destroy();
    });

    it('lee repeatN y lastInsertedIndex del evento de cola', async () => {
      await store.init();
      const state: QueueState = {
        trackIds: [1, 2, 3],
        originalTrackIds: [1, 2, 3],
        currentIndex: 0,
        repeat: 'off',
        shuffle: false,
        repeatN: 3,
        lastInsertedIndex: 2,
      };
      mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, state);
      expect(store.repeatN).toBe(3);
      expect(store.lastInsertedIndex).toBe(2);
    });

    it('un QueueState v2 (sin campos v3) se lee como desactivado, sin errores', async () => {
      await store.init();
      mockBus.emit<QueueState>(IPC_EVENTS.QUEUE_CHANGED, {
        trackIds: [1, 2],
        originalTrackIds: [1, 2],
        currentIndex: 1,
        repeat: 'all',
        shuffle: false,
      });
      expect(store.repeatN).toBeNull();
      expect(store.lastInsertedIndex).toBeNull();
      expect(store.currentTrackId).toBe(2);
    });

    it('setRepeatN valida el rango y publica el estado', async () => {
      await store.init();
      await expect(store.setRepeatN(100)).rejects.toMatchObject({ code: 'INVALID_INPUT' });
      await store.setRepeatN(null);
      expect(store.repeatN).toBeNull();
    });

    it('addAfterLastInserted usa el modo afterLastInserted', async () => {
      await store.init();
      const before = store.trackIds.length;
      await store.addAfterLastInserted([11, 12]);
      expect(store.trackIds.length).toBe(before + 2);
    });
  });

  describe('4. Wrapped: tarjetas, estado vacío y exportación', () => {
    it('años del selector: del más reciente al más antiguo y acotados', () => {
      expect(wrappedYears(null, 2026)).toEqual([2026]);
      expect(wrappedYears(2024, 2026)).toEqual([2026, 2025, 2024]);
      expect(wrappedYears(2030, 2026)).toEqual([2026]);
      expect(wrappedYears(1990, 2026)).toHaveLength(12);
    });

    it('nombres de mes y etiquetas', () => {
      expect(monthName(1)).toBe('enero');
      expect(monthName(12)).toBe('diciembre');
      expect(monthName(0)).toBeNull();
      expect(monthName(13)).toBeNull();
      expect(monthName(null)).toBeNull();
      expect(yearsAgoLabel(1)).toBe('Hace 1 año');
      expect(yearsAgoLabel(4)).toBe('Hace 4 años');
      expect(defaultWrappedYear(Date.UTC(2026, 5, 15) / 1000)).toBe(2026);
    });

    it('sin historial no hay tarjetas y el estado es vacío', () => {
      expect(isWrappedEmpty(null)).toBe(true);
      expect(isWrappedEmpty(EMPTY_REPORT)).toBe(true);
      expect(buildWrappedCards(EMPTY_REPORT, () => null)).toEqual([]);
    });

    it('con datos construye las tarjetas del año', () => {
      const cards = buildWrappedCards(FULL_REPORT, (id) => (id === 7 ? 'Canción siete' : null));
      const byId = Object.fromEntries(cards.map((c) => [c.id, c]));
      expect(cards.map((c) => c.id)).toEqual([
        'plays',
        'top-track',
        'top-artist',
        'top-genre',
        'top-month',
        'streak',
        'discoveries',
        'first-track',
      ]);
      expect(byId['top-track'].value).toBe('Canción siete');
      expect(byId['top-track'].detail).toContain('42');
      expect(byId['top-month'].value).toBe('marzo');
      expect(byId['streak'].value).toContain('9');
      expect(byId['first-track'].value).toBe('Pista 3');
      expect(byId['plays'].detail).toBe('3 h 12 min');
    });

    it('solo incluye las tarjetas con datos', () => {
      const cards = buildWrappedCards(
        {
          ...FULL_REPORT,
          topMonth: null,
          longestStreakDays: 0,
          newDiscoveries: 0,
          firstTrackId: null,
        },
        () => null,
      );
      expect(cards.map((c) => c.id)).toEqual(['plays', 'top-track', 'top-artist', 'top-genre']);
    });

    it('la paleta sale de los tokens CSS y tiene respaldo sin literales', () => {
      const tokens: Record<string, string> = { '--surface': ' oklch(0.9 0 0) ' };
      const palette = readPalette({ getPropertyValue: (name) => tokens[name] ?? '' });
      expect(palette.background).toBe('oklch(0.9 0 0)');
      expect(palette.accent).toBe('currentColor');
      expect(palette.fontSans).toBe('sans-serif');
    });

    it('fitText recorta con puntos suspensivos sin pasarse del ancho', () => {
      const measure = (value: string) => value.length * 10;
      expect(fitText('corto', 100, measure)).toBe('corto');
      const fitted = fitText('un título larguísimo', 100, measure);
      expect(fitted.endsWith('…')).toBe(true);
      expect(measure(fitted)).toBeLessThanOrEqual(100);
    });

    it('drawWrappedImage dibuja con el contexto recibido', () => {
      const texts: string[] = [];
      const ctx = {
        fillStyle: '',
        font: '',
        textBaseline: '',
        textAlign: '',
        fillRect: vi.fn(),
        fillText: (text: string) => texts.push(text),
        measureText: (value: string) => ({ width: value.length * 8 }),
      } as unknown as CanvasRenderingContext2D;
      const palette = readPalette({ getPropertyValue: () => '' });
      drawWrappedImage(
        ctx,
        FULL_REPORT,
        buildWrappedCards(FULL_REPORT, () => 'T'),
        palette,
      );
      expect(WRAPPED_CANVAS_WIDTH).toBe(1080);
      expect(WRAPPED_CANVAS_HEIGHT).toBe(1350);
      expect(texts).toContain('CX WRAPPED');
      expect(texts).toContain('2024');
      expect(ctx.fillRect).toHaveBeenCalled();
    });
  });

  describe('5. Reglas de código y registro', () => {
    const NEW_FILES = [
      'src/views/DiscoverView.svelte',
      'src/views/WrappedView.svelte',
      'src/lib/components/BookmarksPopover.svelte',
      'src/lib/ipc/discovery.ts',
    ];
    const TOUCHED_COMPONENTS = [
      ...NEW_FILES,
      'src/lib/components/QueueDrawer.svelte',
      'src/lib/components/ContextMenu.svelte',
      'src/lib/components/PlayerBar.svelte',
      'src/lib/components/Sidebar.svelte',
      'src/lib/components/CommandPalette.svelte',
      'src/App.svelte',
    ];

    it('sin colores literales en los archivos nuevos', () => {
      const hex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b');
      const rgb = /\brgba?\(\s*\d+/i;
      const hsl = /\bhsla?\(\s*\d+/i;
      for (const file of NEW_FILES) {
        const src = readWorkspaceFile(file);
        expect(hex.test(src), `${file}: hex literal`).toBe(false);
        expect(rgb.test(src), `${file}: rgb literal`).toBe(false);
        expect(hsl.test(src), `${file}: hsl literal`).toBe(false);
      }
    });

    it('no se anima box-shadow ni se usa "transition: all"', () => {
      const transitionShadow = /transition(?:-property)?\s*:[^;{}]*box-shadow/i;
      const transitionAll = /transition\s*:\s*all\b/i;
      for (const file of TOUCHED_COMPONENTS) {
        const src = readWorkspaceFile(file);
        expect(transitionShadow.test(src), `${file}: transition box-shadow`).toBe(false);
        expect(transitionAll.test(src), `${file}: transition all`).toBe(false);
      }
    });

    it('solo runes de Svelte 5 y sin @tauri-apps/* en componentes ni vistas', () => {
      for (const file of NEW_FILES.filter((f) => f.endsWith('.svelte'))) {
        const src = readWorkspaceFile(file);
        expect(src, `${file}: export let`).not.toMatch(/\bexport\s+let\b/);
        expect(src, `${file}: $:`).not.toMatch(/^\s*\$:/m);
        expect(src, `${file}: createEventDispatcher`).not.toContain('createEventDispatcher');
        expect(src, `${file}: @tauri-apps`).not.toMatch(/@tauri-apps\//);
        expect(src, `${file}: svelte/store`).not.toContain('svelte/store');
      }
    });

    it('lib.rs registra los comandos de descubrimiento y commands.rs el módulo', () => {
      const lib = readWorkspaceFile('src-tauri/src/lib.rs');
      for (const cmd of [
        'wrapped_get',
        'discovery_on_this_day',
        'discovery_similar',
        'queue_set_repeat_n',
        'bookmark_list',
        'bookmark_add',
        'bookmark_remove',
      ]) {
        expect(lib, `lib.rs debe registrar ${cmd}`).toContain(`commands::discovery::${cmd},`);
        expect(readWorkspaceFile('src/lib/ipc/discovery.ts')).toContain(`'${cmd}'`);
      }
      expect(readWorkspaceFile('src-tauri/src/commands.rs')).toContain('pub mod discovery;');
      expect(readWorkspaceFile('src/lib/ipc/index.ts')).toContain("export * from './discovery';");
    });

    it('rutas, Inicio/Estadísticas y paleta enlazan Descubrir y Wrapped', () => {
      const app = readWorkspaceFile('src/App.svelte');
      expect(app).toContain("activeNav === 'discover'");
      expect(app).toContain("activeNav === 'wrapped'");
      expect(app).toContain("case 'nav:discover':");
      expect(app).toContain("case 'nav:wrapped':");
      const home = readWorkspaceFile('src/views/HomeView.svelte');
      expect(home).toContain('onGoToDiscover');
      expect(home).toContain('onGoToWrapped');
      const stats = readWorkspaceFile('src/views/StatsView.svelte');
      expect(stats).toContain('onOpenWrapped');
      const palette = readWorkspaceFile('src/lib/components/CommandPalette.svelte');
      expect(palette).toContain("id: 'nav:discover'");
      expect(palette).toContain("id: 'nav:wrapped'");
    });

    it('la cola, el menú contextual y la barra exponen las funciones nuevas', () => {
      expect(readWorkspaceFile('src/lib/components/ContextMenu.svelte')).toContain(
        'Insertar tras lo último insertado',
      );
      const drawer = readWorkspaceFile('src/lib/components/QueueDrawer.svelte');
      expect(drawer).toContain('REPEAT_N_PRESETS = [2, 3, 5]');
      expect(drawer).toContain('queueStore.setRepeatN');
      expect(readWorkspaceFile('src/lib/components/PlayerBar.svelte')).toContain(
        '<BookmarksPopover',
      );
    });
  });
});
