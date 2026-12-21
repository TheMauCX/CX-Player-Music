/**
 * Preferencias persistidas de visibilidad de columnas en listas locales (`LibraryView`).
 * Se guarda en `localStorage` para aplicarse al instante en Canciones, Carpetas, Favoritos y Playlists.
 */

export type ToggleableColumnKey =
  | 'artist'
  | 'album'
  | 'year'
  | 'playCount'
  | 'rating'
  | 'durationMs'
  | 'mtime'
  | 'ctime'
  | 'favorite';

export const LIBRARY_COLUMN_OPTIONS: readonly { key: ToggleableColumnKey; label: string }[] = [
  { key: 'artist', label: 'Artista' },
  { key: 'album', label: 'Álbum' },
  { key: 'year', label: 'Año' },
  { key: 'playCount', label: 'Reproducciones' },
  { key: 'rating', label: 'Valoración' },
  { key: 'durationMs', label: 'Duración' },
  { key: 'mtime', label: 'Modificado' },
  { key: 'ctime', label: 'Creado' },
  { key: 'favorite', label: 'Favorito' },
];

export type ColumnVisibilityMap = Record<ToggleableColumnKey, boolean>;

const STORAGE_KEY = 'cx-library-visible-columns';

export const DEFAULT_VISIBLE_COLUMNS: ColumnVisibilityMap = {
  artist: true,
  album: true,
  year: true,
  playCount: true,
  rating: true,
  durationMs: true,
  mtime: true,
  ctime: true,
  favorite: true,
};

function loadVisibleColumns(): ColumnVisibilityMap {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULT_VISIBLE_COLUMNS };
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    const out: ColumnVisibilityMap = { ...DEFAULT_VISIBLE_COLUMNS };
    for (const opt of LIBRARY_COLUMN_OPTIONS) {
      if (typeof parsed[opt.key] === 'boolean') {
        out[opt.key] = parsed[opt.key] as boolean;
      }
    }
    return out;
  } catch {
    return { ...DEFAULT_VISIBLE_COLUMNS };
  }
}

class TableColumnsStore {
  visible = $state<ColumnVisibilityMap>(loadVisibleColumns());

  toggle(key: ToggleableColumnKey): void {
    this.set(key, !this.visible[key]);
  }

  set(key: ToggleableColumnKey, value: boolean): void {
    this.visible = { ...this.visible, [key]: value };
    this.persist();
  }

  reset(): void {
    this.visible = { ...DEFAULT_VISIBLE_COLUMNS };
    this.persist();
  }

  private persist(): void {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(this.visible));
    } catch {
      // Sin localStorage (SSR/tests)
    }
  }
}

export const tableColumnsStore = new TableColumnsStore();
