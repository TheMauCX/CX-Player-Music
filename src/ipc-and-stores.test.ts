import { describe, expect, it } from 'vitest';

import * as ipc from './lib/ipc';
import { libraryStore, playerStore, playlistsStore, queueStore, settingsStore } from './lib/stores';

describe('IPC Client & Wrappers (Mock Environment)', () => {
  it('detects browser / non-Tauri environment correctly', () => {
    expect(ipc.isTauri()).toBe(false);
  });

  it('tracksQuery returns paginated mock tracks', async () => {
    const res = await ipc.tracksQuery({ offset: 0, limit: 10 });
    expect(res.total).toBeGreaterThan(0);
    expect(res.items.length).toBe(10);
    expect(res.items[0]).toHaveProperty('title');
    expect(res.items[0]).toHaveProperty('id');
  });

  it('trackGet and trackUpdate return detailed track data', async () => {
    const detail = await ipc.trackGet(1);
    expect(detail.id).toBe(1);
    expect(detail.codec).toBe('mp3');

    const updated = await ipc.trackUpdate(1, { title: 'Updated Title' });
    expect(updated.title).toBe('Updated Title');
  });

  it('trackSetFavorite toggles track favorite state', async () => {
    await ipc.trackSetFavorite(1, true);
    const detail = await ipc.trackGet(1);
    expect(detail.favorite).toBe(true);
  });

  it('library roots management works in mock mode', async () => {
    const initialRoots = await ipc.libraryListRoots();
    expect(initialRoots.length).toBeGreaterThan(0);

    const added = await ipc.libraryAddRoot('D:\\Music\\Test', 'local');
    expect(added.path).toBe('D:\\Music\\Test');
    expect(added.kind).toBe('local');

    const rootsAfterAdd = await ipc.libraryListRoots();
    expect(rootsAfterAdd.some((r) => r.id === added.id)).toBe(true);

    await ipc.libraryRemoveRoot(added.id);
    const rootsAfterRemove = await ipc.libraryListRoots();
    expect(rootsAfterRemove.some((r) => r.id === added.id)).toBe(false);
  });

  it('pickFolderDialog returns a valid default folder in mock mode', async () => {
    const folder = await ipc.pickFolderDialog();
    expect(folder).toBeTruthy();
    expect(typeof folder).toBe('string');
  });

  it('queue operations manipulate queue state in mock mode', async () => {
    const q0 = await ipc.queueGet();
    expect(Array.isArray(q0.trackIds)).toBe(true);

    const q1 = await ipc.queueAdd([999, 1000], 'end');
    expect(q1.trackIds.includes(999)).toBe(true);
    expect(q1.trackIds.includes(1000)).toBe(true);

    const q2 = await ipc.queueSetRepeat('all');
    expect(q2.repeat).toBe('all');

    const q3 = await ipc.queueSetShuffle(true);
    expect(q3.shuffle).toBe(true);
  });

  it('playlists management supports CRUD in mock mode', async () => {
    const list = await ipc.playlistList();
    expect(list.length).toBeGreaterThan(0);

    const created = await ipc.playlistCreate('Mi Nueva Playlist');
    expect(created.name).toBe('Mi Nueva Playlist');

    const renamed = await ipc.playlistRename(created.id, 'Nombre Renombrado');
    expect(renamed.name).toBe('Nombre Renombrado');

    await ipc.playlistAddTracks(created.id, [1, 2, 3]);
    await ipc.playlistRemoveTracks(created.id, [1]);

    await ipc.playlistDelete(created.id);
    const afterDelete = await ipc.playlistList();
    expect(afterDelete.some((p) => p.id === created.id)).toBe(false);
  });

  it('settings management retrieves and updates settings in mock mode', async () => {
    const s0 = await ipc.settingsGet();
    expect(s0.theme).toBeDefined();
    expect(s0.uiStyle).toBe('neumorphic');

    const s1 = await ipc.settingsSet({
      ...s0,
      uiStyle: 'retro-jp',
      theme: 'light',
      highContrast: true,
    });
    expect(s1.uiStyle).toBe('retro-jp');
    expect(s1.theme).toBe('light');
    expect(s1.highContrast).toBe(true);

    const s2 = await ipc.settingsSet({
      ...s1,
      uiStyle: 'bw',
      theme: 'dark',
    });
    expect(s2.uiStyle).toBe('bw');
    expect(s2.theme).toBe('dark');

    // Restaurar estilo por defecto para no afectar tests posteriores
    await ipc.settingsSet({ ...ipc.DEFAULT_SETTINGS });
  });

  it('mockBus allows subscribing and unsubscribing cleanly', () => {
    let received = 0;
    const unlisten = ipc.mockBus.on<number>('test://event', (val) => {
      received += val;
    });

    ipc.mockBus.emit('test://event', 5);
    expect(received).toBe(5);

    unlisten();
    ipc.mockBus.emit('test://event', 10);
    expect(received).toBe(5);
  });
});

