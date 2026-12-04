import { describe, expect, it } from 'vitest';
// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';
import { render } from 'svelte/server';

import StarRating, { ratingFromKey, STAR_COUNT } from './lib/components/StarRating.svelte';
import {
  buildSmartPlaylistRules,
  isRuleComplete,
  joinBetween,
  opsForField,
  SMART_TEMPLATES,
  splitBetween,
} from './lib/components/SmartPlaylistModal.svelte';
import {
  defaultKeepId,
  duplicateGroupKey,
  idsToRemove,
} from './lib/components/DuplicatesManager.svelte';
import {
  addSeparator,
  artistSeparatorWarnings,
  clampInt,
  removeSeparator,
} from './lib/components/settings/LibrarySettings.svelte';
import { decadeRange, groupYearsByDecade } from './views/YearsView.svelte';
import { filterAndSortGenres } from './views/GenresView.svelte';
import {
  HISTORY_PAGE_SIZE,
  historyPageCount,
  resolveHistoryRange,
} from './views/HistoryView.svelte';
import { barPercent, formatListenTime, statsRangeFor } from './views/StatsView.svelte';
import { DEFAULT_SETTINGS } from './lib/ipc';
import type { DuplicateGroup, GenreSummary, TrackRow, YearSummary } from './lib/ipc';

declare const process: { cwd: () => string };

const HASH = String.fromCharCode(35);

const WP45_FILES = [
  'src/views/GenresView.svelte',
  'src/views/YearsView.svelte',
  'src/views/HistoryView.svelte',
  'src/views/StatsView.svelte',
  'src/views/LibraryView.svelte',
  'src/lib/components/StarRating.svelte',
  'src/lib/components/DuplicatesManager.svelte',
  'src/lib/components/SmartPlaylistModal.svelte',
  'src/lib/components/TrackInfoDrawer.svelte',
  'src/lib/components/BatchEditModal.svelte',
  'src/lib/components/ContextMenu.svelte',
  'src/lib/components/CommandPalette.svelte',
  'src/lib/components/Sidebar.svelte',
  'src/lib/components/settings/LibrarySettings.svelte',
  'src/App.svelte',
];

function read(rel: string): string {
  return fs.readFileSync(path.resolve(process.cwd(), rel), 'utf-8');
}

