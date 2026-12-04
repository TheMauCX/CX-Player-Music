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

import { invoke } from '@tauri-apps/api/core';

import {
  DEFAULT_SETTINGS,
  MOODBAR_BANDS,
  MOODBAR_SEGMENTS,
  activeLineIndex,
  activeWordIndex,
  albumFetchCover,
  buildMockMoodbar,
  formatLrcTime,
  isValidMoodbar,
  lyricsImport,
  moodbarSegment,
  parseExtendedLrc,
  plainTextFromLrc,
  serializeExtendedLrc,
  trackGetMoodbar,
  wordProgress,
} from './lib/ipc';
import { accentSourceFor, errorMessage, normalizeDominantColor } from './lib/stores/visual.svelte';

const HASH = String.fromCharCode(35);

/** Color hex construido en tiempo de ejecución (los literales hex solo viven en tokens.css). */
const H = (digits: string): string => HASH + digits;

function readWorkspaceFile(rel: string): string {
  // Normaliza CRLF → LF: en Windows (CI) el checkout puede convertir los saltos de línea.
  return (fs.readFileSync(path.resolve(process.cwd(), rel), 'utf-8') as string).replace(
    /\r\n/g,
    '\n',
  );
}

function enableTauri(): void {
  Reflect.set(globalThis, 'window', { __TAURI_INTERNALS__: {} });
}

function disableTauri(): void {
  Reflect.deleteProperty(globalThis, 'window');
}

const KARAOKE =
  '[00:12.00]<00:12.00>Hello <00:12.50>big <00:13.20>world\n[00:20.00]Plain line\n[ar:Artista]';

describe('WP47 LRC extendido: lectura y escritura', () => {
  it('lee marcas por palabra y conserva los espacios finales', () => {
    const lines = parseExtendedLrc(KARAOKE);
    expect(lines).toHaveLength(2);
    expect(lines[0].timeMs).toBe(12_000);
    expect(lines[0].text).toBe('Hello big world');
    expect(lines[0].words.map((w) => [w.timeMs, w.text])).toEqual([
      [12_000, 'Hello '],
      [12_500, 'big '],
      [13_200, 'world'],
    ]);
    expect(lines[1].words).toEqual([]);
    expect(lines[1].text).toBe('Plain line');
  });

  it('casos límite: marcador de cierre vacío, "<" literal, varias marcas y entradas vacías', () => {
    const closing = parseExtendedLrc('[00:01.00]Oh <00:01.50>yeah <00:02.00>');
    expect(closing[0].words.map((w) => w.text)).toEqual(['Oh ', 'yeah ']);
    expect(closing[0].text).toBe('Oh yeah');

    const literal = parseExtendedLrc('[00:03.00]I <3 you');
    expect(literal[0].text).toBe('I <3 you');
    expect(literal[0].words).toEqual([]);

    const multi = parseExtendedLrc('[00:10.00][00:30.00]<00:10.00>Eco <00:10.40>eco');
    expect(multi.map((l) => l.timeMs)).toEqual([10_000, 30_000]);
    expect(multi[1].words).toHaveLength(2);

    const single = parseExtendedLrc('[00:04.00]<00:04.00>Solo');
    expect(single[0].words).toEqual([]);

    expect(parseExtendedLrc('')).toEqual([]);
    expect(parseExtendedLrc(null)).toEqual([]);
    expect(parseExtendedLrc('<00:01.00>sin marca de línea')).toEqual([]);
    expect(parseExtendedLrc('[00:12:50]fracción con dos puntos')[0].timeMs).toBe(12_500);
  });

  it('serializar y volver a leer es idempotente y deriva el texto plano', () => {
    const raw = '[00:12.00]<00:12.00>Hello <00:12.50>world\n[01:02.30]Línea simple';
    const once = serializeExtendedLrc(parseExtendedLrc(raw));
    expect(once).toBe(raw);
    expect(serializeExtendedLrc(parseExtendedLrc(once))).toBe(once);
    expect(plainTextFromLrc(raw)).toBe('Hello world\nLínea simple');
  });

  it('formatea tiempos en centésimas y admite más de 99 minutos', () => {
    expect(formatLrcTime(0)).toBe('00:00.00');
    expect(formatLrcTime(59_999)).toBe('00:59.99');
    expect(formatLrcTime(6_000_000)).toBe('100:00.00');
    expect(formatLrcTime(-5)).toBe('00:00.00');
  });
});

