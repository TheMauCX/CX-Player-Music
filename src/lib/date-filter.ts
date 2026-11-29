/**
 * Filtro por fecha de las pistas de una carpeta: convierte el estado de la UI
 * (campo + rango) en los parámetros `dateField`/`dateFrom`/`dateTo` de `tracks_query`.
 */

import type { DateField } from './ipc/types';

export type DateRangePreset = 'all' | 'today' | '7d' | '30d' | 'year' | 'custom';

export interface DateFilterState {
  field: DateField;
  range: DateRangePreset;
  /** Fecha inicial `YYYY-MM-DD` (solo con `range === 'custom'`). */
  from: string;
  /** Fecha final `YYYY-MM-DD`, incluida (solo con `range === 'custom'`). */
  to: string;
}

export const DEFAULT_DATE_FILTER: DateFilterState = {
  field: 'mtime',
  range: 'all',
  from: '',
  to: '',
};

export interface DateQueryParams {
  dateField?: DateField;
  dateFrom?: number;
  dateTo?: number;
}

const DAY_SECONDS = 86_400;

function startOfDay(date: Date): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate());
}

/** `YYYY-MM-DD` interpretado en hora local; `null` si no es una fecha válida. */
function parseLocalDate(value: string): Date | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!match) return null;
  const date = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  return Number.isNaN(date.getTime()) ? null : date;
}

const toSeconds = (date: Date): number => Math.floor(date.getTime() / 1000);

/** Traduce el estado del filtro a parámetros de consulta (vacío si no hay filtro activo). */
export function resolveDateRange(state: DateFilterState, now: Date = new Date()): DateQueryParams {
  const today = startOfDay(now);
  let from: number | undefined;
  let to: number | undefined;

  switch (state.range) {
    case 'all':
      return {};
    case 'today':
      from = toSeconds(today);
      break;
    case '7d':
      from = toSeconds(today) - 6 * DAY_SECONDS;
      break;
    case '30d':
      from = toSeconds(today) - 29 * DAY_SECONDS;
      break;
    case 'year':
      from = toSeconds(new Date(today.getFullYear(), 0, 1));
      break;
    case 'custom': {
      const fromDate = parseLocalDate(state.from);
      const toDate = parseLocalDate(state.to);
      if (fromDate) from = toSeconds(fromDate);
      // El día final se incluye completo: el límite superior es el inicio del día siguiente.
      if (toDate) {
        to = toSeconds(new Date(toDate.getFullYear(), toDate.getMonth(), toDate.getDate() + 1));
      }
      break;
    }
  }

  if (from === undefined && to === undefined) return {};
  return { dateField: state.field, dateFrom: from, dateTo: to };
}

/** `true` si el filtro restringe el resultado. */
export function isDateFilterActive(state: DateFilterState): boolean {
  return Object.keys(resolveDateRange(state)).length > 0;
}

/** Fecha corta localizada (`05 nov 2026`) o `—` si no hay valor. */
export function formatFileDate(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || seconds <= 0) return '—';
  return new Date(seconds * 1000).toLocaleDateString('es-ES', {
    day: '2-digit',
    month: 'short',
    year: 'numeric',
  });
}