describe('Svelte 5 Reactive Stores', () => {
  it('PlayerStore handles state transitions and volume changes', async () => {
    await playerStore.init();

    await playerStore.setVolume(0.75);
    expect(playerStore.volume).toBe(0.75);

    await playerStore.seek(30000);
    expect(playerStore.positionMs).toBe(30000);

    await playerStore.playTracks([1, 2, 3], 0);
    expect(playerStore.isPlaying).toBe(true);
    expect(playerStore.status).toBe('playing');

    await playerStore.toggle();
    expect(playerStore.isPaused).toBe(true);

    await playerStore.stop();
    expect(playerStore.isStopped).toBe(true);
    expect(playerStore.positionMs).toBe(0);

    playerStore.destroy();
  });

  it('QueueStore reflects mutations, repeat cycling, and shuffle', async () => {
    await queueStore.init();

    await queueStore.setRepeat('off');
    expect(queueStore.repeat).toBe('off');

    await queueStore.toggleRepeat();
    expect(queueStore.repeat).toBe('all');

    await queueStore.toggleRepeat();
    expect(queueStore.repeat).toBe('one');

    await queueStore.toggleRepeat();
    expect(queueStore.repeat).toBe('off');

    await queueStore.add([42], 'end');
    expect(queueStore.trackIds.includes(42)).toBe(true);

    queueStore.destroy();
  });

  it('LibraryStore loads roots and handles scan progress events', async () => {
    await libraryStore.init();
    expect(libraryStore.totalRoots).toBeGreaterThan(0);

    await libraryStore.rescan();
    expect(libraryStore.scanProgress).not.toBeNull();
    expect(libraryStore.scanProgress?.phase).toBe('done');
    expect(libraryStore.isScanning).toBe(false);

    libraryStore.destroy();
  });

  it('PlaylistsStore manages playlists collection and active selection', async () => {
    await playlistsStore.init();
    const count = playlistsStore.totalPlaylists;
    expect(count).toBeGreaterThan(0);

    const created = await playlistsStore.create('Test Runes Playlist');
    expect(playlistsStore.totalPlaylists).toBe(count + 1);

    playlistsStore.setActive(created.id);
    expect(playlistsStore.activePlaylistId).toBe(created.id);
    expect(playlistsStore.activePlaylist?.name).toBe('Test Runes Playlist');

    await playlistsStore.rename(created.id, 'Test Renamed');
    expect(playlistsStore.activePlaylist?.name).toBe('Test Renamed');

    await playlistsStore.delete(created.id);
    expect(playlistsStore.activePlaylistId).toBeNull();
  });

  it('SettingsStore updates settings, uiStyle and theme attribute', async () => {
    await settingsStore.init();

    await settingsStore.setUiStyle('neumorphic');
    expect(settingsStore.uiStyle).toBe('neumorphic');

    await settingsStore.toggleUiStyle();
    expect(settingsStore.uiStyle).toBe('retro-jp');

    await settingsStore.toggleUiStyle();
    expect(settingsStore.uiStyle).toBe('bw');

    await settingsStore.setTheme('dark');
    expect(settingsStore.theme).toBe('dark');
    expect(settingsStore.uiStyle).toBe('bw');

    await settingsStore.toggleTheme();
    expect(settingsStore.theme).toBe('light');
    expect(settingsStore.uiStyle).toBe('bw');

    await settingsStore.toggleUiStyle();
    expect(settingsStore.uiStyle).toBe('neumorphic');
    expect(settingsStore.theme).toBe('light');

    await settingsStore.setHighContrast(true);
    expect(settingsStore.highContrast).toBe(true);

    await settingsStore.setVisualizerMode('smile_curve');
    expect(settingsStore.visualizerMode).toBe('smile_curve');
  });
});
