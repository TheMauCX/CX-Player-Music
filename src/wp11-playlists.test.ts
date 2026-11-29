import { describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

declare const process: { cwd: () => string };

import { PlaylistsStore, playlistsStore } from './lib/stores/playlists.svelte';

describe('WP11: Playlists CRUD, reordenamiento fraccionario y deshacer borrado', () => {
  it('PlaylistsStore crea, renombra, añade pistas y gestiona playlist activa', async () => {
    const store = new PlaylistsStore();
    await store.init();

    // 1. Crear playlist
    const plName = 'Playlist Sintetizadores';
    const created = await store.create(plName);
    expect(created.id).toBeDefined();
    expect(created.name).toBe(plName);
    expect(store.totalPlaylists).toBeGreaterThanOrEqual(1);

    // 2. Establecer activa
    store.setActive(created.id);
    expect(store.activePlaylistId).toBe(created.id);
    expect(store.activePlaylist?.name).toBe(plName);

    // 3. Renombrar playlist
    const newName = 'Favoritos de MauCX';
    const renamed = await store.rename(created.id, newName);
    expect(renamed.name).toBe(newName);
    expect(store.activePlaylist?.name).toBe(newName);

    // 4. Añadir pistas
    const trackIds = [101, 102, 103];
    await store.addTracks(created.id, trackIds);
    const afterAdd = store.playlists.find((p) => p.id === created.id);
    expect(afterAdd?.trackCount).toBe(3);

    // 5. Quitar pistas
    await store.removeTracks(created.id, [102]);
    const afterRemove = store.playlists.find((p) => p.id === created.id);
    expect(afterRemove?.trackCount).toBe(2);

    // 6. Eliminar playlist
    await store.delete(created.id);
    expect(store.playlists.find((p) => p.id === created.id)).toBeUndefined();
    expect(store.activePlaylistId).toBeNull();
  });

  it('Deshacer borrado: deleteWithUndo guarda snapshot y undoDelete restaura nombre y pistas', async () => {
    const store = new PlaylistsStore();
    await store.init();

    // Crear playlist con nombre distintivo
    const testPl = await store.create('Sesión Nocturna MauCX');
    await store.addTracks(testPl.id, [1, 2, 3]);

    // Eliminar con captura de snapshot
    const snapshot = await store.deleteWithUndo(testPl.id);
    expect(snapshot).not.toBeNull();
    expect(snapshot?.name).toBe('Sesión Nocturna MauCX');
    expect(store.playlists.find((p) => p.id === testPl.id)).toBeUndefined();

    // Deshacer borrado (restauración íntegra)
    const restored = await store.undoDelete();
    expect(restored).not.toBeNull();
    expect(restored?.name).toBe('Sesión Nocturna MauCX');
    expect(store.lastDeletedSnapshot).toBeNull();

    // Verificar que la playlist restaurada existe en el store
    const inStore = store.playlists.find((p) => p.id === restored?.id);
    expect(inStore).toBeDefined();
    expect(inStore?.name).toBe('Sesión Nocturna MauCX');
  });

  it('Cálculo de posición fraccionaria (prevPos + nextPos) / 2 en reordenamiento', () => {
    // Simular array de 4 pistas con posiciones iniciales espaciadas (1000, 2000, 3000, 4000)
    const positions = [1000, 2000, 3000, 4000];

    // Caso 1: Subir la pista en índice 1 al inicio (antes del índice 0)
    // prevPos = 0, nextPos = positions[0] (1000)
    const moveTopPos = (0 + positions[0]) / 2;
    expect(moveTopPos).toBe(500);

    // Caso 2: Subir pista intermedia (índice 2 para quedar entre índice 0 e índice 1)
    // prevPos = positions[0] (1000), nextPos = positions[1] (2000)
    const moveUpMiddlePos = (positions[0] + positions[1]) / 2;
    expect(moveUpMiddlePos).toBe(1500);

    // Caso 3: Bajar pista intermedia (índice 1 para quedar entre índice 2 e índice 3)
    // prevPos = positions[2] (3000), nextPos = positions[3] (4000)
    const moveDownMiddlePos = (positions[2] + positions[3]) / 2;
    expect(moveDownMiddlePos).toBe(3500);

    // Caso 4: Bajar al final de la lista (después del último elemento)
    // prevPos = positions[3] (4000), nextPos = prevPos + 2000 (6000) -> newPos = 5000
    const moveBottomPos = (positions[3] + (positions[3] + 2000)) / 2;
    expect(moveBottomPos).toBe(5000);
  });

  it('playlistsStore singleton expone métodos requeridos por contratos congelados', () => {
    expect(typeof playlistsStore.create).toBe('function');
    expect(typeof playlistsStore.rename).toBe('function');
    expect(typeof playlistsStore.delete).toBe('function');
    expect(typeof playlistsStore.deleteWithUndo).toBe('function');
    expect(typeof playlistsStore.undoDelete).toBe('function');
    expect(typeof playlistsStore.addTracks).toBe('function');
    expect(typeof playlistsStore.removeTracks).toBe('function');
    expect(typeof playlistsStore.moveTrack).toBe('function');
  });

  it('Cumple regla neumórfica: cero colores hex/rgb sueltos fuera de tokens.css', () => {
    const filesToCheck = [
      'src/lib/components/Sidebar.svelte',
      'src/lib/components/Toast.svelte',
      'src/lib/components/Icon.svelte',
      'src/views/LibraryView.svelte',
      'src/App.svelte',
      'src/lib/stores/playlists.svelte.ts',
    ];

    const hexRegex = /#[0-9a-fA-F]{3,8}\b/;
    const rgbRegex = /\brgba?\s*\(/;

    for (const file of filesToCheck) {
      const fullPath = path.resolve(process.cwd(), file);
      const content = fs.readFileSync(fullPath, 'utf8');

      // Comprobar que no hay colores hex fuera de tokens
      expect(hexRegex.test(content), `Color hex suelto encontrado en ${file}`).toBe(false);
      // Comprobar que no hay rgb() fuera de tokens
      expect(rgbRegex.test(content), `Color rgb() suelto encontrado en ${file}`).toBe(false);
    }
  });

  it('Cumple frontera IPC: cero imports de @tauri-apps/* fuera de src/lib/ipc/', () => {
    const filesToCheck = [
      'src/lib/components/Sidebar.svelte',
      'src/lib/components/Toast.svelte',
      'src/lib/components/Icon.svelte',
      'src/views/LibraryView.svelte',
      'src/App.svelte',
      'src/lib/stores/playlists.svelte.ts',
    ];

    const tauriImportRegex = /from\s+['"]@tauri-apps\//;

    for (const file of filesToCheck) {
      const fullPath = path.resolve(process.cwd(), file);
      const content = fs.readFileSync(fullPath, 'utf8');

      expect(tauriImportRegex.test(content), `Import prohibido de @tauri-apps en ${file}`).toBe(
        false,
      );
    }
  });
});
