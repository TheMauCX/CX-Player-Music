import { describe, expect, it } from 'vitest';
import {
  MOCK_PLAYLISTS,
  MOCK_ROOTS,
  MOCK_TRACKS,
  calculateVirtualWindow,
  formatDuration,
  normalizeText,
  queryMockTracks,
} from './lib/mock/data';

describe('Generador de Datos Mock y Virtualización (WP03)', () => {
  describe('Dataset determinista de 5 000 pistas', () => {
    it('Genera exactamente 5 000 pistas con IDs secuenciales', () => {
      expect(MOCK_TRACKS.length).toBe(5000);
      expect(MOCK_TRACKS[0].id).toBe(1);
      expect(MOCK_TRACKS[4999].id).toBe(5000);
    });

    it('Contiene pistas de MauCX incluyendo canciones con halo y con acentos', () => {
      const maucxTracks = MOCK_TRACKS.filter((t) => t.artist === 'MauCX');
      expect(maucxTracks.length).toBeGreaterThanOrEqual(100);

      // Pistas especiales iniciales
      const track1 = MOCK_TRACKS[0];
      expect(track1.artist).toBe('MauCX');
      expect(track1.title).toBe('Starlight Reverie');
      expect(track1.favorite).toBe(true);

      const track2 = MOCK_TRACKS[1];
      expect(track2.artist).toBe('MauCX');
      expect(track2.title).toBe('Canción de Medianoche');
      expect(track2.favorite).toBe(true);
    });

    it('Todas las pistas tienen campos obligatorios válidos según TrackRow', () => {
      for (let i = 0; i < 50; i++) {
        const t = MOCK_TRACKS[i];
        expect(t.id).toBeGreaterThan(0);
        expect([1, 2]).toContain(t.rootId);
        expect(typeof t.path).toBe('string');
        expect(typeof t.title).toBe('string');
        expect(typeof t.artist).toBe('string');
        expect(typeof t.album).toBe('string');
        expect(t.durationMs).toBeGreaterThan(0);
        expect(typeof t.favorite).toBe('boolean');
        expect(t.dominantColor).toBeNull(); // No hex sueltos
      }
    });

    it('Contiene 5 playlists según especificación', () => {
      expect(MOCK_PLAYLISTS.length).toBe(5);
      const names = MOCK_PLAYLISTS.map((p) => p.name);
      expect(names).toContain('Estudio');
      expect(names).toContain('Gym');
      expect(names).toContain('Demos MauCX');
      expect(names).toContain('Focus & Flow');
      expect(names).toContain('Nocturna');
    });

    it('Contiene 2 raíces: 1 local y 1 Google Drive', () => {
      expect(MOCK_ROOTS.length).toBe(2);
      const local = MOCK_ROOTS.find((r) => r.kind === 'local');
      const drive = MOCK_ROOTS.find((r) => r.kind === 'drive');
      expect(local).toBeDefined();
      expect(local?.path).toContain('MauCX\\Music');
      expect(drive).toBeDefined();
      expect(drive?.path).toContain('Mi unidad\\Música');
    });
  });

  describe('Búsqueda flexible y normalización de acentos', () => {
    it('Normaliza texto con acentos correctamente', () => {
      expect(normalizeText('Canción')).toBe('cancion');
      expect(normalizeText('Última Frontera')).toBe('ultima frontera');
      expect(normalizeText('Sinfonía')).toBe('sinfonia');
    });

    it('Encuentra pistas con acentos buscando sin tildes', () => {
      const res = queryMockTracks({
        search: 'cancion',
        offset: 0,
        limit: 10,
      });
      expect(res.total).toBeGreaterThanOrEqual(1);
      const found = res.items.some((t) => t.title === 'Canción de Medianoche');
      expect(found).toBe(true);
    });

    it('Filtra solo favoritos correctamente', () => {
      const res = queryMockTracks({
        favoritesOnly: true,
        offset: 0,
        limit: 100,
      });
      expect(res.items.every((t) => t.favorite)).toBe(true);
    });

    it('Ordena por título ascendente y descendente', () => {
      const resAsc = queryMockTracks({
        sort: 'title',
        dir: 'asc',
        offset: 0,
        limit: 10,
      });
      const resDesc = queryMockTracks({
        sort: 'title',
        dir: 'desc',
        offset: 0,
        limit: 10,
      });

      expect(resAsc.items[0].title).toBeDefined();
      expect(resDesc.items[0].title).toBeDefined();
      expect(resAsc.items[0].title !== resDesc.items[0].title).toBe(true);
    });
  });

  describe('Cálculo de ventana virtualizada a 60 fps', () => {
    it('Calcula la ventana inicial (scrollTop = 0) con overscan', () => {
      const win = calculateVirtualWindow(0, 600, 5000, 44, 8);
      // startIndex = max(0, 0 - 8) = 0
      expect(win.startIndex).toBe(0);
      // visibleCount = ceil(600/44) + 16 = 14 + 16 = 30
      expect(win.visibleCount).toBe(30);
      expect(win.endIndex).toBe(30);
      expect(win.totalHeight).toBe(5000 * 44);
      expect(win.offsetY).toBe(0);
    });

    it('Calcula la ventana en medio de la lista con scroll', () => {
      const win = calculateVirtualWindow(4400, 600, 5000, 44, 8);
      // scrollTop = 4400 -> rawIndex = 100
      // startIndex = max(0, 100 - 8) = 92
      expect(win.startIndex).toBe(92);
      expect(win.visibleCount).toBe(30);
      expect(win.endIndex).toBe(122);
      expect(win.offsetY).toBe(92 * 44);
    });

    it('No sobrepasa el totalCount al final del scroll', () => {
      const totalHeight = 5000 * 44;
      const win = calculateVirtualWindow(totalHeight - 600, 600, 5000, 44, 8);
      expect(win.endIndex).toBe(5000);
      expect(win.startIndex).toBeLessThan(5000);
      expect(win.visibleCount).toBeLessThanOrEqual(30);
    });

    it('Maneja valores negativos de scrollTop de forma segura', () => {
      const win = calculateVirtualWindow(-100, 600, 5000, 44, 8);
      expect(win.startIndex).toBe(0);
      expect(win.offsetY).toBe(0);
    });
  });

  describe('Formato de duraciones', () => {
    it('Formatea milisegundos a m:ss correctamente', () => {
      expect(formatDuration(0)).toBe('0:00');
      expect(formatDuration(65000)).toBe('1:05');
      expect(formatDuration(214000)).toBe('3:34');
      expect(formatDuration(null)).toBe('0:00');
    });
  });
});
