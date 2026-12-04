import type {
  ArtistSummary,
  AudioPathInfo,
  DspConfig,
  DuplicateGroup,
  EqBand,
  EqPreset,
  EqState,
  GenreSummary,
  HistoryEntry,
  HistoryQueryParams,
  HistoryQueryResult,
  Playlist,
  Root,
  StatsRangeParams,
  StatsSummary,
  TopArtist,
  TopTrack,
  TrackRow,
  TracksQueryParams,
  TracksQueryResult,
  YearSummary,
} from '../ipc/types';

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
/** Distancia de Levenshtein para la búsqueda aproximada del mock (`TracksQueryParams.fuzzy`). */
function editDistance(a: string, b: string): number {
  const prev = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    let diag = prev[0];
    prev[0] = i;
    for (let j = 1; j <= b.length; j++) {
      const tmp = prev[j];
      prev[j] = Math.min(prev[j] + 1, prev[j - 1] + 1, diag + (a[i - 1] === b[j - 1] ? 0 : 1));
      diag = tmp;
    }
  }
  return prev[b.length];
}

function fuzzyWords(text: string): string[] {
  return normalizeText(text)
    .split(/[^a-z0-9]+/)
    .filter(Boolean);
}

/** Coincidencia tolerante a erratas: cada palabra buscada se parece a alguna de la pista. */
function fuzzyMatchesTrack(track: TrackRow, term: string): boolean {
  const words = fuzzyWords(`${track.title ?? ''} ${track.artist ?? ''} ${track.album ?? ''}`);
  const tokens = fuzzyWords(term);
  if (tokens.length === 0) return false;
  return tokens.every((token) => {
    const tolerance = token.length <= 4 ? 1 : 2;
    return words.some((w) => editDistance(token, w) <= tolerance);
  });
}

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

  // v3: filtros de género, años, valoración mínima y pistas perdidas (ipc.md §2.2).
  const genre = params.genre?.toLowerCase();
  if (genre || params.yearFrom !== undefined || params.yearTo !== undefined) {
    list = list.filter(
      (t) =>
        (!genre || (t.genre ?? '').toLowerCase() === genre) &&
        (params.yearFrom === undefined || (t.year ?? -1) >= params.yearFrom) &&
        (params.yearTo === undefined || (t.year ?? Number.MAX_SAFE_INTEGER) <= params.yearTo),
    );
  }
  if (params.minRating !== undefined) {
    const min = params.minRating;
    list = list.filter((t) => (t.rating ?? 0) >= min);
  }
  if (params.missingOnly) {
    list = list.filter((t) => t.missing);
  }

  if (params.search && params.search.trim().length > 0) {
    const q = normalizeText(params.search.trim());
    const exact = list.filter((t) => {
      const titleMatch = t.title ? normalizeText(t.title).includes(q) : false;
      const artistMatch = t.artist ? normalizeText(t.artist).includes(q) : false;
      const albumMatch = t.album ? normalizeText(t.album).includes(q) : false;
      return titleMatch || artistMatch || albumMatch;
    });
    // v3: como el backend, `fuzzy` solo actúa si la búsqueda exacta no da resultados.
    list =
      exact.length === 0 && params.fuzzy
        ? list.filter((t) => fuzzyMatchesTrack(t, params.search ?? ''))
        : exact;
  }

  if (params.sort) {
    const key = params.sort;
    const dirMult = params.dir === 'desc' ? -1 : 1;
    list = [...list].sort((a, b) => {
      // v3: `skipCount` no forma parte de `TrackRow`; el mock lo trata como 0.
      const valA = key === 'skipCount' ? 0 : a[key];
      const valB = key === 'skipCount' ? 0 : b[key];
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

// ---------------------------------------------------------------------------
// WP44 — datos mock deterministas de la API v3 (biblioteca, historial y audio)
// ---------------------------------------------------------------------------

/** Artistas agrupados desde las pistas mock (`includeFeatured` no cambia nada: no hay `feat`). */
export function getMockArtists(includeFeatured = false): ArtistSummary[] {
  void includeFeatured;
  const map = new Map<string, { albums: Set<string>; summary: ArtistSummary }>();
  for (const t of MOCK_TRACKS) {
    const name = t.artist ?? 'Artista desconocido';
    let entry = map.get(name);
    if (!entry) {
      entry = {
        albums: new Set<string>(),
        summary: {
          artist: name,
          albumCount: 0,
          trackCount: 0,
          durationMs: 0,
          artworkPath: null,
        },
      };
      map.set(name, entry);
    }
    entry.albums.add(t.album ?? 'Álbum desconocido');
    entry.summary.trackCount += 1;
    entry.summary.durationMs += t.durationMs ?? 0;
  }
  return Array.from(map.values())
    .map((e) => ({ ...e.summary, albumCount: e.albums.size }))
    .sort((a, b) => a.artist.localeCompare(b.artist));
}

export function getMockGenres(): GenreSummary[] {
  const map = new Map<string, GenreSummary>();
  for (const t of MOCK_TRACKS) {
    if (!t.genre) continue;
    const existing = map.get(t.genre);
    if (existing) {
      existing.trackCount += 1;
      existing.durationMs += t.durationMs ?? 0;
    } else {
      map.set(t.genre, {
        genre: t.genre,
        trackCount: 1,
        durationMs: t.durationMs ?? 0,
        artworkPath: null,
      });
    }
  }
  return Array.from(map.values()).sort((a, b) => a.genre.localeCompare(b.genre));
}

export function getMockYears(): YearSummary[] {
  const map = new Map<number | null, YearSummary>();
  for (const t of MOCK_TRACKS) {
    const year = t.year ?? null;
    const existing = map.get(year);
    if (existing) {
      existing.trackCount += 1;
      existing.durationMs += t.durationMs ?? 0;
    } else {
      map.set(year, {
        year,
        decade: year === null ? null : Math.floor(year / 10) * 10,
        trackCount: 1,
        durationMs: t.durationMs ?? 0,
      });
    }
  }
  return Array.from(map.values()).sort((a, b) => {
    if (a.year === null) return 1;
    if (b.year === null) return -1;
    return b.year - a.year;
  });
}

/** Dos grupos fijos de duplicados (por metadatos y por tamaño), ids ordenados. */
export function getMockDuplicates(): DuplicateGroup[] {
  const ids = MOCK_TRACKS.map((t) => t.id);
  if (ids.length < 5) return [];
  return [
    { reason: 'metadata', trackIds: [ids[0], ids[1]] },
    { reason: 'fileSize', trackIds: [ids[2], ids[3], ids[4]] },
  ];
}

/** Marca de tiempo fija (segundos Unix) del evento más reciente del historial mock. */
export const MOCK_HISTORY_BASE_SECONDS = 1_733_000_000;

const MOCK_HISTORY_SIZE = 60;

function buildMockHistory(): HistoryEntry[] {
  const events: HistoryEntry[] = [];
  const count = MOCK_TRACKS.length;
  if (count === 0) return events;
  for (let i = 0; i < MOCK_HISTORY_SIZE; i += 1) {
    const track = MOCK_TRACKS[(i * 7) % count];
    const skipped = i % 9 === 0;
    events.push({
      eventId: i + 1,
      trackId: track.id,
      playedAt: MOCK_HISTORY_BASE_SECONDS - i * 3600,
      listenedMs: skipped ? 12_000 : Math.min(track.durationMs ?? 180_000, 180_000),
      skipped,
    });
  }
  return events;
}

const MOCK_HISTORY: HistoryEntry[] = buildMockHistory();

export function getMockHistory(params: HistoryQueryParams): HistoryQueryResult {
  const limit = Math.max(0, Math.min(500, params.limit));
  const offset = Math.max(0, params.offset);
  const includeSkipped = params.includeSkipped ?? false;
  const filtered = MOCK_HISTORY.filter(
    (e) =>
      (includeSkipped || !e.skipped) &&
      (params.from === undefined || e.playedAt >= params.from) &&
      (params.to === undefined || e.playedAt < params.to) &&
      (params.trackId === undefined || e.trackId === params.trackId),
  ).map((e) => ({ ...e }));
  return { total: filtered.length, items: filtered.slice(offset, offset + limit) };
}

function mockListensInRange(range: StatsRangeParams): HistoryEntry[] {
  return MOCK_HISTORY.filter(
    (e) =>
      !e.skipped &&
      (range.from === undefined || e.playedAt >= range.from) &&
      (range.to === undefined || e.playedAt < range.to),
  );
}

export function getMockTopTracks(limit: number, range: StatsRangeParams = {}): TopTrack[] {
  const map = new Map<number, TopTrack>();
  for (const e of mockListensInRange(range)) {
    const existing = map.get(e.trackId);
    if (existing) {
      existing.plays += 1;
      existing.listenedMs += e.listenedMs;
    } else {
      map.set(e.trackId, { trackId: e.trackId, plays: 1, listenedMs: e.listenedMs });
    }
  }
  return Array.from(map.values())
    .sort((a, b) => b.plays - a.plays || b.listenedMs - a.listenedMs || a.trackId - b.trackId)
    .slice(0, Math.max(0, limit));
}

export function getMockTopArtists(limit: number, range: StatsRangeParams = {}): TopArtist[] {
  const byId = new Map<number, TrackRow>(MOCK_TRACKS.map((t) => [t.id, t]));
  const map = new Map<string, TopArtist>();
  for (const e of mockListensInRange(range)) {
    const artist = byId.get(e.trackId)?.artist ?? 'Artista desconocido';
    const existing = map.get(artist);
    if (existing) {
      existing.plays += 1;
      existing.listenedMs += e.listenedMs;
    } else {
      map.set(artist, { artist, plays: 1, listenedMs: e.listenedMs });
    }
  }
  return Array.from(map.values())
    .sort(
      (a, b) =>
        b.plays - a.plays || b.listenedMs - a.listenedMs || a.artist.localeCompare(b.artist),
    )
    .slice(0, Math.max(0, limit));
}

export function getMockStatsSummary(range: StatsRangeParams = {}): StatsSummary {
  const listens = mockListensInRange(range);
  const byId = new Map<number, TrackRow>(MOCK_TRACKS.map((t) => [t.id, t]));
  const playsByHour = new Array<number>(24).fill(0);
  const playsByWeekday = new Array<number>(7).fill(0);
  const genres = new Map<string, { plays: number; listenedMs: number }>();
  const artists = new Set<string>();
  const tracks = new Set<number>();
  let totalListenedMs = 0;
  for (const e of listens) {
    const date = new Date(e.playedAt * 1000);
    playsByHour[date.getUTCHours()] += 1;
    playsByWeekday[(date.getUTCDay() + 6) % 7] += 1;
    totalListenedMs += e.listenedMs;
    tracks.add(e.trackId);
    const track = byId.get(e.trackId);
    if (track?.artist) artists.add(track.artist);
    if (track?.genre) {
      const g = genres.get(track.genre) ?? { plays: 0, listenedMs: 0 };
      g.plays += 1;
      g.listenedMs += e.listenedMs;
      genres.set(track.genre, g);
    }
  }
  return {
    from: range.from ?? null,
    to: range.to ?? null,
    totalPlays: listens.length,
    totalListenedMs,
    uniqueTracks: tracks.size,
    uniqueArtists: artists.size,
    topTracks: getMockTopTracks(10, range),
    topArtists: getMockTopArtists(10, range),
    topGenres: Array.from(genres.entries())
      .map(([genre, g]) => ({ genre, plays: g.plays, listenedMs: g.listenedMs }))
      .sort((a, b) => b.plays - a.plays || a.genre.localeCompare(b.genre))
      .slice(0, 10),
    playsByHour,
    playsByWeekday,
  };
}

/** Espejo de `BUILTIN_PRESETS` en `src-tauri/src/db/repo_extras.rs` (nombres, preamp y ganancias). */
const BUILTIN_EQ_GAINS: ReadonlyArray<{ name: string; preampDb: number; gains: number[] }> = [
  { name: 'Plano', preampDb: 0, gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
  { name: 'Graves +', preampDb: -6, gains: [6, 5, 4, 2, 0, 0, 0, 0, 0, 0] },
  { name: 'Agudos +', preampDb: -6, gains: [0, 0, 0, 0, 0, 0, 2, 4, 5, 6] },
  { name: 'Voz', preampDb: -4, gains: [-3, -2, -1, 0, 2, 4, 4, 2, 0, -1] },
  { name: 'Loudness', preampDb: -6, gains: [6, 4, 2, 0, -1, -1, 0, 2, 4, 5] },
];

const EQ_BAND_FREQS = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/** Presets de ecualizador integrados de los mocks (ids 1..N, `source: 'builtin'`). */
export function cloneMockEqPresets(): EqPreset[] {
  return BUILTIN_EQ_GAINS.map((preset, index) => ({
    id: index + 1,
    name: preset.name,
    preampDb: preset.preampDb,
    bands: preset.gains.map((gainDb, i): EqBand => ({
      kind: 'peaking',
      freqHz: EQ_BAND_FREQS[i],
      gainDb,
      q: 1.41,
    })),
    source: 'builtin',
    createdAt: 1_700_000_000,
  }));
}

/** Bandas que devuelve el mock de `eqImportAutoeq`. */
export const MOCK_AUTOEQ_PRESET_BANDS: readonly EqBand[] = [
  { kind: 'lowShelf', freqHz: 105, gainDb: 6.5, q: 0.7 },
  { kind: 'peaking', freqHz: 2000, gainDb: -1.9, q: 1.87 },
  { kind: 'highShelf', freqHz: 10000, gainDb: -3.1, q: 0.7 },
];

/** Ruta de audio determinista de la pista mock actual según el EQ y el DSP activos. */
export function getMockAudioPath(eq: EqState, dsp: DspConfig): AudioPathInfo {
  const speedActive = dsp.speed !== 1;
  const processed = eq.enabled || speedActive || dsp.mono;
  return {
    trackId: MOCK_TRACKS[0]?.id ?? null,
    sourceCodec: 'flac',
    sourceSampleRate: 96000,
    sourceBitDepth: 24,
    sourceChannels: 2,
    outputDevice: 'Altavoces (mock)',
    outputSampleRate: 96000,
    outputChannels: 2,
    bitPerfect: !processed,
    stages: [
      { label: 'Decodificador', detail: 'FLAC 24 bit / 96 kHz', active: true },
      {
        label: 'Ecualizador',
        detail: eq.enabled ? `${eq.bands.length} bandas` : 'Desactivado',
        active: eq.enabled,
      },
      {
        label: 'Velocidad',
        detail: `${dsp.speed.toFixed(2)}x`,
        active: speedActive,
      },
      { label: 'Salida', detail: 'WASAPI compartido 96 kHz', active: true },
    ],
  };
}
