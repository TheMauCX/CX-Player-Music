import { describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

import * as ipc from './lib/ipc';
import { libraryStore, playerStore, playlistsStore, queueStore, settingsStore } from './lib/stores';

declare const process: { cwd: () => string };

function getAllSourceFiles(
  dir: string,
  extensions: string[] = ['.svelte', '.ts', '.css'],
): string[] {
  const results: string[] = [];
  const entries = fs.readdirSync(dir, { withFileTypes: true });

  for (const entry of entries) {
    const fullPath = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...getAllSourceFiles(fullPath, extensions));
    } else if (entry.isFile() && extensions.some((ext) => entry.name.endsWith(ext))) {
      results.push(fullPath);
    }
  }
  return results;
}

const HASH = String.fromCharCode(35);

describe('WP22 QA Integral Fase 2 (v1.0): Contratos IPC, Componentes y Arquitectura', () => {
  const rootDir = process.cwd();
  const srcDir = path.resolve(rootDir, 'src');

  describe('1. Contrato IPC Fase 2: Wrappers y Comandos Tauri 2', () => {
    it('Exporta todos los nuevos wrappers IPC de Fase 2 requeridos por contrato', () => {
      const requiredPhase2Wrappers = [
        'libraryListAlbums',
        'libraryListArtists',
        'libraryListFolders',
        'trackBatchUpdate',
        'trackGetLyrics',
        'trackSaveLyrics',
        'trackGetWaveform',
        'playerSetAbLoop',
        'playerSetSleepTimer',
        'playerListDevices',
        'playerSetDevice',
        'playlistCreateSmart',
        'playlistUpdateSmart',
        'playlistSetFolder',
        'playlistExportM3u8',
        'playlistImportM3u8',
        'backupExportJson',
        'backupImportJson',
        'windowSetMiniMode',
      ] as const;

      for (const wrapperName of requiredPhase2Wrappers) {
        expect(
          typeof (ipc as Record<string, unknown>)[wrapperName],
          `Wrapper IPC Fase 2 "${wrapperName}" debe estar exportado como función en src/lib/ipc/index.ts`,
        ).toBe('function');
      }
    });

    it('Exporta todos los wrappers IPC de Fase 1 requeridos por contrato', () => {
      const requiredPhase1Wrappers = [
        'libraryAddRoot',
        'libraryRemoveRoot',
        'libraryListRoots',
        'libraryRescan',
        'tracksQuery',
        'trackGet',
        'trackUpdate',
        'trackSetCover',
        'trackSetLinks',
        'trackSetFavorite',
        'playerPlayTracks',
        'playerToggle',
        'playerNext',
        'playerPrev',
        'playerStop',
        'playerSeek',
        'playerSetVolume',
        'vizSetEnabled',
        'queueGet',
        'queueAdd',
        'queueRemove',
        'queueMove',
        'queueSetRepeat',
        'queueSetShuffle',
        'playlistList',
        'playlistCreate',
        'playlistRename',
        'playlistDelete',
        'playlistAddTracks',
        'playlistRemoveTracks',
        'playlistMoveTrack',
        'settingsGet',
        'settingsSet',
        'listenPlayerState',
        'listenPlayerPosition',
        'listenPlayerError',
        'listenQueueChanged',
        'listenLibraryScan',
        'listenVizBands',
      ] as const;

      for (const wrapperName of requiredPhase1Wrappers) {
        expect(
          typeof (ipc as Record<string, unknown>)[wrapperName],
          `Wrapper IPC Fase 1 "${wrapperName}" debe estar exportado en src/lib/ipc/index.ts`,
        ).toBe('function');
      }
    });

    it('Ejecución mock de colecciones Fase 2 devuelve estructuras válidas', async () => {
      const albums = await ipc.libraryListAlbums();
      expect(Array.isArray(albums)).toBe(true);
      if (albums.length > 0) {
        const a = albums[0];
        expect(typeof a.album).toBe('string');
        expect(typeof a.trackCount).toBe('number');
        expect(typeof a.durationMs).toBe('number');
      }

      const artists = await ipc.libraryListArtists();
      expect(Array.isArray(artists)).toBe(true);
      if (artists.length > 0) {
        const ar = artists[0];
        expect(typeof ar.artist).toBe('string');
        expect(typeof ar.trackCount).toBe('number');
        expect(typeof ar.albumCount).toBe('number');
      }

      const folders = await ipc.libraryListFolders();
      expect(Array.isArray(folders)).toBe(true);
      if (folders.length > 0) {
        const fo = folders[0];
        expect(typeof fo.path).toBe('string');
        expect(typeof fo.name).toBe('string');
        expect(['local', 'drive']).toContain(fo.rootKind);
      }
    });

    it('Ejecución mock de audio, letras y waveform Fase 2 responde según contrato', async () => {
      const waveform = await ipc.trackGetWaveform(1);
      expect(Array.isArray(waveform)).toBe(true);
      expect(waveform.length).toBeGreaterThan(0);

      const lyrics = await ipc.trackGetLyrics(1);
      expect(lyrics.trackId).toBe(1);
      expect(lyrics.syncedLrc).toBeTruthy();

      const saved = await ipc.trackSaveLyrics(1, '[00:00.00]Test LRC', 'Test LRC');
      expect(saved.syncedLrc).toBe('[00:00.00]Test LRC');

      const abLoop = await ipc.playerSetAbLoop(1000, 5000, true);
      expect(abLoop.active).toBe(true);
      expect(abLoop.startMs).toBe(1000);
      expect(abLoop.endMs).toBe(5000);

      const sleepTimerSec = await ipc.playerSetSleepTimer(15);
      expect(sleepTimerSec).toBe(15 * 60);

      const devices = await ipc.playerListDevices();
      expect(Array.isArray(devices)).toBe(true);
      expect(devices.length).toBeGreaterThan(0);
      expect(devices[0].name).toBeTruthy();
    });

    it('Ejecución mock de Smart Playlists y Backup JSON Fase 2 funciona correctamente', async () => {
      const smart = await ipc.playlistCreateSmart('Rock Clásico', {
        matchAll: true,
        rules: [{ field: 'genre', op: 'contains', value: 'Rock' }],
        limit: 50,
      });
      expect(smart.name).toBe('Rock Clásico');
      expect(smart.rulesJson).toBeTruthy();

      const exportResult = await ipc.backupExportJson('mock_backup.json');
      expect(exportResult).toBe('mock_backup.json');

      const importResult = await ipc.backupImportJson('mock_backup.json');
      expect(importResult.importedPlaylists).toBeGreaterThanOrEqual(1);
      expect(importResult.updatedTracks).toBeGreaterThanOrEqual(1);
    });
  });

  describe('2. Verificación de Componentes de Fase 2', () => {
    const phase2Components = [
      { path: 'src/lib/components/WaveformSeekbar.svelte', name: 'WaveformSeekbar' },
      { path: 'src/lib/components/LyricsPanel.svelte', name: 'LyricsPanel' },
      { path: 'src/lib/components/CommandPalette.svelte', name: 'CommandPalette' },
      { path: 'src/views/AlbumsView.svelte', name: 'AlbumsView' },
      { path: 'src/views/ArtistsView.svelte', name: 'ArtistsView' },
      { path: 'src/views/FoldersView.svelte', name: 'FoldersView' },
      { path: 'src/lib/components/SmartPlaylistModal.svelte', name: 'SmartPlaylistModal' },
      { path: 'src/lib/components/BatchEditModal.svelte', name: 'BatchEditModal' },
    ];

    it('Todos los 8 componentes de Fase 2 existen en el filesystem', () => {
      for (const comp of phase2Components) {
        const fullPath = path.resolve(rootDir, comp.path);
        expect(
          fs.existsSync(fullPath),
          `El archivo del componente ${comp.name} debe existir en ${comp.path}`,
        ).toBe(true);
      }
    });

    it('Todos los componentes de Fase 2 cumplen estrictamente con Svelte 5 runes', () => {
      for (const comp of phase2Components) {
        const fullPath = path.resolve(rootDir, comp.path);
        const content = fs.readFileSync(fullPath, 'utf-8');

        // Svelte 5 runes presentes
        const hasRunes =
          content.includes('$props()') ||
          content.includes('$state(') ||
          content.includes('$derived') ||
          content.includes('$effect(');
        expect(hasRunes, `${comp.name} debe utilizar runes de Svelte 5`).toBe(true);

        // Cero sintaxis legada de Svelte 4
        expect(
          /export\s+let\s+/.test(content),
          `${comp.name} no debe contener sintaxis legada "export let"`,
        ).toBe(false);
        expect(
          /^\s*\$:\s+/m.test(content),
          `${comp.name} no debe contener reactividad legada "$:"`,
        ).toBe(false);
        expect(
          content.includes('createEventDispatcher'),
          `${comp.name} no debe utilizar "createEventDispatcher"`,
        ).toBe(false);
      }
    });

    it('Todos los componentes de Fase 2 cumplen con el contrato de diseño neumórfico y tokens', () => {
      const hexRegex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b', 'g');
      const rgbRegex = /\brgba?\(\s*\d+/gi;

      for (const comp of phase2Components) {
        const fullPath = path.resolve(rootDir, comp.path);
        const content = fs.readFileSync(fullPath, 'utf-8');

        // Cero colores hex o rgb sueltos
        const hexMatches = content.match(hexRegex);
        expect(
          hexMatches,
          `${comp.name} no debe contener colores hexadecimales literales`,
        ).toBeNull();

        const rgbMatches = content.match(rgbRegex);
        expect(
          rgbMatches,
          `${comp.name} no debe contener colores rgb() o rgba() literales`,
        ).toBeNull();

        // Utiliza variables CSS del sistema de tokens
        expect(
          content.includes('var(--surface') || content.includes('var(--text-'),
          `${comp.name} debe consumir tokens CSS de diseño`,
        ).toBe(true);
      }
    });

    it('Todos los componentes interactivos de Fase 2 implementan accesibilidad neumórfica y alto contraste', () => {
      for (const comp of phase2Components) {
        const fullPath = path.resolve(rootDir, comp.path);
        const content = fs.readFileSync(fullPath, 'utf-8');

        // Atributos de accesibilidad o soporte de alto contraste
        const hasA11y =
          content.includes('aria-label') ||
          content.includes('aria-modal') ||
          content.includes('role=') ||
          content.includes(':focus-visible') ||
          content.includes("data-contrast='high'");

        expect(
          hasA11y,
          `${comp.name} debe implementar atributos de accesibilidad ARIA o soporte de contraste`,
        ).toBe(true);
      }
    });
  });

  describe('3. Cumplimiento Arquitectónico Global en todo src/**', () => {
    it('Cero importaciones directas de @tauri-apps/* fuera de src/lib/ipc/', () => {
      const codeFiles = getAllSourceFiles(srcDir, ['.svelte', '.ts']).filter((p) => {
        const norm = p.split(path.sep).join('/');
        return !norm.includes('/src/lib/ipc/') && !norm.endsWith('.test.ts');
      });

      const tauriImportRegex = /from\s+['"]@tauri-apps\/|import\s*\(\s*['"]@tauri-apps\//;
      const violations: string[] = [];

      for (const file of codeFiles) {
        const content = fs.readFileSync(file, 'utf-8');
        if (tauriImportRegex.test(content)) {
          violations.push(path.relative(rootDir, file).split(path.sep).join('/'));
        }
      }

      expect(violations, 'Componentes o stores violando la frontera IPC').toEqual([]);
    });

    it('Cero colores hex literales fuera de src/lib/styles/tokens.css', () => {
      const files = getAllSourceFiles(srcDir).filter((p) => {
        const norm = p.split(path.sep).join('/');
        return !norm.endsWith('tokens.css') && !norm.endsWith('.test.ts');
      });

      const hexRegex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b', 'g');
      const violations: { file: string; matches: string[] }[] = [];

      for (const file of files) {
        const content = fs.readFileSync(file, 'utf-8');
        const matches = content.match(hexRegex);
        if (matches && matches.length > 0) {
          violations.push({
            file: path.relative(rootDir, file).split(path.sep).join('/'),
            matches,
          });
        }
      }

      expect(violations, 'Colores hex literales encontrados fuera de tokens.css').toEqual([]);
    });

    it('Cero colores rgb() o rgba() literales fuera de src/lib/styles/tokens.css', () => {
      const files = getAllSourceFiles(srcDir).filter((p) => {
        const norm = p.split(path.sep).join('/');
        return !norm.endsWith('tokens.css') && !norm.endsWith('.test.ts');
      });

      const rgbRegex = /\brgba?\(\s*\d+/gi;
      const violations: { file: string; matches: string[] }[] = [];

      for (const file of files) {
        const content = fs.readFileSync(file, 'utf-8');
        const matches = content.match(rgbRegex);
        if (matches && matches.length > 0) {
          violations.push({
            file: path.relative(rootDir, file).split(path.sep).join('/'),
            matches,
          });
        }
      }

      expect(violations, 'Colores rgb/rgba literales encontrados fuera de tokens.css').toEqual([]);
    });

    it('Cero sintaxis legada de Svelte 4 en todos los archivos .svelte del proyecto', () => {
      const svelteFiles = getAllSourceFiles(srcDir, ['.svelte']);
      expect(svelteFiles.length).toBeGreaterThanOrEqual(15);

      const legacyViolations: { file: string; reasons: string[] }[] = [];

      for (const file of svelteFiles) {
        const content = fs.readFileSync(file, 'utf-8');
        const reasons: string[] = [];

        if (/export\s+let\s+/.test(content)) {
          reasons.push('Usa "export let" en lugar de $props()');
        }
        if (/^\s*\$:\s+/m.test(content)) {
          reasons.push('Usa "$:" en lugar de $derived o $effect()');
        }
        if (content.includes('createEventDispatcher')) {
          reasons.push('Usa "createEventDispatcher" en lugar de callback props');
        }

        if (reasons.length > 0) {
          legacyViolations.push({
            file: path.relative(rootDir, file).split(path.sep).join('/'),
            reasons,
          });
        }
      }

      expect(legacyViolations, 'Componentes Svelte usando sintaxis legada de Svelte 4').toEqual([]);
    });
  });

  describe('4. Integración de Stores con Funcionalidades Fase 2', () => {
    it('libraryStore gestiona colecciones de Álbumes, Artistas y Carpetas', async () => {
      await libraryStore.init();
      expect(Array.isArray(libraryStore.albums)).toBe(true);
      expect(Array.isArray(libraryStore.artists)).toBe(true);
      expect(Array.isArray(libraryStore.folders)).toBe(true);

      await libraryStore.loadCollections();
      expect(libraryStore.albums.length).toBeGreaterThan(0);
      expect(libraryStore.artists.length).toBeGreaterThan(0);
      expect(libraryStore.folders.length).toBeGreaterThan(0);
    });

    it('playlistsStore soporta Smart Playlists, carpetas y exportación M3U8', async () => {
      await playlistsStore.init();
      const smart = await playlistsStore.createSmart('Favoritos Rock', {
        matchAll: true,
        rules: [{ field: 'genre', op: 'contains', value: 'Rock' }],
      });
      expect(smart.id).toBeGreaterThan(0);
      expect(smart.rulesJson).toBeTruthy();

      const inFolder = await playlistsStore.setFolder(smart.id, 'Mis Listas');
      expect(inFolder.folderName).toBe('Mis Listas');

      const exported = await playlistsStore.exportM3u8(smart.id, 'mock_list.m3u8');
      expect(exported).toBe('mock_list.m3u8');
    });

    it('playerStore soporta bucle A-B, sleep timer y selección de dispositivos de salida', async () => {
      await playerStore.init();

      // Bucle A-B
      await playerStore.setAbLoop(2000, 8000);
      expect(playerStore.abLoop.active).toBe(true);
      expect(playerStore.abLoop.startMs).toBe(2000);
      expect(playerStore.abLoop.endMs).toBe(8000);

      await playerStore.clearAbLoop();
      expect(playerStore.abLoop.active).toBe(false);

      // Sleep Timer
      await playerStore.setSleepTimer(20);
      expect(playerStore.sleepTimerRemainingSec).toBe(20 * 60);

      await playerStore.setSleepTimer(null);
      expect(playerStore.sleepTimerRemainingSec).toBeNull();

      // Dispositivos
      await playerStore.loadDevices();
      expect(playerStore.audioDevices.length).toBeGreaterThan(0);
    });

    it('settingsStore soporta escala de UI, mini-player always-on-top y backup JSON', async () => {
      await settingsStore.init();

      await settingsStore.setUiScale(1.1);
      expect(settingsStore.uiScale).toBe(1.1);

      await settingsStore.setMiniPlayerAlwaysOnTop(true);
      expect(settingsStore.miniPlayerAlwaysOnTop).toBe(true);

      const exportedPath = await settingsStore.exportBackup('test_bk.json');
      expect(exportedPath).toBe('test_bk.json');

      const restored = await settingsStore.importBackup('test_bk.json');
      expect(restored).not.toBeNull();
      expect(restored?.importedPlaylists).toBeGreaterThanOrEqual(1);
    });

    it('queueStore sincroniza orden y modos repeat / shuffle reactivamente', async () => {
      await queueStore.init();
      await queueStore.setRepeat('all');
      expect(queueStore.repeat).toBe('all');
      await queueStore.setShuffle(true);
      expect(queueStore.shuffle).toBe(true);
    });
  });
});