describe('WP47 resaltado por tiempo (karaoke)', () => {
  const lines = parseExtendedLrc(KARAOKE);

  it('elige la línea activa por tiempo', () => {
    expect(activeLineIndex(lines, 0)).toBe(-1);
    expect(activeLineIndex(lines, 12_000)).toBe(0);
    expect(activeLineIndex(lines, 19_999)).toBe(0);
    expect(activeLineIndex(lines, 20_000)).toBe(1);
    expect(activeLineIndex([], 5_000)).toBe(-1);
  });

  it('elige la palabra activa por tiempo, incluidos los límites', () => {
    const line = lines[0];
    expect(activeWordIndex(line, 11_999)).toBe(-1);
    expect(activeWordIndex(line, 12_000)).toBe(0);
    expect(activeWordIndex(line, 12_499)).toBe(0);
    expect(activeWordIndex(line, 12_500)).toBe(1);
    expect(activeWordIndex(line, 13_200)).toBe(2);
    expect(activeWordIndex(line, 99_000)).toBe(2);
    expect(activeWordIndex(lines[1], 20_500)).toBe(-1);
  });

  it('el progreso de palabra va de 0 a 1 y la última usa la línea siguiente', () => {
    const line = lines[0];
    expect(wordProgress(line, 0, 12_000, 20_000)).toBe(0);
    expect(wordProgress(line, 0, 12_250, 20_000)).toBeCloseTo(0.5, 5);
    expect(wordProgress(line, 0, 12_500, 20_000)).toBe(1);
    expect(wordProgress(line, 0, 30_000, 20_000)).toBe(1);
    // Última palabra: tope de 3,6 s aunque la línea siguiente esté lejos.
    expect(wordProgress(line, 2, 13_200, 20_000)).toBe(0);
    expect(wordProgress(line, 2, 14_400, 20_000)).toBeCloseTo(0.333, 2);
    expect(wordProgress(line, 2, 99_000, 20_000)).toBe(1);
    expect(wordProgress(line, 9, 12_000, null)).toBe(0);
  });
});

describe('WP47 moodbar', () => {
  it('valida longitud 3 × 200 y valores 0..1', () => {
    const data = buildMockMoodbar(2);
    expect(data).toHaveLength(MOODBAR_SEGMENTS * MOODBAR_BANDS);
    expect(data).toHaveLength(600);
    expect(isValidMoodbar(data)).toBe(true);
    expect(isValidMoodbar(data.slice(1))).toBe(false);
    expect(isValidMoodbar([...data.slice(0, 599), 1.5])).toBe(false);
    expect(isValidMoodbar([...data.slice(0, 599), Number.NaN])).toBe(false);
    expect(isValidMoodbar('x')).toBe(false);
    expect(isValidMoodbar(null)).toBe(false);
  });

  it('lee el segmento [graves, medios, agudos] con disposición segmento-mayor', () => {
    const data = Array.from({ length: 600 }, (_, i) => i / 1000);
    expect(moodbarSegment(data, 0)).toEqual([0, 0.001, 0.002]);
    expect(moodbarSegment(data, 199)).toEqual([0.597, 0.598, 0.599]);
    expect(moodbarSegment([], 3)).toEqual([0, 0, 0]);
  });
});

