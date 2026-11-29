import type { Playlist, Root, TrackRow, TracksQueryParams, TracksQueryResult } from '../ipc/types';

/**
 * Generador determinista de números pseudoaleatorios (Mulberry32).
 * Garantiza reproducibilidad exacta en todas las ejecuciones sin depender de Math.random().
 */
function createPrng(seed: number) {
  let s = seed >>> 0;
  return function next(): number {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export const MOCK_ROOTS: Root[] = [
  {
    id: 1,
    path: 'C:\\Users\\MauCX\\Music',
    kind: 'local',
    addedAt: 1700000000000,
  },
  {
    id: 2,
    path: 'G:\\Mi unidad\\Música',
    kind: 'drive',
    addedAt: 1700500000000,
  },
];

export const MOCK_PLAYLISTS: Playlist[] = [
  {
    id: 1,
    name: 'Estudio',
    rulesJson: null,
    createdAt: 1700000000000,
    position: 0,
    trackCount: 420,
  },
  {
    id: 2,
    name: 'Gym',
    rulesJson: null,
    createdAt: 1700010000000,
    position: 1,
    trackCount: 350,
  },
  {
    id: 3,
    name: 'Demos MauCX',
    rulesJson: null,
    createdAt: 1700020000000,
    position: 2,
    trackCount: 118,
  },
  {
    id: 4,
    name: 'Focus & Flow',
    rulesJson: null,
    createdAt: 1700030000000,
    position: 3,
    trackCount: 500,
  },
  {
    id: 5,
    name: 'Nocturna',
    rulesJson: null,
    createdAt: 1700040000000,
    position: 4,
    trackCount: 280,
  },
];

const GENRES = [
  'Synthwave',
  'Electronic',
  'Ambient',
  'Lo-Fi',
  'IDM',
  'Post-Rock',
  'Indie Dance',
  'Cyberpunk',
] as const;

const OTHER_ARTISTS = [
  'Tycho',
  'Daft Punk',
  'CHVRCHES',
  'The Midnight',
  'Gunship',
  'Carpenter Brut',
  'Kavinsky',
  'Boards of Canada',
  'Jon Hopkins',
  'Bonobo',
  'ODESZA',
  'Porter Robinson',
  'Madeon',
  'Lorn',
  'Com Truise',
  'M83',
  'Gorillaz',
  'Massive Attack',
  'Aphex Twin',
];

const TITLE_ADJECTIVES = [
  'Neon',
  'Velvet',
  'Cosmic',
  'Silent',
  'Solar',
  'Lunar',
  'Crystal',
  'Deep',
  'Golden',
  'Electric',
  'Astral',
  'Endless',
  'Infinite',
  'Retro',
  'Spectral',
  'Parallel',
  'Cyber',
  'Echoing',
  'Nocturnal',
  'Ethereal',
  'Vivid',
  'Secret',
];

const TITLE_NOUNS = [
  'Dreams',
  'Echoes',
  'Horizon',
  'Night',
  'Wave',
  'Pulse',
  'Odyssey',
  'Voyage',
  'City',
  'Sky',
  'Memory',
  'Shadow',
  'Dawn',
  'Light',
  'Frequency',
  'Sphere',
  'Dimension',
  'Signals',
  'Reflections',
  'Circuit',
  'Mirage',
  'Journey',
];

const MAUCX_SPECIAL_TRACKS: Array<{
  title: string;
  album: string;
  genre: string;
  durationMs: number;
  favorite: boolean;
}> = [
  {
    title: 'Starlight Reverie',
    album: 'Dualidad',
    genre: 'Synthwave',
    durationMs: 214000,
    favorite: true,
  },
  {
    title: 'Canción de Medianoche',
    album: 'Dualidad',
    genre: 'Synthwave',
    durationMs: 198000,
    favorite: true,
  },
  {
    title: 'Luz & Sombra',
    album: 'Dualidad',
    genre: 'Electronic',
    durationMs: 245000,
    favorite: false,
  },
  {
    title: 'Horizonte Magenta',
    album: 'Dualidad',
    genre: 'Synthwave',
    durationMs: 182000,
    favorite: true,
  },
  {
    title: 'Ecos en el Vacío',
    album: 'Dualidad',
    genre: 'Ambient',
    durationMs: 305000,
    favorite: false,
  },
  {
    title: 'Corazón Eléctrico',
    album: 'Dualidad',
    genre: 'Synthwave',
    durationMs: 210000,
    favorite: true,
  },
  {
    title: 'Última Frontera',
    album: 'Dualidad',
    genre: 'Electronic',
    durationMs: 260000,
    favorite: false,
  },
  {
    title: 'Sinfonía del Espacio',
    album: 'Dualidad',
    genre: 'Ambient',
    durationMs: 330000,
    favorite: false,
  },
  {
    title: 'Destello Carmesí',
    album: 'Dualidad',
    genre: 'Synthwave',
    durationMs: 195000,
    favorite: true,
  },
  {
    title: 'Reflejo Silente',
    album: 'Dualidad',
    genre: 'Ambient',
    durationMs: 280000,
    favorite: false,
  },
];

/**
 * Genera deterministamente exactamente 5 000 pistas para pruebas de rendimiento y virtualización.
 */
function generateDeterministicTracks(count = 5000): TrackRow[] {
  const prng = createPrng(133742);
  const tracks: TrackRow[] = [];

  const baseTimestamp = 1700000000000;
  const baseSeconds = Math.floor(baseTimestamp / 1000);

  for (let i = 1; i <= count; i++) {
    const isSpecialMauCx = i <= MAUCX_SPECIAL_TRACKS.length;
    const isSprinkledMauCx = !isSpecialMauCx && i % 47 === 0;

    let title: string;
    let artist: string;
    let album: string;
    let genre: string;
    let durationMs: number;
    let favorite: boolean;

    if (isSpecialMauCx) {
      const spec = MAUCX_SPECIAL_TRACKS[i - 1];
      title = spec.title;
      artist = 'MauCX';
      album = spec.album;
      genre = spec.genre;
      durationMs = spec.durationMs;
      favorite = spec.favorite;
    } else if (isSprinkledMauCx) {
      const adj = TITLE_ADJECTIVES[Math.floor(prng() * TITLE_ADJECTIVES.length)];
      const noun = TITLE_NOUNS[Math.floor(prng() * TITLE_NOUNS.length)];
      title = `${adj} ${noun} (MauCX VIP)`;
      artist = 'MauCX';
      album = 'Singles & Demos MauCX';
      genre = GENRES[Math.floor(prng() * GENRES.length)];
      durationMs = 150000 + Math.floor(prng() * 240000);
      favorite = prng() < 0.35;
    } else {
      const artistIndex = Math.floor(prng() * OTHER_ARTISTS.length);
      artist = OTHER_ARTISTS[artistIndex];
      const adj = TITLE_ADJECTIVES[Math.floor(prng() * TITLE_ADJECTIVES.length)];
      const noun = TITLE_NOUNS[Math.floor(prng() * TITLE_NOUNS.length)];
      title = `${adj} ${noun}`;
      album = `${artist} Anthology Vol. ${1 + (i % 5)}`;
      genre = GENRES[Math.floor(prng() * GENRES.length)];
      durationMs = 120000 + Math.floor(prng() * 300000);
      favorite = prng() < 0.15;
    }

    const isDrive = prng() < 0.3;
    const rootId = isDrive ? 2 : 1;
    const rootPrefix = isDrive ? 'G:\\Mi unidad\\Música\\' : 'C:\\Users\\MauCX\\Music\\';
    const cleanAlbum = album.replace(/[^\w\s-]/g, '').trim();
    const cleanTitle = title.replace(/[^\w\s-]/g, '').trim();
    const path = `${rootPrefix}${artist}\\${cleanAlbum}\\${i.toString().padStart(2, '0')} - ${cleanTitle}.flac`;

    tracks.push({
      id: i,
      rootId,
      path,
      title,
      artist,
      album,
      albumArtist: artist,
      trackNo: 1 + (i % 16),
      discNo: 1,
      year: 2010 + (i % 16),
      genre,
      durationMs,
      artworkPath: null,
      dominantColor: null,
      favorite,
      playCount: Math.floor(prng() * 45),
      lastPlayedAt: prng() > 0.4 ? baseTimestamp - Math.floor(prng() * 864000000) : null,
      addedAt: baseTimestamp - Math.floor(prng() * 2592000000),
      mtime: baseSeconds - Math.floor(prng() * 31536000),
      ctime: baseSeconds - Math.floor(prng() * 63072000),
      missing: false,
    });
  }

  return tracks;
}

export const MOCK_TRACKS: TrackRow[] = generateDeterministicTracks(5000);

export function getMockTracks(): TrackRow[] {
  return MOCK_TRACKS;
}

export function getMockPlaylists(): Playlist[] {
  return MOCK_PLAYLISTS;
}

export function getMockRoots(): Root[] {
  return MOCK_ROOTS;
}

/**
 * Normaliza cadenas removiendo acentos y pasando a minúsculas para búsquedas flexibles.
 */
export function normalizeText(str: string): string {
  return str
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase();
}

/**
 * Filtro y ordenación mock para TracksQueryParams.
 */
export function queryMockTracks(params: TracksQueryParams): TracksQueryResult {
  let list = MOCK_TRACKS;

  if (params.favoritesOnly) {
    list = list.filter((t) => t.favorite);
  }

  if (params.playlistId !== undefined) {
    if (params.playlistId === 1) {
      list = list.filter((t) => t.genre === 'Ambient' || t.genre === 'Lo-Fi');
    } else if (params.playlistId === 2) {
      list = list.filter((t) => t.genre === 'Synthwave' || t.genre === 'Cyberpunk');
    } else if (params.playlistId === 3) {
      list = list.filter((t) => t.artist === 'MauCX');
    } else if (params.playlistId === 4) {
      list = list.filter((t) => t.id % 3 === 0);
    } else if (params.playlistId === 5) {
      list = list.filter((t) => t.id % 5 === 0);
    }
  }

  if (params.dateFrom !== undefined || params.dateTo !== undefined) {
    const field = params.dateField ?? 'mtime';
    list = list.filter((t) => {
      const raw = field === 'addedAt' ? Math.floor(t.addedAt / 1000) : (t[field] ?? t.mtime);
      return (
        (params.dateFrom === undefined || raw >= params.dateFrom) &&
        (params.dateTo === undefined || raw < params.dateTo)
      );
    });
  }

  if (params.search && params.search.trim().length > 0) {
    const q = normalizeText(params.search.trim());
    list = list.filter((t) => {
      const titleMatch = t.title ? normalizeText(t.title).includes(q) : false;
      const artistMatch = t.artist ? normalizeText(t.artist).includes(q) : false;
      const albumMatch = t.album ? normalizeText(t.album).includes(q) : false;
      return titleMatch || artistMatch || albumMatch;
    });
  }

  if (params.sort) {
    const key = params.sort;
    const dirMult = params.dir === 'desc' ? -1 : 1;
    list = [...list].sort((a, b) => {
      const valA = a[key];
      const valB = b[key];
      if (valA === null || valA === undefined) return 1;
      if (valB === null || valB === undefined) return -1;
      if (typeof valA === 'string' && typeof valB === 'string') {
        return valA.localeCompare(valB) * dirMult;
      }
      return ((valA as number) - (valB as number)) * dirMult;
    });
  }

  const total = list.length;
  const items = list.slice(params.offset, params.offset + params.limit);
  return { total, items };
}

/**
 * Cálculo determinista de la ventana virtual para renderizado a 60 fps.
 */
export interface VirtualWindow {
  startIndex: number;
  endIndex: number;
  visibleCount: number;
  totalHeight: number;
  offsetY: number;
}

export function calculateVirtualWindow(
  scrollTop: number,
  containerHeight: number,
  totalCount: number,
  itemHeight = 44,
  overscan = 8,
): VirtualWindow {
  const safeScrollTop = Math.max(0, scrollTop);
  const totalHeight = totalCount * itemHeight;
  const startIndex = Math.max(0, Math.floor(safeScrollTop / itemHeight) - overscan);
  const visibleCount = Math.ceil(containerHeight / itemHeight) + 2 * overscan;
  const endIndex = Math.min(totalCount, startIndex + visibleCount);
  const offsetY = startIndex * itemHeight;

  return {
    startIndex,
    endIndex,
    visibleCount: endIndex - startIndex,
    totalHeight,
    offsetY,
  };
}

/**
 * Utilidad de formato de duración milisegundos a m:ss.
 */
export function formatDuration(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || isNaN(ms)) return '0:00';
  const totalSeconds = Math.max(0, Math.floor(ms / 1000));
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}:${seconds.toString().padStart(2, '0')}`;
}
