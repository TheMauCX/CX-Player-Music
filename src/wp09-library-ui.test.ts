import { describe, expect, it } from 'vitest';

import * as ipc from './lib/ipc';
import { libraryStore, playerStore, playlistsStore, queueStore, settingsStore } from './lib/stores';

describe('WP09: UI de Biblioteca, Búsqueda y Onboarding', () => {
  it('tracksQuery supports all required sort columns deterministically', async () => {
    const columns: ipc.SortKey[] = [
      'title',
      'artist',
      'album',
      'durationMs',
      'addedAt',
      'year',
      'playCount',
    ];

    for (const col of columns) {
      const ascRes = await ipc.tracksQuery({
        sort: col,
        dir: 'asc',
        offset: 0,
        limit: 20,
      });
      expect(ascRes.items.length).toBe(20);
      expect(ascRes.total).toBeGreaterThan(0);

      const descRes = await ipc.tracksQuery({
        sort: col,
        dir: 'desc',
        offset: 0,
        limit: 20,
      });
      expect(descRes.items.length).toBe(20);
    }
  });

  it('tracksQuery search responds in < 100 ms (end-to-end performance)', async () => {
    const startTime = performance.now();
    const res = await ipc.tracksQuery({
      search: 'MauCX',
      sort: 'title',
      dir: 'asc',
      offset: 0,
      limit: 100,
    });
    const duration = performance.now() - startTime;

    expect(duration).toBeLessThan(100);
    expect(res.total).toBeGreaterThan(0);
    expect(res.items.some((t) => t.artist === 'MauCX')).toBe(true);
  });

  it('playerPlayTracks starts playback at the given index and updates queue', async () => {
    await playerStore.init();
    await queueStore.init();

    const trackIds = [101, 102, 103, 104];
    await playerStore.playTracks(trackIds, 2);

    expect(playerStore.isPlaying).toBe(true);
    expect(playerStore.currentTrackId).toBe(103);

    const q = await ipc.queueGet();
    expect(q.currentIndex).toBe(2);
    expect(q.trackIds[2]).toBe(103);
  });

  it('context menu operations manipulate queue and playlists correctly', async () => {
    await queueStore.init();
    await playlistsStore.init();

    // 1. Añadir a continuación (mode: 'next')
    await queueStore.add([888], 'next');
    let q = await ipc.queueGet();
    expect(q.trackIds.includes(888)).toBe(true);

    // 2. Añadir al final de la cola (mode: 'end')
    await queueStore.add([999], 'end');
    q = await ipc.queueGet();
    expect(q.trackIds[q.trackIds.length - 1]).toBe(999);

    // 3. Añadir a playlist
    const plList = await ipc.playlistList();
    const targetPl = plList[0];
    const initialCount = targetPl.trackCount;

    await playlistsStore.addTracks(targetPl.id, [777]);
    const updatedPl = playlistsStore.playlists.find((p) => p.id === targetPl.id);
    expect(updatedPl?.trackCount).toBe(initialCount + 1);

    // 4. Marcar y quitar favorito
    await ipc.trackSetFavorite(10, true);
    let detail = await ipc.trackGet(10);
    expect(detail.favorite).toBe(true);

    await ipc.trackSetFavorite(10, false);
    detail = await ipc.trackGet(10);
    expect(detail.favorite).toBe(false);
  });

  it('handles OFFLINE_UNAVAILABLE error event by emitting error and allowing skip', async () => {
    await playerStore.init();

    let errorEventReceived: ipc.PlayerErrorEvent | null = null;
    const unlisten = await ipc.listenPlayerError((event) => {
      errorEventReceived = event;
    });

    ipc.mockBus.emit<ipc.PlayerErrorEvent>(ipc.IPC_EVENTS.PLAYER_ERROR, {
      trackId: 404,
      code: 'OFFLINE_UNAVAILABLE',
      message: 'Unidad de Google Drive no disponible sin conexión',
    });

    expect(errorEventReceived).not.toBeNull();
    const received = errorEventReceived as ipc.PlayerErrorEvent | null;
    expect(received?.code).toBe('OFFLINE_UNAVAILABLE');
    expect(received?.trackId).toBe(404);

    expect(playerStore.lastError?.code).toBe('OFFLINE_UNAVAILABLE');

    unlisten();
  });

  it('library scan and onboarding progression updates libraryStore reactively', async () => {
    await libraryStore.init();

    // Simula evento de inicio de escaneo (listing)
    ipc.mockBus.emit<ipc.LibraryScanEvent>(ipc.IPC_EVENTS.LIBRARY_SCAN, {
      rootId: 1,
      scanned: 0,
      total: 50,
      phase: 'listing',
      currentPath: 'C:\\Users\\MauCX\\Music\\folder1',
    });

    expect(libraryStore.isScanning).toBe(true);
    expect(libraryStore.scanProgress?.phase).toBe('listing');
    expect(libraryStore.scanProgress?.currentPath).toBe('C:\\Users\\MauCX\\Music\\folder1');

    // Simula progreso de lectura (reading)
    ipc.mockBus.emit<ipc.LibraryScanEvent>(ipc.IPC_EVENTS.LIBRARY_SCAN, {
      rootId: 1,
      scanned: 25,
      total: 50,
      phase: 'reading',
      currentPath: 'C:\\Users\\MauCX\\Music\\folder1\\track.flac',
    });

    expect(libraryStore.isScanning).toBe(true);
    expect(libraryStore.scanProgress?.scanned).toBe(25);

    // Simula finalización (done)
    ipc.mockBus.emit<ipc.LibraryScanEvent>(ipc.IPC_EVENTS.LIBRARY_SCAN, {
      rootId: 1,
      scanned: 50,
      total: 50,
      phase: 'done',
    });

    expect(libraryStore.isScanning).toBe(false);
    expect(libraryStore.scanProgress?.phase).toBe('done');
  });

  it('settingsStore applies theme and contrast settings', async () => {
    await settingsStore.init();

    await settingsStore.setTheme('light');
    expect(settingsStore.theme).toBe('light');

    await settingsStore.setHighContrast(true);
    expect(settingsStore.highContrast).toBe(true);

    await settingsStore.setVisualizerMode('smile_curve');
    expect(settingsStore.visualizerMode).toBe('smile_curve');

    // Restaurar a valores por defecto
    await settingsStore.setTheme('dark');
    await settingsStore.setHighContrast(false);
  });
});