describe('WP47 acento dinámico: datos, no literales de estilo', () => {
  it('normaliza solo colores hex válidos', () => {
    expect(normalizeDominantColor(H('C42BDD'))).toBe(H('c42bdd'));
    expect(normalizeDominantColor(` ${H('abc')} `)).toBe(H('abc'));
    expect(normalizeDominantColor('red')).toBeNull();
    expect(normalizeDominantColor('url(javascript:1)')).toBeNull();
    expect(normalizeDominantColor(H('12345'))).toBeNull();
    expect(normalizeDominantColor(null)).toBeNull();
  });

  it('solo aplica el acento con dynamicColors activo y color válido', () => {
    expect(accentSourceFor({ dynamicColors: true }, H('336699'))).toBe(H('336699'));
    expect(accentSourceFor({ dynamicColors: false }, H('336699'))).toBeNull();
    expect(accentSourceFor({}, H('336699'))).toBeNull();
    expect(accentSourceFor({ dynamicColors: true }, null)).toBeNull();
    expect(accentSourceFor({ dynamicColors: true }, 'nope')).toBeNull();
  });

  it('extrae el mensaje de errores del backend', () => {
    expect(errorMessage({ code: 'NETWORK_ERROR', message: 'Sin red' })).toBe('Sin red');
    expect(errorMessage('texto')).toBe('texto');
    expect(errorMessage(undefined)).toBe('Error desconocido.');
  });
});

describe('WP47 privacidad: ajustes por defecto y mocks sin red', () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    disableTauri();
  });

  it('todos los ajustes de red y visuales nuevos están desactivados por defecto', () => {
    expect(DEFAULT_SETTINGS.lyricsAutoFetch).toBe(false);
    expect(DEFAULT_SETTINGS.coverAutoFetch).toBe(false);
    expect(DEFAULT_SETTINGS.dynamicColors).toBe(false);
    expect(DEFAULT_SETTINGS.showMoodbar).toBe(false);
  });

  it('fuera de Tauri los comandos usan mocks y no invocan al backend', async () => {
    expect(await albumFetchCover('Álbum', 'Artista')).toBe(false);
    expect(isValidMoodbar(await trackGetMoodbar(7))).toBe(true);
    const lyrics = await lyricsImport(1, 'C:\\letras\\cancion.srt');
    expect(lyrics.syncedLrc).toContain('[00:01.00]');
    await expect(lyricsImport(1, 'C:\\letras\\cancion.pdf')).rejects.toMatchObject({
      code: 'INVALID_INPUT',
    });
    expect(invoke).not.toHaveBeenCalled();
  });
});

describe('WP47 comandos IPC', () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    enableTauri();
  });
  afterEach(() => {
    disableTauri();
  });

  it('lyricsImport, albumFetchCover y trackGetMoodbar usan los nombres y argumentos del contrato', async () => {
    vi.mocked(invoke).mockResolvedValueOnce({
      trackId: 3,
      syncedLrc: '[00:01.00]x',
      plainText: 'x',
      source: 'local',
    });
    await lyricsImport(3, 'C:\\a.ttml');
    expect(invoke).toHaveBeenLastCalledWith('lyrics_import', { id: 3, sourcePath: 'C:\\a.ttml' });

    vi.mocked(invoke).mockResolvedValueOnce(true);
    expect(await albumFetchCover('Kind of Blue')).toBe(true);
    expect(invoke).toHaveBeenLastCalledWith('album_fetch_cover', {
      album: 'Kind of Blue',
      artist: null,
    });

    vi.mocked(invoke).mockResolvedValueOnce(buildMockMoodbar());
    await trackGetMoodbar(5);
    expect(invoke).toHaveBeenLastCalledWith('track_get_moodbar', { id: 5 });
  });

  it('un error de red del backend llega al llamador con su código', async () => {
    vi.mocked(invoke).mockRejectedValueOnce({ code: 'NETWORK_ERROR', message: 'Sin conexión' });
    await expect(albumFetchCover('X', 'Y')).rejects.toMatchObject({ code: 'NETWORK_ERROR' });
  });
});

