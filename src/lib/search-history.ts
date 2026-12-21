/**
 * Historial ligero y persistente de búsquedas en `localStorage` (compartido por los selectores
 * de búsqueda de Biblioteca y Explorar Online).
 */

const DEFAULT_MAX_ITEMS = 10;

export function loadSearchHistory(storageKey: string): string[] {
  try {
    const raw = localStorage.getItem(storageKey);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((x): x is string => typeof x === 'string' && x.trim().length > 0);
  } catch {
    return [];
  }
}

function saveSearchHistory(storageKey: string, items: string[]): void {
  try {
    localStorage.setItem(storageKey, JSON.stringify(items));
  } catch {
    // Ignora si localStorage no está disponible o lleno
  }
}

export function pushSearchHistory(
  storageKey: string,
  query: string,
  maxItems = DEFAULT_MAX_ITEMS,
): string[] {
  const clean = query.trim();
  if (clean.length < 2) return loadSearchHistory(storageKey);
  const current = loadSearchHistory(storageKey);
  const lower = clean.toLowerCase();
  const next = [clean, ...current.filter((item) => item.toLowerCase() !== lower)].slice(
    0,
    maxItems,
  );
  saveSearchHistory(storageKey, next);
  return next;
}

export function removeSearchHistoryItem(storageKey: string, query: string): string[] {
  const lower = query.trim().toLowerCase();
  const next = loadSearchHistory(storageKey).filter((item) => item.toLowerCase() !== lower);
  saveSearchHistory(storageKey, next);
  return next;
}

export function clearSearchHistory(storageKey: string): string[] {
  saveSearchHistory(storageKey, []);
  return [];
}
