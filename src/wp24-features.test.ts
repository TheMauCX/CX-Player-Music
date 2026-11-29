import { describe, expect, it } from 'vitest';
import { computeWheelVolume } from './lib/actions/wheel-volume';
import {
  DEFAULT_DATE_FILTER,
  formatFileDate,
  isDateFilterActive,
  resolveDateRange,
} from './lib/date-filter';
import { queryMockTracks } from './lib/mock/data';

describe('volumen con la rueda del ratón', () => {
  it('sube con la rueda hacia arriba y baja hacia abajo, en pasos de 5', () => {
    expect(computeWheelVolume(50, -100)).toBe(55);
    expect(computeWheelVolume(50, 100)).toBe(45);
  });

  it('respeta el paso fino y los límites 0..100', () => {
    expect(computeWheelVolume(50, -100, 1)).toBe(51);
    expect(computeWheelVolume(98, -100)).toBe(100);
    expect(computeWheelVolume(2, 100)).toBe(0);
  });

  it('no emite cambios cuando ya está en el límite o la rueda no se mueve', () => {
    expect(computeWheelVolume(100, -100)).toBeNull();
    expect(computeWheelVolume(0, 100)).toBeNull();
    expect(computeWheelVolume(50, 0)).toBeNull();
    expect(computeWheelVolume(50, Number.NaN)).toBeNull();
  });
});

describe('filtro por fecha', () => {
  const now = new Date(2026, 10, 9, 15, 30); // 9 nov 2026, hora local
  const startOfToday = Math.floor(new Date(2026, 10, 9).getTime() / 1000);

  it('sin filtro no genera parámetros', () => {
    expect(resolveDateRange(DEFAULT_DATE_FILTER, now)).toEqual({});
    expect(isDateFilterActive(DEFAULT_DATE_FILTER)).toBe(false);
  });

  it('los rangos relativos parten del inicio del día local', () => {
    const today = resolveDateRange({ ...DEFAULT_DATE_FILTER, range: 'today' }, now);
    expect(today).toEqual({ dateField: 'mtime', dateFrom: startOfToday, dateTo: undefined });

    const week = resolveDateRange({ ...DEFAULT_DATE_FILTER, field: 'ctime', range: '7d' }, now);
    expect(week.dateField).toBe('ctime');
    expect(week.dateFrom).toBe(startOfToday - 6 * 86_400);
  });

  it('el rango personalizado incluye el día final completo', () => {
    const params = resolveDateRange(
      { field: 'mtime', range: 'custom', from: '2026-01-01', to: '2026-01-31' },
      now,
    );
    expect(params.dateFrom).toBe(Math.floor(new Date(2026, 0, 1).getTime() / 1000));
    expect(params.dateTo).toBe(Math.floor(new Date(2026, 1, 1).getTime() / 1000));
  });

  it('ignora fechas personalizadas inválidas', () => {
    expect(
      resolveDateRange({ field: 'mtime', range: 'custom', from: 'ayer', to: '' }, now),
    ).toEqual({});
  });

  it('formatea fechas y usa guion si no hay valor', () => {
    expect(formatFileDate(null)).toBe('—');
    expect(formatFileDate(0)).toBe('—');
    expect(formatFileDate(1_700_000_000)).toMatch(/2023/);
  });
});

describe('consulta mock por fecha de modificación y creación', () => {
  it('ordena por mtime y ctime en ambos sentidos', () => {
    const asc = queryMockTracks({ offset: 0, limit: 50, sort: 'mtime', dir: 'asc' }).items;
    const desc = queryMockTracks({ offset: 0, limit: 50, sort: 'ctime', dir: 'desc' }).items;
    for (let i = 1; i < asc.length; i++)
      expect(asc[i].mtime).toBeGreaterThanOrEqual(asc[i - 1].mtime);
    for (let i = 1; i < desc.length; i++) {
      expect(desc[i].ctime ?? 0).toBeLessThanOrEqual(desc[i - 1].ctime ?? 0);
    }
  });

  it('filtra por rango [from, to)', () => {
    const all = queryMockTracks({ offset: 0, limit: 10_000 });
    const sorted = [...all.items].sort((a, b) => a.mtime - b.mtime);
    const from = sorted[Math.floor(sorted.length / 3)].mtime;
    const to = sorted[Math.floor((sorted.length * 2) / 3)].mtime;
    const res = queryMockTracks({
      offset: 0,
      limit: 10_000,
      dateField: 'mtime',
      dateFrom: from,
      dateTo: to,
    });
    expect(res.total).toBeGreaterThan(0);
    expect(res.total).toBeLessThan(all.total);
    expect(res.items.every((t) => t.mtime >= from && t.mtime < to)).toBe(true);
  });
});