describe('WP47 design-tokens §6 en tokens.css', () => {
  const css = readWorkspaceFile('src/lib/styles/tokens.css');

  /** Cuerpo de la primera regla cuyo selector contiene `selector`. */
  function ruleBody(selector: string): string {
    const start = css.indexOf(selector);
    expect(start, `selector ${selector}`).toBeGreaterThanOrEqual(0);
    const open = css.indexOf('{', start);
    const close = css.indexOf('}', open);
    return css.slice(open + 1, close);
  }

  it('define --dyn-accent y --dyn-accent-soft derivados de --dyn-accent-source con la marca de respaldo', () => {
    const root = ruleBody(":root,\n[data-theme='dark']");
    expect(root).toContain('--dyn-accent-computed');
    expect(root).toContain('var(--dyn-accent-source)');
    expect(root).toContain('color-mix(');
    expect(root).toMatch(/--dyn-accent:\s*var\(--dyn-accent-computed,\s*var\(--brand-magenta\)\)/);
    expect(root).toMatch(/--dyn-accent-soft:[^;]*20%,\s*transparent/);
    // ≤ 24 % de opacidad para fondos y halos.
    const soft = /--dyn-accent-soft:[^;]*?(\d+)%/.exec(root);
    expect(Number(soft?.[1])).toBeLessThanOrEqual(24);
  });

  it('acota la luminosidad en oscuro y en claro', () => {
    expect(ruleBody(":root,\n[data-theme='dark']")).toMatch(/clamp\(0\.68,\s*l,\s*0\.86\)/);
    expect(ruleBody("[data-theme='light'] {")).toMatch(/clamp\(0\.3,\s*l,\s*0\.44\)/);
  });

  it('en bw y en alto contraste --dyn-accent es la marca del propio estilo', () => {
    expect(ruleBody("[data-contrast='high'] {")).toMatch(
      /--dyn-accent:\s*var\(--brand-magenta\)\s*;/,
    );
    expect(ruleBody("[data-style='bw'],\n[data-style='bw'][data-theme='dark']")).toMatch(
      /--dyn-accent:\s*var\(--brand-magenta\)\s*;/,
    );
  });

  it('define --mood-low/mid/high en los 3 estilos y ambas polaridades', () => {
    const blocks = [
      ":root,\n[data-theme='dark']",
      "[data-theme='light'] {",
      "[data-style='retro-jp'],\n[data-style='retro-jp'][data-theme='dark']",
      "[data-style='retro-jp'][data-theme='light'] {",
      "[data-style='bw'],\n[data-style='bw'][data-theme='dark']",
    ];
    for (const selector of blocks) {
      const body = ruleBody(selector);
      for (const token of ['--mood-low', '--mood-mid', '--mood-high']) {
        expect(body, `${selector} ${token}`).toContain(`${token}:`);
      }
    }
  });

  it('bw usa solo grises de la escala §5.1 y retro-jp la paleta §4.1', () => {
    const bw = ruleBody("[data-style='bw'],\n[data-style='bw'][data-theme='dark']");
    expect(bw).toMatch(/--mood-low:\s*var\(--text-muted\)/);
    expect(bw).toMatch(/--mood-mid:\s*var\(--text-secondary\)/);
    expect(bw).toMatch(/--mood-high:\s*var\(--text-primary\)/);
    const retro = ruleBody("[data-style='retro-jp'],\n[data-style='retro-jp'][data-theme='dark']");
    expect(retro).toMatch(/--mood-low:\s*var\(--retro-coral\)/);
    expect(retro).toMatch(/--mood-mid:\s*var\(--retro-amber\)/);
    expect(retro).toMatch(/--mood-high:\s*var\(--retro-cream\)/);
  });
});