describe('WP45: reglas de código de la UI de biblioteca v3', () => {
  it('ningún archivo del WP contiene colores literales (hex, rgb, hsl)', () => {
    const hex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b');
    const rgb = /\brgba?\(\s*\d+/i;
    const hsl = /\bhsla?\(\s*\d+/i;
    for (const file of WP45_FILES) {
      const src = read(file);
      expect(hex.test(src), `${file}: hex literal`).toBe(false);
      expect(rgb.test(src), `${file}: rgb literal`).toBe(false);
      expect(hsl.test(src), `${file}: hsl literal`).toBe(false);
    }
  });

  it('no se anima box-shadow ni se usa "transition: all"', () => {
    const transitionShadow = /transition(?:-property)?\s*:[^;{}]*box-shadow/i;
    const transitionAll = /transition\s*:\s*all\b/i;
    for (const file of WP45_FILES) {
      const src = read(file);
      expect(transitionShadow.test(src), `${file}: transition box-shadow`).toBe(false);
      expect(transitionAll.test(src), `${file}: transition all`).toBe(false);
      for (const kf of src.matchAll(/@keyframes\s+[^{]+\{[\s\S]*?\}\s*\}/g)) {
        expect(/box-shadow/i.test(kf[0]), `${file}: @keyframes box-shadow`).toBe(false);
      }
    }
  });

  it('solo runes de Svelte 5 y ningún import directo de @tauri-apps/*', () => {
    for (const file of WP45_FILES) {
      const src = read(file);
      expect(/export\s+let\s+/.test(src), `${file}: export let`).toBe(false);
      expect(/^\s*\$:\s+/m.test(src), `${file}: $:`).toBe(false);
      expect(src.includes('createEventDispatcher'), `${file}: dispatcher`).toBe(false);
      expect(/\b(writable|readable)\(/.test(src), `${file}: stores Svelte 4`).toBe(false);
      expect(/@tauri-apps\//.test(src), `${file}: @tauri-apps`).toBe(false);
    }
  });

  it('las vistas y componentes nuevos incluyen overrides para retro-jp y bw', () => {
    const files = WP45_FILES.filter(
      (f) => !f.endsWith('App.svelte') && !f.endsWith('CommandPalette.svelte'),
    );
    for (const file of files) {
      const src = read(file);
      if (file.endsWith('LibraryView.svelte') || file.endsWith('TrackInfoDrawer.svelte')) continue;
      expect(src, file).toContain(":global([data-style='bw'])");
    }
    for (const view of ['GenresView', 'YearsView', 'HistoryView', 'StatsView']) {
      expect(read(`src/views/${view}.svelte`)).toContain(":global([data-style='retro-jp'])");
    }
  });

  it('las filas de listas nuevas son planas (--neu-flat)', () => {
    for (const file of [
      'src/views/YearsView.svelte',
      'src/views/HistoryView.svelte',
      'src/views/StatsView.svelte',
      'src/lib/components/DuplicatesManager.svelte',
    ]) {
      expect(read(file), file).toContain('box-shadow: var(--neu-flat);');
    }
  });

  it('DuplicatesManager nunca borra archivos del disco', () => {
    const src = read('src/lib/components/DuplicatesManager.svelte');
    expect(src).not.toMatch(/remove_file|removeFile|unlink|deleteFile|trash_file/i);
    expect(src).toContain('purgeMissing');
    expect(src).toMatch(/archivos del disco\s+nunca\s+se\s+borran/);
  });
});

describe('WP45: StarRating accesible', () => {
  it('renderiza un radiogroup con 5 radios etiquetados', () => {
    const { body } = render(StarRating, { props: { value: 3, label: 'Valoración de prueba' } });
    expect(body).toContain('role="radiogroup"');
    expect(body).toContain('aria-label="Valoración de prueba"');
    expect(body.match(/role="radio"/g)).toHaveLength(STAR_COUNT);
    expect(body).toContain('aria-label="1 estrella"');
    expect(body).toContain('aria-label="5 estrellas"');
    expect(body.match(/aria-checked="true"/g)).toHaveLength(1);
    expect(body.match(/aria-checked="false"/g)).toHaveLength(STAR_COUNT - 1);
  });

  it('solo una estrella está en el orden de tabulación (roving tabindex)', () => {
    const rated = render(StarRating, { props: { value: 4 } }).body;
    const focusable = rated.match(/<button[^>]*role="radio"[^>]*tabindex="0"/g) ?? [];
    expect(focusable).toHaveLength(1);
    expect(focusable[0]).toContain('aria-label="4 estrellas"');

    const unrated = render(StarRating, { props: { value: null } }).body;
    expect(unrated.match(/<button[^>]*role="radio"[^>]*tabindex="0"/g)).toHaveLength(1);
    expect(unrated.match(/aria-checked="true"/g)).toBeNull();
  });

  it('la versión compacta y la de solo lectura se marcan en el DOM', () => {
    const compact = render(StarRating, { props: { value: 2, compact: true } }).body;
    expect(compact).toContain('is-compact');
    const readonly = render(StarRating, { props: { value: 2, readonly: true } }).body;
    expect(readonly).toContain('aria-readonly="true"');
    expect(readonly).toContain('disabled');
  });

  it('las flechas, las teclas 1-5 y el 0 cambian la valoración', () => {
    expect(ratingFromKey(null, 'ArrowRight')).toBe(1);
    expect(ratingFromKey(3, 'ArrowRight')).toBe(4);
    expect(ratingFromKey(5, 'ArrowRight')).toBe(5);
    expect(ratingFromKey(3, 'ArrowUp')).toBe(4);
    expect(ratingFromKey(3, 'ArrowLeft')).toBe(2);
    expect(ratingFromKey(3, 'ArrowDown')).toBe(2);
    expect(ratingFromKey(1, 'ArrowLeft')).toBeNull();
    for (let n = 1; n <= 5; n += 1) {
      expect(ratingFromKey(null, String(n))).toBe(n);
    }
    expect(ratingFromKey(4, '0')).toBeNull();
    expect(ratingFromKey(2, 'End')).toBe(5);
    expect(ratingFromKey(2, 'Home')).toBeNull();
    expect(ratingFromKey(2, '6')).toBeUndefined();
    expect(ratingFromKey(2, 'a')).toBeUndefined();
  });
});

describe('WP45: plantillas y reglas de Smart Playlists (§2.5)', () => {
  it('las cuatro plantillas v3 generan las reglas del contrato', () => {
    const byId = Object.fromEntries(SMART_TEMPLATES.map((t) => [t.id, t.rules]));
    expect(SMART_TEMPLATES).toHaveLength(4);

    expect(byId['recently-added'].rules).toEqual([
      { field: 'addedAt', op: 'inLastDays', value: '30' },
    ]);

    expect(byId['most-played'].rules).toEqual([{ field: 'playCount', op: 'gte', value: '1' }]);
    expect(byId['most-played'].sortBy).toBe('playCount');
    expect(byId['most-played'].sortDir).toBe('desc');
    expect(byId['most-played'].limit).toBe(100);

    expect(byId['never-played'].rules).toEqual([{ field: 'playCount', op: 'equals', value: '0' }]);

    expect(byId['top-rated'].rules).toEqual([{ field: 'rating', op: 'gte', value: '4' }]);

    for (const tpl of SMART_TEMPLATES) {
      expect(tpl.rules.matchAll).toBe(true);
    }
  });

  it('una plantilla pasa por buildSmartPlaylistRules sin perder reglas, orden ni límite', () => {
    const tpl = SMART_TEMPLATES.find((t) => t.id === 'most-played')!;
    const built = buildSmartPlaylistRules({
      matchAll: tpl.rules.matchAll,
      rules: tpl.rules.rules.map((r) => ({ ...r })),
      limit: String(tpl.rules.limit),
      sortBy: tpl.rules.sortBy ?? null,
      sortDir: tpl.rules.sortDir ?? 'desc',
    });
    expect(built).toEqual({
      matchAll: true,
      rules: [{ field: 'playCount', op: 'gte', value: '1' }],
      limit: 100,
      sortBy: 'playCount',
      sortDir: 'desc',
    });
  });

  it('between usa "min..max", isEmpty ignora el valor y las reglas incompletas se descartan', () => {
    expect(joinBetween(' 1990 ', '1999 ')).toBe('1990..1999');
    expect(splitBetween('1990..1999')).toEqual(['1990', '1999']);
    expect(splitBetween('..')).toEqual(['', '']);
    expect(splitBetween('5')).toEqual(['5', '']);

    expect(isRuleComplete({ field: 'year', op: 'between', value: '1990..' })).toBe(false);
    expect(isRuleComplete({ field: 'year', op: 'between', value: '1990..1999' })).toBe(true);
    expect(isRuleComplete({ field: 'genre', op: 'isEmpty', value: '' })).toBe(true);
    expect(isRuleComplete({ field: 'artist', op: 'contains', value: '  ' })).toBe(false);

    const built = buildSmartPlaylistRules({
      matchAll: false,
      rules: [
        { field: 'year', op: 'between', value: '1990..1999' },
        { field: 'genre', op: 'isEmpty', value: 'basura' },
        { field: 'addedAt', op: 'notInLastDays', value: ' 60 ' },
        { field: 'artist', op: 'contains', value: '' },
      ],
      limit: '',
      sortBy: null,
      sortDir: 'desc',
    });
    expect(built.rules).toEqual([
      { field: 'year', op: 'between', value: '1990..1999' },
      { field: 'genre', op: 'isEmpty', value: '' },
      { field: 'addedAt', op: 'notInLastDays', value: '60' },
    ]);
    expect(built.limit).toBeNull();
    expect(built.sortBy).toBeNull();
    expect(built.sortDir).toBeNull();
  });

  it('inLastDays solo se ofrece en campos de fecha', () => {
    expect(opsForField('addedAt')).toContain('inLastDays');
    expect(opsForField('lastPlayedAt')).toContain('notInLastDays');
    expect(opsForField('rating')).not.toContain('inLastDays');
    expect(opsForField('rating')).toContain('between');
    expect(opsForField('title')).toContain('notContains');
    expect(opsForField('favorite')).toEqual(['equals']);
  });
});

describe('WP45: lógica de las vistas nuevas', () => {
  it('YearsView agrupa por décadas (recientes primero, sin año al final)', () => {
    const years: YearSummary[] = [
      { year: 1999, decade: 1990, trackCount: 3, durationMs: 300 },
      { year: 2011, decade: 2010, trackCount: 5, durationMs: 500 },
      { year: null, decade: null, trackCount: 2, durationMs: 200 },
      { year: 2015, decade: 2010, trackCount: 4, durationMs: 400 },
    ];
    const groups = groupYearsByDecade(years);
    expect(groups.map((g) => g.label)).toEqual(['2010s', '1990s', 'Sin año']);
    expect(groups[0].trackCount).toBe(9);
    expect(groups[0].years.map((y) => y.year)).toEqual([2015, 2011]);
    expect(decadeRange(2010)).toEqual({ from: 2010, to: 2019, label: '2010s' });
  });

  it('GenresView filtra sin acentos y ordena por nombre o por pistas', () => {
    const genres: GenreSummary[] = [
      { genre: 'Rock', trackCount: 5, durationMs: 1, artworkPath: null },
      { genre: 'Électro', trackCount: 9, durationMs: 1, artworkPath: null },
      { genre: 'Ambient', trackCount: 2, durationMs: 1, artworkPath: null },
    ];
    expect(filterAndSortGenres(genres, 'electro', 'name').map((g) => g.genre)).toEqual(['Électro']);
    expect(filterAndSortGenres(genres, '', 'tracks').map((g) => g.genre)).toEqual([
      'Électro',
      'Rock',
      'Ambient',
    ]);
    expect(filterAndSortGenres(genres, '', 'name')[0].genre).toBe('Ambient');
  });

  it('HistoryView calcula rangos de fechas y páginas', () => {
    const now = 1_733_000_000;
    expect(resolveHistoryRange('all', now)).toEqual({});
    expect(resolveHistoryRange('7d', now)).toEqual({ from: now - 7 * 86_400 });
    expect(resolveHistoryRange('30d', now)).toEqual({ from: now - 30 * 86_400 });
    expect(resolveHistoryRange('year', now)).toEqual({ from: now - 365 * 86_400 });
    const today = resolveHistoryRange('today', now).from!;
    expect(today).toBeLessThanOrEqual(now);
    expect(now - today).toBeLessThan(86_400 + 3_600);

    const custom = resolveHistoryRange('custom', now, '2024-03-01', '2024-03-31');
    expect(custom.from).toBeDefined();
    expect(custom.to! - custom.from!).toBeGreaterThanOrEqual(31 * 86_400 - 3_600);
    expect(resolveHistoryRange('custom', now, '', '')).toEqual({});

    expect(HISTORY_PAGE_SIZE).toBe(50);
    expect(historyPageCount(0)).toBe(1);
    expect(historyPageCount(50)).toBe(1);
    expect(historyPageCount(51)).toBe(2);
  });

  it('StatsView calcula rangos, tiempos y alturas de barra', () => {
    const now = 1_733_000_000;
    expect(statsRangeFor('all', now)).toEqual({});
    expect(statsRangeFor('week', now)).toEqual({ from: now - 7 * 86_400 });
    expect(statsRangeFor('month', now)).toEqual({ from: now - 30 * 86_400 });
    expect(statsRangeFor('year', now)).toEqual({ from: now - 365 * 86_400 });

    expect(formatListenTime(0)).toBe('0 min');
    expect(formatListenTime(42 * 60_000)).toBe('42 min');
    expect(formatListenTime((3 * 60 + 12) * 60_000)).toBe('3 h 12 min');

    expect(barPercent(0, 10)).toBe(0);
    expect(barPercent(10, 10)).toBe(100);
    expect(barPercent(1, 1000)).toBe(3);
    expect(barPercent(5, 0)).toBe(0);
  });

  it('DuplicatesManager conserva la primera pista disponible y quita el resto', () => {
    const group: DuplicateGroup = { reason: 'metadata', trackIds: [1, 2, 3] };
    const tracks = {
      1: { id: 1, missing: true } as TrackRow,
      2: { id: 2, missing: false } as TrackRow,
      3: { id: 3, missing: false } as TrackRow,
    };
    expect(defaultKeepId(group, tracks)).toBe(2);
    expect(defaultKeepId(group, {})).toBe(1);
    expect(idsToRemove(group, 2)).toEqual([1, 3]);
    expect(duplicateGroupKey(group)).toBe('metadata:1-2-3');
  });

  it('LibrarySettings avisa de "/" y "&" y gestiona separadores y números', () => {
    expect(artistSeparatorWarnings([';', ' feat. '])).toEqual([]);
    expect(artistSeparatorWarnings(['/'])).toHaveLength(1);
    expect(artistSeparatorWarnings([' & ', '/'])).toHaveLength(2);
    expect(artistSeparatorWarnings(['/', ' / '])).toHaveLength(1);
    expect(DEFAULT_SETTINGS.artistSeparators).not.toContain('/');
    expect(DEFAULT_SETTINGS.artistSeparators).not.toContain('&');

    expect(addSeparator([';'], ' con ')).toEqual([';', ' con ']);
    expect(addSeparator([';'], ';')).toEqual([';']);
    expect(addSeparator([';'], '   ')).toEqual([';']);
    expect(removeSeparator([';', ','], ';')).toEqual([',']);

    expect(clampInt('50', 1, 100, 30)).toBe(50);
    expect(clampInt('500', 1, 100, 30)).toBe(100);
    expect(clampInt('-4', 0, 100, 30)).toBe(0);
    expect(clampInt('abc', 1, 100, 30)).toBe(30);
  });
});

describe('WP45: integración en App, Sidebar, paleta y listas', () => {
  it('Sidebar, App y la paleta enlazan las vistas Géneros, Años, Historial y Estadísticas', () => {
    const sidebar = read('src/lib/components/Sidebar.svelte');
    const app = read('src/App.svelte');
    const palette = read('src/lib/components/CommandPalette.svelte');
    for (const nav of ['genres', 'years', 'history', 'stats']) {
      expect(sidebar, `Sidebar ${nav}`).toContain(`selectNav('${nav}')`);
      expect(app, `App ${nav}`).toContain(`'nav:${nav}'`);
      expect(palette, `Paleta ${nav}`).toContain(`id: 'nav:${nav}'`);
    }
    for (const view of ['GenresView', 'YearsView', 'HistoryView', 'StatsView']) {
      expect(app).toContain(`<${view}`);
    }
  });

  it('LibraryView ofrece columna y orden por valoración, filtros y aviso de aproximados', () => {
    const view = read('src/views/LibraryView.svelte');
    expect(view).toContain("onSort?.('rating')");
    expect(view).toContain('<StarRating');
    expect(view).toContain('Solo perdidas');
    expect(view).toContain('Valoración mínima');
    expect(view).toContain('Resultados aproximados');
    const app = read('src/App.svelte');
    expect(app).toContain('fuzzy: true');
    expect(app).toContain('minRating');
    expect(app).toContain('missingOnly');
  });

  it('el menú contextual incluye el submenú de valoración y la edición usa track_set_rating', () => {
    const menu = read('src/lib/components/ContextMenu.svelte');
    expect(menu).toContain('onSetRating');
    expect(menu).toContain('role="menuitemradio"');
    const drawer = read('src/lib/components/TrackInfoDrawer.svelte');
    expect(drawer).toContain('<StarRating');
    expect(drawer).toContain('libraryStore.setRating');
    expect(drawer).toContain('titleSort');
    expect(drawer).toContain('Géneros normalizados');
    const batch = read('src/lib/components/BatchEditModal.svelte');
    expect(batch).toContain('<StarRating');
    expect(batch).toContain('libraryStore.setRating');
  });

  it('LibrarySettings usa el diálogo de carpeta del IPC y abre el gestor de duplicados', () => {
    const src = read('src/lib/components/settings/LibrarySettings.svelte');
    expect(src).toContain('pickFolderDialog');
    expect(src).toContain('<DuplicatesManager');
    expect(src).toContain('>Biblioteca</h2>');
    for (const field of [
      'libraryExcludedPaths',
      'minTrackDurationS',
      'minTrackSizeKb',
      'artistSeparators',
      'genreSeparators',
      'watchFolders',
      'useFolderCovers',
      'naturalSort',
      'playCountThresholdPct',
      'playCountMinSeconds',
    ]) {
      expect(src, field).toContain(field);
    }
  });
});
