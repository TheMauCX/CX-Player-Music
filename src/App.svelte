<script lang="ts">
  import { untrack } from 'svelte';
  import { DEFAULT_DATE_FILTER, resolveDateRange, type DateFilterState } from './lib/date-filter';
  import type {
    SortDir,
    SortKey,
    TrackDetail,
    TrackRow,
    TracksQueryParams,
    UpdateInfo,
    UpdateProgressEvent,
  } from './lib/ipc/types';
  import {
    appCheckUpdate,
    appInstallUpdate,
    libraryCounts,
    pickOpenFiles,
    tracksQuery,
    tracksQueryIds,
    trackSetFavorite,
    windowSetMiniMode,
    listenFileDrop,
    listenCliFiles,
    listenEnterMiniMode,
    listenExitMiniMode,
    listenUpdateProgress,
  } from './lib/ipc';
  import {
    downloadsStore,
    libraryStore,
    playerStore,
    playlistsStore,
    queueStore,
    settingsStore,
  } from './lib/stores';
  import './lib/ui-motion.svelte';

  import TopBar from './lib/components/TopBar.svelte';
  import WindowControls from './lib/components/WindowControls.svelte';
  import UpdateBanner from './lib/components/UpdateBanner.svelte';
  import CatalogBanner from './lib/components/CatalogBanner.svelte';
  import Sidebar, { type SidebarNav } from './lib/components/Sidebar.svelte';
  import PlayerBar from './lib/components/PlayerBar.svelte';
  import QueueDrawer from './lib/components/QueueDrawer.svelte';
  import TrackInfoDrawer from './lib/components/TrackInfoDrawer.svelte';
  import NeuButton from './lib/components/NeuButton.svelte';
  import Icon from './lib/components/Icon.svelte';

  import LibraryView from './views/LibraryView.svelte';
  import HomeView from './views/HomeView.svelte';
  import NowPlayingView from './views/NowPlayingView.svelte';
  import MiniPlayerView from './views/MiniPlayerView.svelte';
  import SettingsView from './views/SettingsView.svelte';
  import Showcase from './views/Showcase.svelte';
  import AlbumsView from './views/AlbumsView.svelte';
  import AlbumDetailView from './views/AlbumDetailView.svelte';
  import ArtistsView from './views/ArtistsView.svelte';
  import ArtistDetailView from './views/ArtistDetailView.svelte';
  import FoldersView from './views/FoldersView.svelte';
  import GenresView from './views/GenresView.svelte';
  import YearsView, { type YearRange } from './views/YearsView.svelte';
  import HistoryView from './views/HistoryView.svelte';
  import StatsView from './views/StatsView.svelte';
  import DiscoverView from './views/DiscoverView.svelte';
  import WrappedView from './views/WrappedView.svelte';
  import VisualizerView from './views/VisualizerView.svelte';
  import ExploreOnlineView from './views/ExploreOnlineView.svelte';
  import DownloadsView from './views/DownloadsView.svelte';
  import CommandPalette from './lib/components/CommandPalette.svelte';

  // Navegación de vistas
  let activeView = $state<'library' | 'now-playing' | 'mini-player' | 'settings' | 'showcase'>(
    'library',
  );
  let viewBeforeMini = $state<'library' | 'now-playing' | 'settings' | 'showcase'>('library');
  // Rastrea si la ventana nativa ya se encuentra en modo mini para evitar llamadas IPC duplicadas
  // cuando el cambio lo inicia el propio backend (`app://enter-mini-mode` / `app://exit-mini-mode`).
  let windowInMiniMode = false;
  let activeNav = $state<SidebarNav>('home');
  const SIDEBAR_COLLAPSED_KEY = 'cx-sidebar-collapsed';
  function loadSidebarCollapsed(): boolean {
    try {
      return localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === 'true';
    } catch {
      return false;
    }
  }
  let sidebarCollapsed = $state<boolean>(loadSidebarCollapsed());

  function toggleSidebarCollapsed() {
    sidebarCollapsed = !sidebarCollapsed;
    try {
      localStorage.setItem(SIDEBAR_COLLAPSED_KEY, String(sidebarCollapsed));
    } catch {
      // Ignora si localStorage no está disponible
    }
  }

  interface NavSnapshot {
    activeView: 'library' | 'settings';
    activeNav: SidebarNav;
    selectedAlbum: string | null;
    selectedArtist: string | null;
    selectedFolder: { path: string; name: string } | null;
    selectedGenre: string | null;
    selectedYearRange: YearRange | null;
  }

  const MAX_NAV_HISTORY = 40;
  let navHistory = $state<NavSnapshot[]>([
    {
      activeView: 'library',
      activeNav: 'home',
      selectedAlbum: null,
      selectedArtist: null,
      selectedFolder: null,
      selectedGenre: null,
      selectedYearRange: null,
    },
  ]);
  let navHistoryIndex = $state(0);
  let isRestoringNavHistory = false;

  const canGoBack = $derived(navHistoryIndex > 0);
  const canGoForward = $derived(navHistoryIndex < navHistory.length - 1);

  function navSnapshotSignature(s: NavSnapshot): string {
    return JSON.stringify([
      s.activeView,
      s.activeNav,
      s.selectedAlbum,
      s.selectedArtist,
      s.selectedFolder?.path ?? null,
      s.selectedGenre,
      s.selectedYearRange?.from ?? null,
      s.selectedYearRange?.to ?? null,
    ]);
  }

  function applyNavSnapshot(snap: NavSnapshot) {
    isRestoringNavHistory = true;
    const wasFolder = selectedFolder !== null;
    activeView = snap.activeView;
    activeNav = snap.activeNav;
    selectedAlbum = snap.selectedAlbum;
    selectedArtist = snap.selectedArtist;
    selectedFolder = snap.selectedFolder ? { ...snap.selectedFolder } : null;
    selectedGenre = snap.selectedGenre;
    selectedYearRange = snap.selectedYearRange ? { ...snap.selectedYearRange } : null;
    if (selectedFolder !== null) {
      applySortForContext(true);
    } else if (wasFolder) {
      applySortForContext(false);
    }
    if (snap.activeView === 'library') {
      void loadTracks();
    }
    queueMicrotask(() => {
      isRestoringNavHistory = false;
    });
  }

  function handleGoBack() {
    if (navHistoryIndex <= 0) return;
    navHistoryIndex -= 1;
    applyNavSnapshot(navHistory[navHistoryIndex]);
  }

  function handleGoForward() {
    if (navHistoryIndex >= navHistory.length - 1) return;
    navHistoryIndex += 1;
    applyNavSnapshot(navHistory[navHistoryIndex]);
  }

  let selectedAlbum = $state<string | null>(null);
  let selectedArtist = $state<string | null>(null);
  let selectedFolder = $state<{ path: string; name: string } | null>(null);
  // WP45: filtros por género y por rango de años (vistas Géneros y Años/Décadas)
  let selectedGenre = $state<string | null>(null);
  let selectedYearRange = $state<YearRange | null>(null);
  // WP45: filtros de la lista de pistas (valoración mínima, solo perdidas) y búsqueda aproximada
  let minRating = $state(0);
  let missingOnly = $state(false);
  let fuzzyActive = $state(false);
  // Filtro por fecha de modificación/creación: solo se aplica al explorar una carpeta
  let dateFilter = $state<DateFilterState>({ ...DEFAULT_DATE_FILTER });
  let isCommandPaletteOpen = $state(false);
  let isQueueOpen = $state(false);
  let isTrackInfoOpen = $state(false);
  let editingTrackId = $state<number | null>(null);

  // Búsqueda y ordenación (persistidas en localStorage: biblioteca general y carpetas)
  const SORT_LIBRARY_KEY = 'cx-sort-library';
  const SORT_FOLDER_KEY = 'cx-sort-folder';
  const VALID_SORT_KEYS = new Set<SortKey>([
    'title',
    'artist',
    'album',
    'durationMs',
    'addedAt',
    'year',
    'playCount',
    'rating',
    'lastPlayedAt',
    'mtime',
    'ctime',
  ]);

  function loadSavedSort(storageKey: string, fallback: { key: SortKey; dir: SortDir }) {
    try {
      const raw = localStorage.getItem(storageKey);
      if (!raw) return fallback;
      const parsed = JSON.parse(raw) as { key?: unknown; dir?: unknown };
      const key =
        typeof parsed.key === 'string' && VALID_SORT_KEYS.has(parsed.key as SortKey)
          ? (parsed.key as SortKey)
          : fallback.key;
      const dir: SortDir = parsed.dir === 'desc' ? 'desc' : 'asc';
      return { key, dir };
    } catch {
      return fallback;
    }
  }

  function saveSort(storageKey: string, key: SortKey, dir: SortDir) {
    try {
      localStorage.setItem(storageKey, JSON.stringify({ key, dir }));
    } catch {
      // Ignora si localStorage no está disponible
    }
  }

  function applySortForContext(isFolder: boolean) {
    const saved = isFolder
      ? loadSavedSort(SORT_FOLDER_KEY, { key: 'mtime', dir: 'desc' })
      : loadSavedSort(SORT_LIBRARY_KEY, { key: 'title', dir: 'asc' });
    sortKey = saved.key;
    sortDir = saved.dir;
  }

  const initialSort = loadSavedSort(SORT_LIBRARY_KEY, { key: 'title', dir: 'asc' });
  let searchQuery = $state('');
  let sortKey = $state<SortKey>(initialSort.key);
  let sortDir = $state<SortDir>(initialSort.dir);
  let lastCliNavSignature = '';

  // Estado de pistas consultadas por IPC
  let tracks = $state<TrackRow[]>([]);
  let totalTracksCount = $state(0);
  let favoritesCount = $state(0);
  let totalLibraryTracks = $state(0);

  // Manejo de errores y pistas no disponibles (OFFLINE_UNAVAILABLE / NOT_FOUND)
  let failedTrackIds = $state<Set<number>>(new Set());
  let offlineNotice = $state<string | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | null = null;

  // Actualizador automático (WP30)
  let updateInfo = $state<UpdateInfo | null>(null);
  let updateProgress = $state<UpdateProgressEvent | null>(null);
  let updateDismissed = $state(false);
  let isUpdating = $state(false);

  const AUDIO_EXTENSIONS = new Set([
    'mp3',
    'wav',
    'flac',
    'ogg',
    'opus',
    'm4a',
    'aac',
    'alac',
    'aiff',
    'aif',
    'wma',
  ]);

  function isAudioFile(path: string): boolean {
    const ext = path.split('.').pop()?.toLowerCase();
    return ext ? AUDIO_EXTENSIONS.has(ext) : false;
  }

  function getParentDirectory(filePath: string): string {
    const lastSlash = Math.max(filePath.lastIndexOf('/'), filePath.lastIndexOf('\\'));
    if (lastSlash > 0) {
      return filePath.slice(0, lastSlash);
    }
    return filePath;
  }

  async function handleDroppedPaths(paths: string[]) {
    if (!paths || paths.length === 0) return;

    const folders: string[] = [];
    const audioFiles: string[] = [];

    for (const p of paths) {
      if (isAudioFile(p)) {
        audioFiles.push(p);
      } else {
        folders.push(p);
      }
    }

    // 1. Si es carpeta, añadir raíz y escanear
    for (const folder of folders) {
      try {
        const root = await libraryStore.addRoot(folder, 'local');
        if (root) {
          await libraryStore.rescan(root.id);
        }
      } catch (err) {
        console.error('Error al añadir carpeta arrastrada:', folder, err);
      }
    }

    // 2. Si son archivos de audio, asegurarse de que estén indexados o reproducirlos/añadirlos a la cola
    if (audioFiles.length > 0) {
      const parentDirs = Array.from(new Set(audioFiles.map(getParentDirectory)));
      for (const parent of parentDirs) {
        try {
          const root = await libraryStore.addRoot(parent, 'local');
          if (root) {
            await libraryStore.rescan(root.id);
          }
        } catch {
          // Ya existe como raíz
        }
      }

      await loadTracks();
      await loadCounts();

      const matchedTrackIds: number[] = [];
      for (const file of audioFiles) {
        const norm = file.replace(/\\/g, '/');
        const found = tracks.find(
          (t) => t.path === norm || t.path === file || norm.endsWith(t.path),
        );
        if (found) {
          matchedTrackIds.push(found.id);
        }
      }

      if (matchedTrackIds.length > 0) {
        if (playerStore.isPlaying) {
          await queueStore.add(matchedTrackIds, 'end');
        } else {
          await playerStore.playTracks(matchedTrackIds, 0);
        }
      }
    }
  }

  // Inicialización de stores al montar la app (§AGENTS.md)
  $effect(() => {
    void libraryStore.init();
    void playerStore.init();
    void queueStore.init();
    void playlistsStore.init();
    const settingsInitPromise = settingsStore.init();
    void settingsInitPromise.then(() => {
      if (!disposed) void downloadsStore.init();
    });

    let disposed = false;
    let updateCheckTimer: ReturnType<typeof setTimeout> | null = null;
    let catalogCheckTimer: ReturnType<typeof setTimeout> | null = null;
    let unlistenDrop: (() => void) | undefined;
    let unlistenCli: (() => void) | undefined;
    let unlistenMini: (() => void) | undefined;
    let unlistenExitMini: (() => void) | undefined;
    let unlistenUpdateProgress: (() => void) | undefined;

    void listenFileDrop((paths) => {
      void handleDroppedPaths(paths);
    }).then((un) => {
      unlistenDrop = un;
    });

    // Rust (`os::handle_cli_args`) ya indexó el archivo y arrancó la reproducción instantánea;
    // aquí abrimos su carpeta (sin repetir navegación en reenvíos de resync) y refrescamos la lista.
    void listenCliFiles((paths) => {
      if (Array.isArray(paths) && paths.length > 0) {
        const audioPath = paths.find((p) => typeof p === 'string' && isAudioFile(p));
        if (audioPath) {
          const signature = paths.join('|');
          if (signature !== lastCliNavSignature) {
            lastCliNavSignature = signature;
            const parentNorm = getParentDirectory(audioPath).replace(/\\/g, '/');
            const folderName = parentNorm.split('/').filter(Boolean).pop() ?? parentNorm;
            resetSelections();
            dateFilter = { ...DEFAULT_DATE_FILTER };
            activeNav = 'folders';
            selectedFolder = { path: parentNorm, name: folderName };
            applySortForContext(true);
            void settingsInitPromise.then(() => {
              if (!disposed) {
                activeView = settingsStore.openFileFocusNowPlaying ? 'now-playing' : 'library';
              }
            });
          }
        }
      }
      void libraryStore.loadCollections();
      void loadCounts();
      void loadTracks();
    }).then((un) => {
      unlistenCli = un;
    });

    // Al minimizar la ventana, el backend ya aplicó el modo mini: sincronizamos solo la vista UI
    void listenEnterMiniMode(() => {
      windowInMiniMode = true;
      isCommandPaletteOpen = false;
      if (activeView !== 'mini-player') {
        viewBeforeMini = activeView;
      }
      activeView = 'mini-player';
    }).then((un) => {
      unlistenMini = un;
    });

    // Al maximizar o ampliar la ventana desde modo mini, el backend ya restauró el tamaño normal
    void listenExitMiniMode(() => {
      windowInMiniMode = false;
      if (activeView === 'mini-player') {
        activeView = viewBeforeMini;
      }
    }).then((un) => {
      unlistenExitMini = un;
    });

    // Progreso de descarga e instalación del actualizador automático
    void listenUpdateProgress((payload) => {
      updateProgress = payload;
      if (payload.stage === 'error') {
        isUpdating = false;
      }
    }).then((un) => {
      if (disposed) {
        un();
      } else {
        unlistenUpdateProgress = un;
      }
    });

    // Comprobación silenciosa al iniciar tras un delay no bloqueante (~2.5s)
    updateCheckTimer = setTimeout(() => {
      void settingsInitPromise
        .then(async () => {
          if (disposed || !settingsStore.autoCheckUpdates) return;
          const info = await appCheckUpdate();
          if (!disposed && info.available) {
            updateInfo = info;
            updateDismissed = false;
          }
        })
        .catch(() => {
          // Silencioso si no hay conexión o falla el comprobador de actualizaciones
        });
    }, 2500);

    // Comprobación silenciosa del catálogo oficial tras ~1.8s (y auto-sync si está activo)
    catalogCheckTimer = setTimeout(() => {
      void settingsInitPromise
        .then(async () => {
          if (disposed) return;
          const check = await libraryStore.checkCatalog(settingsStore.current.catalogUrl ?? null, {
            silent: true,
          });
          if (disposed || !check) return;
          const pendingCount = check.newOrUpdatedTracks;
          if (settingsStore.current.catalogAutoSync !== false && pendingCount > 0) {
            await libraryStore.syncCatalog({
              urlOverride: settingsStore.current.catalogUrl ?? null,
              destDirOverride: settingsStore.current.catalogDestDir ?? null,
            });
          }
        })
        .catch(() => {
          // Silencioso si no hay conexión o falla el catálogo al iniciar
        });
    }, 1800);

    return () => {
      disposed = true;
      libraryStore.destroy();
      playerStore.destroy();
      queueStore.destroy();
      downloadsStore.destroy();
      if (noticeTimer) clearTimeout(noticeTimer);
      if (tailLoadTimer) clearTimeout(tailLoadTimer);
      if (updateCheckTimer) clearTimeout(updateCheckTimer);
      if (catalogCheckTimer) clearTimeout(catalogCheckTimer);
      if (unlistenDrop) unlistenDrop();
      if (unlistenCli) unlistenCli();
      if (unlistenMini) unlistenMini();
      if (unlistenExitMini) unlistenExitMini();
      if (unlistenUpdateProgress) unlistenUpdateProgress();
    };
  });

  // Sincroniza el modo mini de la ventana nativa en un único punto para evitar carreras
  // o llamadas duplicadas cuando la transición proviene del propio backend.
  function syncWindowMiniMode(targetMini: boolean) {
    if (windowInMiniMode === targetMini) return;
    windowInMiniMode = targetMini;
    const alwaysOnTop = targetMini ? untrack(() => settingsStore.miniPlayerAlwaysOnTop) : false;
    void windowSetMiniMode(targetMini, alwaysOnTop).catch(() => {
      // Ignora errores en entorno web o de pruebas
    });
  }

  $effect(() => {
    const isMini = activeView === 'mini-player';
    untrack(() => syncWindowMiniMode(isMini));
  });

  // Registra automáticamente el historial de navegación (Atrás / Adelante)
  $effect(() => {
    if (activeView !== 'library' && activeView !== 'settings') return;
    const snap: NavSnapshot = {
      activeView,
      activeNav,
      selectedAlbum,
      selectedArtist,
      selectedFolder: selectedFolder ? { ...selectedFolder } : null,
      selectedGenre,
      selectedYearRange: selectedYearRange ? { ...selectedYearRange } : null,
    };
    untrack(() => {
      if (isRestoringNavHistory) return;
      const current = navHistory[navHistoryIndex];
      if (current && navSnapshotSignature(current) === navSnapshotSignature(snap)) return;
      const next = navHistory.slice(0, navHistoryIndex + 1);
      next.push(snap);
      if (next.length > MAX_NAV_HISTORY) {
        next.shift();
      }
      navHistory = next;
      navHistoryIndex = next.length - 1;
    });
  });

  // Mantiene la pista mostrada alineada con la cola cuando el backend avanza solo (fin de pista)
  $effect(() => {
    const queueTrackId = queueStore.currentTrackId;
    untrack(() => playerStore.reconcileWithQueue(queueTrackId));
  });

  // Reacciona a errores de reproducción (OFFLINE_UNAVAILABLE / NOT_FOUND) marcando la pista y saltando a la siguiente
  $effect(() => {
    const err = playerStore.lastError;
    if (err && err.trackId) {
      if (err.code === 'OFFLINE_UNAVAILABLE' || err.code === 'NOT_FOUND') {
        const nextSet = new Set(failedTrackIds);
        nextSet.add(err.trackId);
        failedTrackIds = nextSet;

        offlineNotice =
          err.code === 'OFFLINE_UNAVAILABLE'
            ? 'Pista no disponible sin conexión (Google Drive). Saltando a la siguiente…'
            : 'Archivo no encontrado en disco. Saltando a la siguiente…';

        if (noticeTimer) clearTimeout(noticeTimer);
        noticeTimer = setTimeout(() => {
          offlineNotice = null;
        }, 4000);

        void playerStore.next();
      }
    }
  });

  // Atajos globales dentro de la ventana (§WP10, §WP21, §WP22)
  function handleWindowKeyDown(event: KeyboardEvent) {
    // 0. Ctrl+K / Cmd+K: Paleta de comandos (funciona incluso dentro de inputs)
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      isCommandPaletteOpen = !isCommandPaletteOpen;
      return;
    }

    // 0b. Alt+ArrowLeft / Alt+ArrowRight: navegación atrás / adelante
    if (event.altKey && !event.ctrlKey && !event.metaKey) {
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        handleGoBack();
        return;
      }
      if (event.key === 'ArrowRight') {
        event.preventDefault();
        handleGoForward();
        return;
      }
    }

    const target = event.target as HTMLElement | null;
    if (target) {
      const tagName = target.tagName;
      if (
        tagName === 'INPUT' ||
        tagName === 'TEXTAREA' ||
        tagName === 'SELECT' ||
        target.isContentEditable
      ) {
        return;
      }
    }

    // 1. Space: play/pausa (prevenir scroll)
    if (event.code === 'Space' || event.key === ' ') {
      event.preventDefault();
      void playerStore.toggle();
      return;
    }

    // 2. Ctrl+ArrowLeft / Ctrl+ArrowRight: anterior / siguiente
    if (event.ctrlKey || event.metaKey) {
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        void playerStore.prev();
        return;
      }
      if (event.key === 'ArrowRight') {
        event.preventDefault();
        void playerStore.next();
        return;
      }
    } else {
      // 3. ArrowLeft / ArrowRight: seek ±5 000 ms
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        const currentPos = playerStore.displayPositionMs;
        const targetPos = Math.max(0, currentPos - 5000);
        void playerStore.seek(targetPos);
        return;
      }
      if (event.key === 'ArrowRight') {
        event.preventDefault();
        const currentPos = playerStore.displayPositionMs;
        const maxDuration = playerStore.durationMs ?? currentPos + 5000;
        const targetPos = Math.min(maxDuration, currentPos + 5000);
        void playerStore.seek(targetPos);
        return;
      }
    }

    // 4. ArrowUp / ArrowDown: volumen ±0.05 (clamp 0..1)
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      const nextVol = Math.min(1, playerStore.volume + 0.05);
      void playerStore.setVolume(nextVol);
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const nextVol = Math.max(0, playerStore.volume - 0.05);
      void playerStore.setVolume(nextVol);
      return;
    }
  }

  // Título dinámico para la vista activa de biblioteca
  const viewTitle = $derived.by(() => {
    if (selectedGenre) return `Género: ${selectedGenre}`;
    if (selectedYearRange) return `Años: ${selectedYearRange.label}`;
    if (selectedAlbum) return `Álbum: ${selectedAlbum}`;
    if (selectedArtist) return `Artista: ${selectedArtist}`;
    if (selectedFolder) return `Carpeta: ${selectedFolder.name}`;
    if (activeNav === 'favorites') return 'Canciones Favoritas';
    if (typeof activeNav === 'number') {
      const pl = playlistsStore.playlists.find((p) => p.id === activeNav);
      return pl ? pl.name : 'Playlist';
    }
    return 'Biblioteca Musical';
  });

  // Pista actual combinando detalle de playerStore y lista de pistas
  const currentPlayingTrack = $derived.by(() => {
    if (playerStore.currentTrack) return playerStore.currentTrack;
    if (playerStore.currentTrackId !== null) {
      const found = tracks.find((t) => t.id === playerStore.currentTrackId);
      if (found) return found;
    }
    return tracks[0] ?? null;
  });

  const INITIAL_TRACKS_PAGE = 200;
  const TAIL_TRACKS_CHUNK = 500;

  // Consulta progresiva por ventanas (200 inmediatas + resto en lotes) con cancelación secuencial
  let querySequence = 0;
  let tailLoadTimer: ReturnType<typeof setTimeout> | null = null;
  let lastTrackQueryParams: TracksQueryParams | null = null;

  async function loadTracks() {
    const seq = ++querySequence;
    if (tailLoadTimer) {
      clearTimeout(tailLoadTimer);
      tailLoadTimer = null;
    }
    const search = searchQuery;
    const baseParams: TracksQueryParams = {
      sort: sortKey,
      dir: sortDir,
      offset: 0,
      limit: INITIAL_TRACKS_PAGE,
      favoritesOnly: activeNav === 'favorites',
      playlistId: typeof activeNav === 'number' ? activeNav : undefined,
      album: selectedAlbum ?? undefined,
      artist: selectedArtist ?? undefined,
      folderPrefix: selectedFolder?.path ?? undefined,
      genre: selectedGenre ?? undefined,
      yearFrom: selectedYearRange?.from,
      yearTo: selectedYearRange?.to,
      minRating: minRating > 0 ? minRating : undefined,
      missingOnly: missingOnly ? true : undefined,
      ...resolveDateRange(dateFilter),
    };

    try {
      let res = await tracksQuery({ ...baseParams, search });
      let fuzzy = false;

      // Búsqueda difusa automática cuando no hay resultados exactos (backend o mock).
      if (search.trim().length > 0 && res.total === 0) {
        const approx = await tracksQuery({ ...baseParams, search, fuzzy: true });
        if (approx.total > 0) {
          res = approx;
          fuzzy = true;
        }
      }

      if (seq !== querySequence) return;

      const resolvedParams: TracksQueryParams = { ...baseParams, search, fuzzy };
      lastTrackQueryParams = resolvedParams;
      tracks = res.items;
      totalTracksCount = res.total;
      fuzzyActive = fuzzy;

      if (res.total > res.items.length) {
        let nextOffset = res.items.length;
        let accumulated = res.items;
        const scheduleTail = () => {
          tailLoadTimer = setTimeout(() => {
            tailLoadTimer = null;
            if (seq !== querySequence) return;
            void tracksQuery({
              ...resolvedParams,
              offset: nextOffset,
              limit: TAIL_TRACKS_CHUNK,
            })
              .then((page) => {
                if (seq !== querySequence || page.items.length === 0) return;
                accumulated = accumulated.concat(page.items);
                tracks = accumulated;
                nextOffset += page.items.length;
                if (nextOffset < page.total) {
                  scheduleTail();
                }
              })
              .catch(() => {
                // Mantiene lo ya cargado si falla un lote tardío
              });
          }, 16);
        };
        scheduleTail();
      }
    } catch (err) {
      console.error('Error consultando pistas:', err);
    }
  }

  // Consulta única de contadores globales (total + favoritos)
  async function loadCounts() {
    try {
      const counts = await libraryCounts();
      favoritesCount = counts.favorites;
      totalLibraryTracks = counts.total;
    } catch {
      // Ignora error inicial
    }
  }

  // Reactividad para recargar pistas cuando cambian los filtros o se finaliza un escaneo
  $effect(() => {
    void libraryStore.scanProgress?.phase;
    void libraryStore.pack?.phase;
    void libraryStore.catalogProgress?.phase;
    void libraryStore.catalogSyncState;
    // Recarga también al cambiar las colecciones (vigilancia de carpetas, purga de perdidas…)
    void libraryStore.albums;
    void loadTracks();
    void loadCounts();
  });

  function handleSearch(q: string) {
    searchQuery = q;
    if (activeView !== 'library') {
      activeView = 'library';
    }
    if (q.trim().length > 0 && activeNav === 'home') {
      activeNav = 'all';
      resetSelections();
    }
  }

  function handleNavigate(view: string) {
    if (
      view === 'library' ||
      view === 'now-playing' ||
      view === 'mini-player' ||
      view === 'settings' ||
      view === 'showcase'
    ) {
      if (view === 'mini-player' && activeView !== 'mini-player') {
        viewBeforeMini = activeView;
        isCommandPaletteOpen = false;
      }
      activeView = view;
      if (view === 'settings') activeNav = 'settings';
      if (view === 'showcase') activeNav = 'showcase';
      if (view === 'library' && (activeNav === 'settings' || activeNav === 'showcase')) {
        activeNav = 'home';
        resetSelections();
        void loadTracks();
      }
    }
  }

  /** Limpia los filtros de colección (álbum, artista, carpeta, género, años). */
  function resetSelections() {
    selectedAlbum = null;
    selectedArtist = null;
    selectedFolder = null;
    selectedGenre = null;
    selectedYearRange = null;
  }

  function handleSelectNav(nav: SidebarNav) {
    const wasFolder = selectedFolder !== null;
    activeNav = nav;
    resetSelections();
    if (wasFolder) applySortForContext(false);
    if (nav === 'showcase') {
      activeView = 'showcase';
    } else if (nav === 'settings') {
      activeView = 'settings';
    } else {
      activeView = 'library';
      void loadTracks();
    }
  }

  async function handlePaletteAction(actionId: string) {
    switch (actionId) {
      case 'nav:albums':
        activeNav = 'albums';
        selectedAlbum = null;
        selectedArtist = null;
        selectedFolder = null;
        activeView = 'library';
        await loadTracks();
        break;
      case 'nav:artists':
        activeNav = 'artists';
        selectedAlbum = null;
        selectedArtist = null;
        selectedFolder = null;
        activeView = 'library';
        await loadTracks();
        break;
      case 'nav:folders':
        activeNav = 'folders';
        selectedAlbum = null;
        selectedArtist = null;
        selectedFolder = null;
        activeView = 'library';
        await loadTracks();
        break;
      case 'nav:genres':
      case 'nav:years':
      case 'nav:history':
      case 'nav:stats':
      case 'nav:discover':
      case 'nav:wrapped':
      case 'nav:downloads':
        handleSelectNav(actionId.slice(4) as SidebarNav);
        break;
      case 'nav:favorites':
        activeNav = 'favorites';
        selectedAlbum = null;
        selectedArtist = null;
        selectedFolder = null;
        activeView = 'library';
        await loadTracks();
        break;
      case 'player:toggle':
        await playerStore.toggle();
        break;
      case 'player:next':
        await playerStore.next();
        break;
      case 'player:prev':
        await playerStore.prev();
        break;
      case 'settings:toggle-theme':
        await settingsStore.toggleTheme();
        break;
      case 'settings:toggle-ui-style':
        await settingsStore.toggleUiStyle();
        break;
      case 'queue:toggle-shuffle':
        await queueStore.toggleShuffle();
        break;
      case 'library:rescan':
        await handleRescanRoot();
        break;
      case 'backup:export':
        await settingsStore.exportBackup();
        break;
    }
  }

  // Reproduce pistas a partir del índice seleccionado (§WP09)
  async function handlePlayTrack(_track: TrackRow, index: number) {
    if (tracks.length < totalTracksCount && lastTrackQueryParams) {
      const allIds = await tracksQueryIds({ ...lastTrackQueryParams, offset: 0, limit: 0 });
      if (allIds.length > 0) {
        await playerStore.playTracks(allIds, index);
        return;
      }
    }
    const visibleIds = tracks.map((t) => t.id);
    await playerStore.playTracks(visibleIds, index);
  }

  function handleSelectTrack(track: TrackRow) {
    // Seleccionar para foco sin interrumpir reproducción
    if (playerStore.currentTrackId === null) {
      const idx = tracks.findIndex((t) => t.id === track.id);
      void handlePlayTrack(track, idx >= 0 ? idx : 0);
    }
  }

  async function handleToggleFavorite(trackId: number) {
    if (trackId <= 0) return;
    const item = tracks.find((t) => t.id === trackId);
    const currentIsFav =
      playerStore.currentTrack?.id === trackId
        ? playerStore.currentTrack.favorite
        : item
          ? item.favorite
          : false;
    const nextVal = !currentIsFav;
    await trackSetFavorite(trackId, nextVal);
    if (item) {
      item.favorite = nextVal;
    }
    if (playerStore.currentTrack && playerStore.currentTrack.id === trackId) {
      playerStore.currentTrack = { ...playerStore.currentTrack, favorite: nextVal };
    }
    void loadCounts();
    if (activeNav === 'favorites') {
      void loadTracks();
    }
  }

  function handleSort(key: SortKey) {
    if (sortKey === key) {
      sortDir = sortDir === 'asc' ? 'desc' : 'asc';
    } else {
      sortKey = key;
      sortDir = key === 'mtime' || key === 'ctime' || key === 'addedAt' ? 'desc' : 'asc';
    }
    saveSort(selectedFolder ? SORT_FOLDER_KEY : SORT_LIBRARY_KEY, sortKey, sortDir);
  }

  async function handleOpenAudioFiles() {
    const files = await pickOpenFiles([
      {
        name: 'Archivos de audio',
        extensions: ['mp3', 'flac', 'wav', 'ogg', 'opus', 'm4a', 'aac', 'alac', 'aiff', 'aif'],
      },
    ]);
    if (files.length === 0) return;

    const firstAudio = files.find((p) => isAudioFile(p));
    await handleDroppedPaths(files);
    if (firstAudio) {
      const parentNorm = getParentDirectory(firstAudio).replace(/\\/g, '/');
      const folderName = parentNorm.split('/').filter(Boolean).pop() ?? parentNorm;
      resetSelections();
      dateFilter = { ...DEFAULT_DATE_FILTER };
      activeNav = 'folders';
      selectedFolder = { path: parentNorm, name: folderName };
      applySortForContext(true);
      await loadTracks();
      await loadCounts();
    }
  }

  async function handleAddLocalFolder() {
    const root = await libraryStore.pickAndAddRoot('local');
    if (root) {
      await libraryStore.rescan(root.id);
      await loadTracks();
      await loadCounts();
    }
  }

  async function handleAddDriveFolder() {
    const root = await libraryStore.pickAndAddRoot('drive');
    if (root) {
      await libraryStore.rescan(root.id);
      await loadTracks();
      await loadCounts();
    }
  }

  async function handleRemoveRoot(id: number) {
    await libraryStore.removeRoot(id);
    await loadTracks();
    await loadCounts();
  }

  async function handleRescanRoot(id?: number) {
    await libraryStore.rescan(id);
    await loadTracks();
    await loadCounts();
  }

  async function handleAddToQueue(trackId: number, mode: 'next' | 'end') {
    await queueStore.add([trackId], mode);
  }

  async function handleAddToPlaylist(trackId: number, playlistId: number) {
    await playlistsStore.addTracks(playlistId, [trackId]);
    if (activeNav === playlistId) {
      await loadTracks();
    }
    await loadCounts();
  }

  async function handleBatchAddToPlaylist(trackIds: number[], playlistId: number) {
    await playlistsStore.addTracks(playlistId, trackIds);
    if (activeNav === playlistId) {
      await loadTracks();
    }
    await loadCounts();
  }

  async function handleCreatePlaylist(name: string) {
    return await playlistsStore.create(name);
  }

  async function handleRenamePlaylist(id: number, name: string) {
    return await playlistsStore.rename(id, name);
  }

  async function handleDeletePlaylist(id: number) {
    await playlistsStore.deleteWithUndo(id);
    if (activeNav === id) {
      activeNav = 'all';
      activeView = 'library';
      await loadTracks();
    }
  }

  async function handleRestorePlaylist(name: string, trackIds: number[]) {
    const p = await playlistsStore.create(name);
    if (trackIds.length > 0) {
      await playlistsStore.addTracks(p.id, trackIds);
    }
    await loadCounts();
    return p;
  }

  async function handleMovePlaylistTrack(trackId: number, newPosition: number) {
    if (typeof activeNav === 'number') {
      await playlistsStore.moveTrack(activeNav, trackId, newPosition);
      await loadTracks();
    }
  }

  async function handleRemoveFromPlaylist(trackId: number) {
    if (typeof activeNav === 'number') {
      await playlistsStore.removeTracks(activeNav, [trackId]);
      await loadTracks();
      await loadCounts();
    }
  }

  function handleEditTrack(trackId: number) {
    editingTrackId = trackId;
    isTrackInfoOpen = true;
  }

  async function handleTrackSaved(updated: TrackDetail) {
    await loadTracks();
    await loadCounts();
    if (playerStore.currentTrackId === updated.id) {
      await playerStore.loadTrackDetail(updated.id);
    }
  }

  function handleUpdateFound(info: UpdateInfo) {
    updateInfo = info;
    if (info.available) {
      updateDismissed = false;
    }
  }

  async function handleInstallUpdate() {
    if (isUpdating) return;
    isUpdating = true;
    updateDismissed = false;
    updateProgress = {
      stage: 'downloading',
      downloadedBytes: 0,
      totalBytes: null,
      percent: null,
      message: null,
    };
    try {
      await appInstallUpdate();
    } catch (err) {
      const message =
        err instanceof Error && err.message
          ? err.message
          : 'No se pudo descargar o instalar la actualización.';
      updateProgress = {
        stage: 'error',
        downloadedBytes: 0,
        totalBytes: null,
        percent: null,
        message,
      };
    } finally {
      isUpdating = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeyDown} />

<div class="app-layout">
  {#if activeView === 'showcase'}
    <!-- Vista de Showcase de Componentes con botón para volver a la app -->
    <div class="showcase-view-shell">
      <div class="showcase-nav-bar" data-tauri-drag-region>
        <NeuButton
          variant="accent"
          size="sm"
          onclick={() => handleNavigate('library')}
          ariaLabel="Volver a CX Player"
        >
          <Icon name="arrow-left" size={14} />
          <span>Volver al Reproductor CX</span>
        </NeuButton>
        <span class="showcase-notice" data-tauri-drag-region
          >Showcase de Componentes Neumórficos (WP02)</span
        >
        <WindowControls />
      </div>
      <div class="showcase-content-frame">
        <Showcase />
      </div>
    </div>
  {:else if activeView === 'mini-player'}
    <!-- Vista Mini-Player (320 × 96 px) -->
    <MiniPlayerView
      track={currentPlayingTrack}
      isPlaying={playerStore.isPlaying}
      isLoading={playerStore.isLoading}
      positionMs={playerStore.displayPositionMs}
      onTogglePlay={() => playerStore.toggle()}
      onPrev={() => playerStore.prev()}
      onNext={() => playerStore.next()}
      onClose={() => handleNavigate(viewBeforeMini)}
    />
  {:else if activeView === 'now-playing'}
    <!-- Vista Ahora suena con halo radial MauCX y disco circular -->
    <div class="view-fade-stage">
      <NowPlayingView
        track={currentPlayingTrack}
        isPlaying={playerStore.isPlaying}
        isLoading={playerStore.isLoading}
        positionMs={playerStore.displayPositionMs}
        volume={Math.round(playerStore.volume * 100)}
        repeat={queueStore.repeat}
        shuffle={queueStore.shuffle}
        maucxHalo={settingsStore.maucxHalo}
        visualizerMode={settingsStore.visualizerMode}
        {isQueueOpen}
        onTogglePlay={() => playerStore.toggle()}
        onPrev={() => playerStore.prev()}
        onNext={() => playerStore.next()}
        onSeek={(targetMs) => playerStore.seek(targetMs)}
        onScrub={(active, pos) => playerStore.setScrubbing(active, pos)}
        onVolumeChange={(newVol) => playerStore.setVolume(newVol / 100)}
        onToggleRepeat={() => queueStore.toggleRepeat()}
        onToggleShuffle={() => queueStore.toggleShuffle()}
        onToggleFavorite={handleToggleFavorite}
        onToggleQueue={() => (isQueueOpen = !isQueueOpen)}
        onEditTrack={handleEditTrack}
        onToggleVisualizer={() =>
          void settingsStore.setVisualizerMode(
            settingsStore.visualizerMode === 'bars' ? 'smile_curve' : 'bars',
          )}
        onOpenSettings={() => handleNavigate('settings')}
        onOpenMiniPlayer={() => handleNavigate('mini-player')}
        onClose={() => handleNavigate('library')}
      />
    </div>
  {:else}
    <!-- Layout Principal de CX Player (§4.6) -->
    <div class="app-shell">
      <!-- Barra superior: Logo, historial Atrás/Adelante, buscador inset, switches -->
      <TopBar
        {searchQuery}
        {activeView}
        {canGoBack}
        {canGoForward}
        onGoBack={handleGoBack}
        onGoForward={handleGoForward}
        onSearch={handleSearch}
        onNavigate={handleNavigate}
      />

      <!-- Banner discreto de actualización disponible (solo vista principal, nunca en mini-player) -->
      <UpdateBanner
        {updateInfo}
        progress={updateProgress}
        isInstalling={isUpdating}
        dismissed={updateDismissed}
        onInstall={handleInstallUpdate}
        onDismiss={() => (updateDismissed = true)}
      />

      <!-- Banner discreto de catálogo remoto sincronizable (WP37) -->
      <CatalogBanner />

      <!-- Centro: Sidebar + Contenido activo (Biblioteca o Ajustes) -->
      <div class="app-body">
        <Sidebar
          {activeNav}
          collapsed={sidebarCollapsed}
          onToggleCollapse={toggleSidebarCollapsed}
          playlists={playlistsStore.playlists}
          {favoritesCount}
          totalTracksCount={totalLibraryTracks > 0 ? totalLibraryTracks : totalTracksCount}
          albumsCount={libraryStore.albums.length}
          artistsCount={libraryStore.artists.length}
          foldersCount={libraryStore.folders.length}
          activeDownloadsCount={downloadsStore.activeCount}
          onSelectNav={handleSelectNav}
          onCreatePlaylist={handleCreatePlaylist}
          onCreateSmartPlaylist={(name, rules, folder) =>
            playlistsStore.createSmart(name, rules, folder)}
          onRenamePlaylist={handleRenamePlaylist}
          onDeletePlaylist={handleDeletePlaylist}
          onAddTrackToPlaylist={handleAddToPlaylist}
          onRestorePlaylist={handleRestorePlaylist}
          onImportM3u8={() => playlistsStore.importM3u8()}
          onExportM3u8={(id) => playlistsStore.exportM3u8(id)}
        />

        <main class="app-main-content">
          {#if activeView === 'settings'}
            <SettingsView
              settings={settingsStore.settings}
              roots={libraryStore.roots}
              isScanning={libraryStore.isScanning}
              scanProgress={libraryStore.scanProgress}
              {updateInfo}
              {updateProgress}
              {isUpdating}
              onUpdateSettings={(patch) => settingsStore.update(patch)}
              onAddLocalRoot={handleAddLocalFolder}
              onAddDriveRoot={handleAddDriveFolder}
              onRemoveRoot={handleRemoveRoot}
              onRescanRoot={handleRescanRoot}
              onUpdateFound={handleUpdateFound}
              onInstallUpdate={handleInstallUpdate}
              onClose={() => handleNavigate('library')}
            />
          {:else if activeNav === 'home'}
            <HomeView
              albums={libraryStore.albums}
              artists={libraryStore.artists}
              totalTracksCount={totalLibraryTracks > 0 ? totalLibraryTracks : totalTracksCount}
              onSelectAlbum={(album) => {
                activeNav = 'albums';
                selectedAlbum = album;
                void loadTracks();
              }}
              onPlayAlbum={async (album) => {
                const ids = await tracksQueryIds({ album, offset: 0, limit: 0 });
                if (ids.length > 0) {
                  await playerStore.playTracks(ids, 0);
                }
              }}
              onSelectArtist={(artist) => {
                activeNav = 'artists';
                selectedArtist = artist;
                void loadTracks();
              }}
              onPlayTrackIds={async (ids, startIndex = 0) => {
                if (ids.length > 0) {
                  await playerStore.playTracks(ids, startIndex);
                }
              }}
              onGoToHistory={() => handleSelectNav('history')}
              onGoToDiscover={() => handleSelectNav('discover')}
              onGoToWrapped={() => handleSelectNav('wrapped')}
            />
          {:else if activeNav === 'albums' && selectedAlbum}
            <AlbumDetailView
              albumName={selectedAlbum}
              summary={libraryStore.albums.find((a) => a.album === selectedAlbum) ?? null}
              {tracks}
              currentTrackId={playerStore.currentTrackId}
              isPlaying={playerStore.isPlaying}
              onBack={() => {
                selectedAlbum = null;
                void loadTracks();
              }}
              onSelectArtist={(artist) => {
                resetSelections();
                activeNav = 'artists';
                selectedArtist = artist;
                void loadTracks();
              }}
              onPlayTracks={async (ids, startIndex = 0, shuffle = false) => {
                if (ids.length === 0) return;
                if (shuffle && !queueStore.shuffle) {
                  await queueStore.setShuffle(true);
                }
                await playerStore.playTracks(ids, startIndex);
              }}
              onAddToQueue={async (ids) => {
                if (ids.length > 0) await queueStore.add(ids, 'end');
              }}
              onToggleFavorite={handleToggleFavorite}
              onEditTrack={handleEditTrack}
              onChangeCover={async (album) => {
                await libraryStore.changeAlbumCover(album);
              }}
            />
          {:else if activeNav === 'albums' && !selectedAlbum}
            <AlbumsView
              albums={libraryStore.albums}
              onSelectAlbum={(album) => {
                selectedAlbum = album;
                void loadTracks();
              }}
              onPlayAlbum={async (album) => {
                const ids = await tracksQueryIds({ album, offset: 0, limit: 0 });
                if (ids.length > 0) {
                  await playerStore.playTracks(ids, 0);
                }
              }}
              onChangeCover={async (album) => {
                await libraryStore.changeAlbumCover(album);
              }}
            />
          {:else if activeNav === 'artists' && selectedArtist}
            <ArtistDetailView
              artistName={selectedArtist}
              summary={libraryStore.artists.find(
                (a) => a.artist.toLowerCase() === selectedArtist?.toLowerCase(),
              ) ?? null}
              {tracks}
              albums={libraryStore.albums}
              currentTrackId={playerStore.currentTrackId}
              isPlaying={playerStore.isPlaying}
              onBack={() => {
                selectedArtist = null;
                void loadTracks();
              }}
              onSelectAlbum={(album) => {
                resetSelections();
                activeNav = 'albums';
                selectedAlbum = album;
                void loadTracks();
              }}
              onPlayTracks={async (ids, startIndex = 0, shuffle = false) => {
                if (ids.length === 0) return;
                if (shuffle && !queueStore.shuffle) {
                  await queueStore.setShuffle(true);
                }
                await playerStore.playTracks(ids, startIndex);
              }}
              onToggleFavorite={handleToggleFavorite}
              onChangeCover={async (artist) => {
                await libraryStore.changeArtistCover(artist);
              }}
            />
          {:else if activeNav === 'artists' && !selectedArtist}
            <ArtistsView
              artists={libraryStore.artists}
              onSelectArtist={(artist) => {
                selectedArtist = artist;
                void loadTracks();
              }}
              onPlayArtist={async (artist) => {
                const ids = await tracksQueryIds({ artist, offset: 0, limit: 0 });
                if (ids.length > 0) {
                  await playerStore.playTracks(ids, 0);
                }
              }}
              onChangeCover={async (artist) => {
                await libraryStore.changeArtistCover(artist);
              }}
            />
          {:else if activeNav === 'folders' && !selectedFolder}
            <FoldersView
              folders={libraryStore.folders}
              onSelectFolder={(path, name) => {
                dateFilter = { ...DEFAULT_DATE_FILTER };
                selectedFolder = { path, name };
                applySortForContext(true);
                void loadTracks();
              }}
              onPlayFolder={async (folderPrefix) => {
                const ids = await tracksQueryIds({ folderPrefix, offset: 0, limit: 0 });
                if (ids.length > 0) {
                  await playerStore.playTracks(ids, 0);
                }
              }}
            />
          {:else if activeNav === 'genres' && !selectedGenre}
            <GenresView
              onSelectGenre={(genre) => {
                selectedGenre = genre;
                void loadTracks();
              }}
              onPlayGenre={async (genre) => {
                const ids = await tracksQueryIds({ genre, offset: 0, limit: 0 });
                if (ids.length > 0) {
                  await playerStore.playTracks(ids, 0);
                }
              }}
            />
          {:else if activeNav === 'years' && !selectedYearRange}
            <YearsView
              onSelectRange={(range) => {
                selectedYearRange = range;
                void loadTracks();
              }}
            />
          {:else if activeNav === 'history'}
            <HistoryView />
          {:else if activeNav === 'stats'}
            <StatsView
              onOpenWrapped={() => handleSelectNav('wrapped')}
              onOpenDiscover={() => handleSelectNav('discover')}
            />
          {:else if activeNav === 'discover'}
            <DiscoverView onOpenWrapped={() => handleSelectNav('wrapped')} />
          {:else if activeNav === 'wrapped'}
            <WrappedView onBack={() => handleSelectNav('discover')} />
          {:else if activeNav === 'visualizer'}
            <VisualizerView
              track={currentPlayingTrack}
              isPlaying={playerStore.isPlaying}
              onTogglePlay={() => void playerStore.toggle()}
              onOpenNowPlaying={() => handleNavigate('now-playing')}
            />
          {:else if activeNav === 'explore'}
            <ExploreOnlineView
              onGoToSettings={() => handleNavigate('settings')}
              onGoToDownloads={() => handleSelectNav('downloads')}
            />
          {:else if activeNav === 'downloads'}
            <DownloadsView
              onGoToSettings={() => handleNavigate('settings')}
              onOpenTrack={(trackId) => {
                handleSelectNav('all');
                void playerStore.playTracks([trackId], 0);
              }}
            />
          {:else}
            <div class="library-stage">
              {#if selectedAlbum || selectedArtist || selectedFolder || selectedGenre || selectedYearRange}
                <div class="collection-filter-bar">
                  <NeuButton
                    variant="default"
                    size="sm"
                    onclick={() => {
                      const wasFolder = selectedFolder !== null;
                      resetSelections();
                      if (wasFolder) applySortForContext(false);
                      void loadTracks();
                    }}
                    ariaLabel="Volver a la vista de colección"
                  >
                    <Icon name="arrow-left" size={14} />
                    <span>
                      Volver a {activeNav === 'albums'
                        ? 'Álbumes'
                        : activeNav === 'artists'
                          ? 'Artistas'
                          : activeNav === 'genres'
                            ? 'Géneros'
                            : activeNav === 'years'
                              ? 'Años'
                              : 'Carpetas'}
                    </span>
                  </NeuButton>
                  <span class="collection-filter-tag">
                    Filtrando por: {selectedAlbum ??
                      selectedArtist ??
                      selectedGenre ??
                      selectedYearRange?.label ??
                      selectedFolder?.name}
                  </span>
                </div>
              {/if}
              <div class="library-stage-body">
                <LibraryView
                  title={viewTitle}
                  {tracks}
                  currentTrackId={playerStore.currentTrackId}
                  isPlaying={playerStore.isPlaying}
                  {sortKey}
                  {sortDir}
                  playlists={playlistsStore.playlists}
                  isScanning={libraryStore.isScanning}
                  scanProgress={libraryStore.scanProgress}
                  rootsCount={libraryStore.totalRoots}
                  {failedTrackIds}
                  {offlineNotice}
                  playlistId={typeof activeNav === 'number' ? activeNav : null}
                  showDateTools={true}
                  {dateFilter}
                  onDateFilterChange={(next) => (dateFilter = next)}
                  onSelectTrack={handleSelectTrack}
                  onPlayTrack={handlePlayTrack}
                  onToggleFavorite={handleToggleFavorite}
                  onSort={handleSort}
                  onGoToSettings={() => handleNavigate('settings')}
                  onOpenFiles={handleOpenAudioFiles}
                  onAddLocalFolder={handleAddLocalFolder}
                  onAddDriveFolder={handleAddDriveFolder}
                  onAddToQueue={handleAddToQueue}
                  onAddToPlaylist={handleAddToPlaylist}
                  onBatchAddToPlaylist={handleBatchAddToPlaylist}
                  onRemoveFromPlaylist={handleRemoveFromPlaylist}
                  onMoveTrack={handleMovePlaylistTrack}
                  onEditTrack={handleEditTrack}
                  onBatchSaved={() => {
                    void loadTracks();
                    void loadCounts();
                    void libraryStore.loadCollections();
                  }}
                  {minRating}
                  onMinRatingChange={(value) => (minRating = value)}
                  {missingOnly}
                  onMissingOnlyChange={(value) => (missingOnly = value)}
                  {fuzzyActive}
                  searchTerm={searchQuery}
                  onRatingChanged={() => {
                    if (sortKey === 'rating' || minRating > 0) void loadTracks();
                  }}
                />
              </div>
            </div>
          {/if}
        </main>
      </div>

      <!-- Barra inferior PlayerBar: Portada raised, controles, PlayButton, slider mono -->
      <PlayerBar
        track={currentPlayingTrack}
        isPlaying={playerStore.isPlaying}
        isLoading={playerStore.isLoading}
        positionMs={playerStore.displayPositionMs}
        volume={Math.round(playerStore.volume * 100)}
        repeat={queueStore.repeat}
        shuffle={queueStore.shuffle}
        {isQueueOpen}
        onTogglePlay={() => playerStore.toggle()}
        onPrev={() => playerStore.prev()}
        onNext={() => playerStore.next()}
        onSeek={(targetMs) => playerStore.seek(targetMs)}
        onScrub={(active, pos) => playerStore.setScrubbing(active, pos)}
        onVolumeChange={(newVol) => playerStore.setVolume(newVol / 100)}
        onToggleRepeat={() => queueStore.toggleRepeat()}
        onToggleShuffle={() => queueStore.toggleShuffle()}
        onToggleFavorite={handleToggleFavorite}
        onToggleQueue={() => (isQueueOpen = !isQueueOpen)}
        onOpenNowPlaying={() => handleNavigate('now-playing')}
        onOpenMiniPlayer={() => handleNavigate('mini-player')}
      />
    </div>
  {/if}

  <!-- Drawer lateral de Cola de Reproducción accesible desde PlayerBar y NowPlayingView -->
  <QueueDrawer open={isQueueOpen} {tracks} onClose={() => (isQueueOpen = false)} />

  <!-- Drawer lateral de Edición de Información, Portada y Enlaces (§WP12) -->
  <TrackInfoDrawer
    open={isTrackInfoOpen}
    trackId={editingTrackId}
    onClose={() => {
      isTrackInfoOpen = false;
      editingTrackId = null;
    }}
    onSaved={handleTrackSaved}
  />

  <!-- Paleta de comandos Ctrl+K (§WP21, §WP22) -->
  <CommandPalette
    open={isCommandPaletteOpen}
    {tracks}
    onClose={() => (isCommandPaletteOpen = false)}
    onPlayTrack={handlePlayTrack}
    onNavigate={handleNavigate}
    onAction={handlePaletteAction}
  />
</div>

<style>
  .library-stage {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .library-stage-body {
    flex: 1 1 0%;
    min-height: 0;
    width: 100%;
    position: relative;
    overflow: hidden;
  }

  .collection-filter-bar {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-6);
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
    flex-shrink: 0;
  }

  .collection-filter-tag {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--brand-magenta);
  }

  :global([data-contrast='high']) .collection-filter-bar {
    border-bottom: 1px solid var(--border-contrast);
  }

  .app-layout {
    width: 100vw;
    height: 100vh;
    overflow: hidden;
    background-color: var(--surface);
    color: var(--text-primary);
    font-family: var(--font-sans);
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    position: relative;
  }

  @keyframes app-view-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .view-fade-stage {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    min-height: 0;
    overflow: hidden;
    animation: app-view-fade-in var(--dur-fast) var(--ease-out);
  }

  .app-shell {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    overflow: hidden;
    animation: app-view-fade-in var(--dur-fast) var(--ease-out);
  }

  .app-body {
    display: flex;
    flex: 1;
    min-height: 0;
    width: 100%;
    overflow: hidden;
  }

  .app-main-content {
    flex: 1;
    min-width: 0;
    height: 100%;
    overflow: hidden;
    position: relative;
    background-color: var(--surface);
  }

  /* Showcase frame */
  .showcase-view-shell {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    overflow: hidden;
    animation: app-view-fade-in var(--dur-fast) var(--ease-out);
  }

  @media (prefers-reduced-motion: reduce) {
    .view-fade-stage,
    .app-shell,
    .showcase-view-shell {
      animation: none;
    }
  }

  .showcase-nav-bar {
    height: 48px;
    padding: 0 var(--space-4);
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
    display: flex;
    align-items: center;
    justify-content: space-between;
    box-sizing: border-box;
  }

  .showcase-notice {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
  }

  .showcase-content-frame {
    flex: 1;
    overflow-y: auto;
  }

  :global([data-contrast='high']) .showcase-nav-bar {
    border-bottom: 1px solid var(--border-contrast);
  }

  /* Retro JP: ajustes de shell y cabeceras técnicas */
  :global([data-style='retro-jp']) .collection-filter-bar {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .collection-filter-tag {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.05em;
    text-transform: uppercase;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--brand-magenta);
    border-radius: var(--radius-control);
    padding: 3px 10px;
  }

  :global([data-style='retro-jp']) .showcase-nav-bar {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .showcase-notice {
    font-family: var(--font-mono);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .collection-filter-bar,
  :global([data-style='retro-jp'][data-contrast='high']) .showcase-nav-bar {
    border-bottom: 2px solid var(--border-contrast);
  }

  /* B&W: ajustes de shell wireframe 1px y cabeceras editoriales */
  :global([data-style='bw']) .collection-filter-bar {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .collection-filter-tag {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--surface-contrast);
    border-radius: var(--radius-sm);
    padding: 3px 10px;
  }

  :global([data-style='bw']) .showcase-nav-bar {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .showcase-notice {
    font-family: var(--font-mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-secondary);
  }

  :global([data-style='bw'][data-contrast='high']) .collection-filter-bar,
  :global([data-style='bw'][data-contrast='high']) .showcase-nav-bar {
    border-bottom: 2px solid var(--border-contrast);
  }
</style>