describe('WP47 reglas de UI en los archivos nuevos y modificados', () => {
  const targets = [
    'src/lib/components/LyricsPanel.svelte',
    'src/lib/components/LyricsSyncEditor.svelte',
    'src/lib/components/WaveformSeekbar.svelte',
    'src/lib/components/settings/VisualSettings.svelte',
    'src/lib/stores/visual.svelte.ts',
    'src/lib/ipc/lyrics-visual.ts',
    'src/views/NowPlayingView.svelte',
  ];

  it('§6 sin literales de color (hex, rgb(), hsl()) fuera de tokens.css', () => {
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

  it('solo runes, sin box-shadow animado y sin @tauri-apps/* en componentes ni vistas', () => {
    const transitionBoxShadow = /transition(?:-property)?\s*:[^;{}]*box-shadow[^;{}]*/gi;
    for (const rel of targets) {
      const content = readWorkspaceFile(rel);
      expect(content, rel).not.toMatch(/\bexport\s+let\b/);
      expect(content, rel).not.toMatch(/^\s*\$:/m);
      expect(content, rel).not.toContain('createEventDispatcher');
      expect(content, rel).not.toMatch(/\b(?:writable|readable)\s*\(/);
      expect(content.match(transitionBoxShadow), `${rel} anima box-shadow`).toBeNull();
      if (rel.endsWith('.svelte')) {
        expect(content, rel).not.toContain('@tauri-apps/');
      }
    }
  });

  it('la moodbar se dibuja en canvas leyendo los tokens --mood-* y solo con showMoodbar', () => {
    const seekbar = readWorkspaceFile('src/lib/components/WaveformSeekbar.svelte');
    expect(seekbar).toContain('<canvas');
    expect(seekbar).toContain('getComputedStyle');
    for (const token of ['--mood-low', '--mood-mid', '--mood-high']) {
      expect(seekbar).toContain(token);
    }
    expect(seekbar).toContain('showMoodbar');
  });

  it('el panel de letras respeta el movimiento reducido y el editor usa runes y teclado', () => {
    const panel = readWorkspaceFile('src/lib/components/LyricsPanel.svelte');
    expect(panel).toContain('prefers-reduced-motion');
    expect(panel).toContain('data-reduced-motion');
    expect(panel).toContain('lyric-word');
    const editor = readWorkspaceFile('src/lib/components/LyricsSyncEditor.svelte');
    expect(editor).toContain('stopPropagation');
    expect(editor).toContain('NUDGE_MS = 100');
    expect(editor).toContain('serializeExtendedLrc');
  });

  it('NowPlayingView y el panel usan --dyn-accent', () => {
    expect(readWorkspaceFile('src/views/NowPlayingView.svelte')).toContain('var(--dyn-accent)');
    expect(readWorkspaceFile('src/lib/components/LyricsPanel.svelte')).toContain(
      'var(--dyn-accent)',
    );
  });

  it('el store visual está registrado y no consulta la red salvo con sus ajustes', () => {
    expect(readWorkspaceFile('src/lib/stores/index.ts')).toContain(
      "export * from './visual.svelte'",
    );
    expect(readWorkspaceFile('src/lib/ipc/index.ts')).toContain("export * from './lyrics-visual'");
    const store = readWorkspaceFile('src/lib/stores/visual.svelte.ts');
    expect(store).toContain('lyricsAutoFetch === true');
    expect(store).toContain('coverAutoFetch === true');
    expect(store).toContain('showMoodbar === true');
    expect(store).toContain('dynamicColors');
  });

  it('el backend registra los tres comandos del WP47', () => {
    const lib = readWorkspaceFile('src-tauri/src/lib.rs');
    for (const cmd of ['lyrics_import', 'album_fetch_cover', 'track_get_moodbar']) {
      expect(lib).toContain(`commands::lyrics_visual::${cmd}`);
    }
    expect(readWorkspaceFile('src-tauri/src/commands.rs')).toContain('pub mod lyrics_visual;');
    const moodbar = readWorkspaceFile('src-tauri/src/library/moodbar.rs');
    expect(moodbar).not.toContain('.unwrap()');
  });
});
