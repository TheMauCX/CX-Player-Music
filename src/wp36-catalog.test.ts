import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

import {
  catalogCheck,
  catalogSync,
  DEFAULT_CATALOG_URL,
  DEFAULT_SETTINGS,
  IPC_EVENTS,
  mockBus,
  onCatalogSync,
  resetMockCatalog,
  setMockCatalogCheckResult,
  setMockCatalogErrors,
  settingsGet,
  settingsSet,
  type CatalogCheckResult,
  type CatalogSyncProgressEvent,
} from './lib/ipc';
import { LibraryStore, libraryStore } from './lib/stores/library.svelte';
import { SettingsStore, settingsStore } from './lib/stores/settings.svelte';

declare const process: { cwd: () => string };

const HASH = String.fromCharCode(35);

function readWorkspaceFile(relPath: string): string {
  return fs.readFileSync(path.resolve(process.cwd(), relPath), 'utf-8');
}

function resetLibraryCatalogFields(store: LibraryStore): void {
  store.destroy();
  store.catalogStatus = null;
  store.catalogSyncState = 'idle';
  store.catalogProgress = null;
  store.catalogError = null;
  store.catalogBannerDismissed = false;
}

describe('WP36 / WP37: Catálogo remoto sincronizable (IPC, Stores, UI y estática)', () => {
  beforeEach(async () => {
    resetMockCatalog();
    await settingsSet({ ...DEFAULT_SETTINGS });
    await settingsStore.load();
    resetLibraryCatalogFields(libraryStore);
  });

  afterEach(async () => {
    vi.restoreAllMocks();
    resetMockCatalog();
    await settingsSet({ ...DEFAULT_SETTINGS });
    await settingsStore.load();
    resetLibraryCatalogFields(libraryStore);
  });

  describe('1. Contratos y mocks IPC en modo navegador/test', () => {
    it('Expone DEFAULT_CATALOG_URL oficial y evento IPC_EVENTS.CATALOG_SYNC', () => {
      expect(DEFAULT_CATALOG_URL).toBe(
        'https://github.com/TheMauCX/CX-Music-Catalog/releases/latest/download/catalog.json',
      );
      expect(IPC_EVENTS.CATALOG_SYNC).toBe('catalog://sync');
    });

    it('catalogCheck devuelve estado al día por defecto y permite configurar mocks pendientes', async () => {
      const initial = await catalogCheck();
      expect(initial.upToDate).toBe(true);
      expect(initial.newOrUpdatedTracks).toBe(0);
      expect(initial.pendingKeys).toEqual([]);

      const pending: CatalogCheckResult = {
        manifestName: "CX's Originals — MauCX",
        updatedAt: 1733001234,
        totalTracks: 14,
        newOrUpdatedTracks: 2,
        pendingBytes: 8_400_000,
        pendingKeys: ['Originals/Starlight.m4a', 'Originals/Dualidad.m4a'],
        upToDate: false,
      };
      setMockCatalogCheckResult(pending);

      const checked = await catalogCheck();
      expect(checked).toEqual(pending);
    });

    it('catalogSync emite progreso realista por catalog://sync, actualiza estado a upToDate y onCatalogSync permite desuscribirse', async () => {
      setMockCatalogCheckResult({
        manifestName: "CX's Originals — MauCX",
        updatedAt: 1733005000,
        totalTracks: 10,
        newOrUpdatedTracks: 2,
        pendingBytes: 6_000_000,
        pendingKeys: ['Originals/TrackA.m4a', 'Originals/TrackB.m4a'],
        upToDate: false,
      });

      const events: CatalogSyncProgressEvent[] = [];
      const unlisten = await onCatalogSync((ev) => {
        events.push(ev);
      });

      await catalogSync({ urlOverride: DEFAULT_CATALOG_URL });

      expect(events.length).toBeGreaterThanOrEqual(4);
      expect(events[0]?.phase).toBe('checking');
      expect(
        events.some((e) => e.phase === 'downloading' && e.currentFile === 'Originals/TrackA.m4a'),
      ).toBe(true);
      expect(
        events.some((e) => e.phase === 'downloading' && e.currentFile === 'Originals/TrackB.m4a'),
      ).toBe(true);
      expect(events.some((e) => e.phase === 'applying')).toBe(true);
      const last = events[events.length - 1];
      expect(last?.phase).toBe('done');
      expect(last?.addedTracks).toBe(2);

      const afterCheck = await catalogCheck();
      expect(afterCheck.upToDate).toBe(true);
      expect(afterCheck.newOrUpdatedTracks).toBe(0);

      const countBeforeUnlisten = events.length;
      unlisten();
      mockBus.emit<CatalogSyncProgressEvent>(IPC_EVENTS.CATALOG_SYNC, {
        phase: 'error',
        doneFiles: 0,
        totalFiles: 0,
        downloadedBytes: 0,
        totalBytes: 0,
        currentFile: null,
        addedTracks: 0,
        message: 'Ignorado tras unlisten',
      });
      expect(events.length).toBe(countBeforeUnlisten);
    });

    it('catalogCheck y catalogSync propagan errores simulados', async () => {
      setMockCatalogErrors({
        checkError: 'Sin conexión a internet',
        syncError: 'Fallo de descarga SHA-256',
      });

      await expect(catalogCheck()).rejects.toThrow('Sin conexión a internet');

      const seen: CatalogSyncProgressEvent[] = [];
      const unlisten = await onCatalogSync((ev) => seen.push(ev));
      await expect(catalogSync()).rejects.toThrow('Fallo de descarga SHA-256');
      unlisten();

      expect(
        seen.some((e) => e.phase === 'error' && e.message === 'Fallo de descarga SHA-256'),
      ).toBe(true);
    });
  });

  describe('2. Defaults y persistencia de settingsStore', () => {
    it('Incluye defaults catalogUrl=null, catalogAutoSync=true y catalogDestDir=null', () => {
      expect(DEFAULT_SETTINGS.catalogUrl).toBeNull();
      expect(DEFAULT_SETTINGS.catalogAutoSync).toBe(true);
      expect(DEFAULT_SETTINGS.catalogDestDir).toBeNull();

      expect(settingsStore.current.catalogUrl).toBeNull();
      expect(settingsStore.current.catalogAutoSync).toBe(true);
      expect(settingsStore.current.catalogDestDir).toBeNull();
    });

    it('Actualiza y persiste catalogUrl, catalogAutoSync y catalogDestDir vía update()', async () => {
      await settingsStore.setCatalogAutoSync(false);
      await settingsStore.setCatalogUrl('  https://example.com/custom-catalog.json  ');
      await settingsStore.setCatalogDestDir('  D:\\Music\\Catalogo  ');

      expect(settingsStore.catalogAutoSync).toBe(false);
      expect(settingsStore.catalogUrl).toBe('https://example.com/custom-catalog.json');
      expect(settingsStore.catalogDestDir).toBe('D:\\Music\\Catalogo');

      const persisted = await settingsGet();
      expect(persisted.catalogAutoSync).toBe(false);
      expect(persisted.catalogUrl).toBe('https://example.com/custom-catalog.json');
      expect(persisted.catalogDestDir).toBe('D:\\Music\\Catalogo');

      const fresh = new SettingsStore();
      await fresh.load();
      expect(fresh.catalogAutoSync).toBe(false);
      expect(fresh.catalogUrl).toBe('https://example.com/custom-catalog.json');
      expect(fresh.catalogDestDir).toBe('D:\\Music\\Catalogo');

      // Cadena vacía o espacios restablece a null
      await settingsStore.setCatalogUrl('   ');
      await settingsStore.setCatalogDestDir('');
      expect(settingsStore.catalogUrl).toBeNull();
      expect(settingsStore.catalogDestDir).toBeNull();
    });
  });

  describe('3. Flujo de libraryStore (auto-sync, silent offline, errores manuales, dismiss)', () => {
    it('checkCatalog silencioso offline no ensucia catalogError ni catalogSyncState', async () => {
      await libraryStore.init();
      setMockCatalogErrors({ checkError: 'Network unreachable' });

      const result = await libraryStore.checkCatalog(null, { silent: true });
      expect(result).toBeNull();
      expect(libraryStore.catalogError).toBeNull();
      expect(libraryStore.catalogSyncState).toBe('idle');
    });

    it('checkCatalog manual ante error deja catalogSyncState="error" y mensaje en catalogError', async () => {
      await libraryStore.init();
      setMockCatalogErrors({ checkError: 'HTTP 503 Service Unavailable' });

      const result = await libraryStore.checkCatalog();
      expect(result).toBeNull();
      expect(libraryStore.catalogSyncState).toBe('error');
      expect(libraryStore.catalogError).toBe('HTTP 503 Service Unavailable');
    });

    it('syncCatalog refresca loadRoots() y refresh() al completar y actualiza catalogStatus', async () => {
      await libraryStore.init();
      setMockCatalogCheckResult({
        manifestName: "CX's Originals — MauCX",
        updatedAt: 1733010000,
        totalTracks: 15,
        newOrUpdatedTracks: 3,
        pendingBytes: 12_000_000,
        pendingKeys: ['Originals/One.m4a', 'Originals/Two.m4a', 'Originals/Three.m4a'],
        upToDate: false,
      });

      const loadRootsSpy = vi.spyOn(libraryStore, 'loadRoots');
      const refreshSpy = vi.spyOn(libraryStore, 'refresh');

      const check = await libraryStore.checkCatalog(null, { silent: true });
      expect(check?.newOrUpdatedTracks).toBe(3);
      expect(libraryStore.catalogBannerDismissed).toBe(false);

      await libraryStore.syncCatalog();

      expect(libraryStore.catalogSyncState).toBe('done');
      expect(libraryStore.catalogError).toBeNull();
      expect(libraryStore.catalogProgress?.phase).toBe('done');
      expect(libraryStore.catalogProgress?.addedTracks).toBe(3);
      expect(libraryStore.catalogStatus?.upToDate).toBe(true);
      expect(libraryStore.catalogStatus?.newOrUpdatedTracks).toBe(0);
      expect(loadRootsSpy).toHaveBeenCalledTimes(1);
      expect(refreshSpy).toHaveBeenCalledTimes(1);
    });

    it('Evita ejecuciones reentrantes de syncCatalog cuando ya hay una sincronización en curso', async () => {
      const store = new LibraryStore();
      await store.init();

      let resolveSync!: () => void;
      const pendingPromise = new Promise<void>((resolve) => {
        resolveSync = resolve;
      });
      const ipcMod = await import('./lib/ipc');
      const spy = vi.spyOn(ipcMod, 'catalogSync').mockReturnValue(pendingPromise);

      const p1 = store.syncCatalog();
      const p2 = store.syncCatalog();

      expect(store.catalogSyncState).toBe('syncing');
      resolveSync();
      await Promise.all([p1, p2]);

      expect(spy).toHaveBeenCalledTimes(1);
      store.destroy();
    });

    it('Error manual en syncCatalog expone catalogError y permite reintentar o hacer dismissCatalogBanner', async () => {
      await libraryStore.init();
      setMockCatalogErrors({ syncError: 'Disco lleno al escribir pista' });

      await libraryStore.syncCatalog();
      expect(libraryStore.catalogSyncState).toBe('error');
      expect(libraryStore.catalogError).toBe('Disco lleno al escribir pista');
      expect(libraryStore.catalogProgress?.phase).toBe('error');

      libraryStore.dismissCatalogBanner();
      expect(libraryStore.catalogBannerDismissed).toBe(true);

      // Reintento limpio tras resolver fallo
      setMockCatalogErrors({ syncError: null });
      await libraryStore.syncCatalog();
      expect(libraryStore.catalogSyncState).toBe('done');
      expect(libraryStore.catalogError).toBeNull();
      expect(libraryStore.catalogBannerDismissed).toBe(false);
    });

    it('destroy() desuscribe limpiamente el listener de catalog://sync', async () => {
      const store = new LibraryStore();
      await store.init();
      store.destroy();

      mockBus.emit<CatalogSyncProgressEvent>(IPC_EVENTS.CATALOG_SYNC, {
        phase: 'downloading',
        doneFiles: 1,
        totalFiles: 2,
        downloadedBytes: 1000,
        totalBytes: 2000,
        currentFile: 'Originals/AfterDestroy.m4a',
        addedTracks: 0,
        message: null,
      });

      expect(store.catalogProgress).toBeNull();
      expect(store.catalogSyncState).toBe('idle');
    });
  });

  describe('4. Reglas estáticas, tokens multi-tema, runes Svelte 5 y frontera IPC', () => {
    const catalogBannerSrc = readWorkspaceFile('src/lib/components/CatalogBanner.svelte');
    const settingsViewSrc = readWorkspaceFile('src/views/SettingsView.svelte');
    const appSrc = readWorkspaceFile('src/App.svelte');

    it('CatalogBanner.svelte tiene cero literales hex/rgb/rgba/hsl y cero "//"', () => {
      const hexRegex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b', 'g');
      const rgbRegex = /\brgba?\(\s*\d+/gi;
      const hslRegex = /\bhsla?\(\s*\d+/gi;

      expect(catalogBannerSrc.match(hexRegex)).toBeNull();
      expect(catalogBannerSrc.match(rgbRegex)).toBeNull();
      expect(catalogBannerSrc.match(hslRegex)).toBeNull();
      expect(catalogBannerSrc).not.toContain('//');
    });

    it('CatalogBanner.svelte soporta los 3 temas, usa tokens y runes Svelte 5 sin animar box-shadow ni importar @tauri-apps', () => {
      const transitionBoxShadowRegex = /transition(?:-property)?\s*:[^;{}]*box-shadow[^;{}]*/gi;
      const transitionAllRegex = /transition\s*:\s*all\b/gi;
      const keyframesRegex = /@keyframes\s+[^{]+\{[\s\S]*?\}\s*\}/gi;

      expect(catalogBannerSrc).toMatch(/:global\(\[data-style=['"]retro-jp['"]\]\)/);
      expect(catalogBannerSrc).toMatch(/:global\(\[data-style=['"]bw['"]\]\)/);
      expect(catalogBannerSrc).toMatch(/:global\(\[data-contrast=['"]high['"]\]\)/);
      expect(catalogBannerSrc).toContain('Sincronizar');
      expect(catalogBannerSrc).toContain('Ocultar');
      expect(catalogBannerSrc).toContain('Reintentar');

      for (const [relPath, content] of [
        ['src/lib/components/CatalogBanner.svelte', catalogBannerSrc],
        ['src/views/SettingsView.svelte', settingsViewSrc],
        ['src/App.svelte', appSrc],
      ] as const) {
        expect(
          content.match(transitionBoxShadowRegex),
          `${relPath} sin transition box-shadow`,
        ).toBeNull();
        expect(content.match(transitionAllRegex), `${relPath} sin transition: all`).toBeNull();
        for (const match of content.matchAll(keyframesRegex)) {
          expect(/box-shadow/i.test(match[0]), `${relPath} keyframes sin box-shadow`).toBe(false);
        }
        expect(content).not.toMatch(/\bexport\s+let\b/);
        expect(content).not.toMatch(/^\s*\$:/m);
        expect(content).not.toContain('createEventDispatcher');
        expect(content).not.toContain('@tauri-apps/');
      }
    });

    it('SettingsView.svelte integra el bloque "Catálogo Oficial Sincronizable" y App.svelte monta CatalogBanner + auto-sync', () => {
      expect(settingsViewSrc).toContain('Catálogo Oficial Sincronizable');
      expect(settingsViewSrc).toContain('Sincronizar automáticamente al iniciar');
      expect(settingsViewSrc).toContain('Buscar pistas nuevas');
      expect(settingsViewSrc).toContain('Sincronizar ahora');
      expect(settingsViewSrc).toContain('Opciones avanzadas');
      expect(settingsViewSrc).toContain('URL del catálogo');
      expect(settingsViewSrc).toContain('Carpeta de destino');

      expect(appSrc).toContain('<CatalogBanner');
      expect(appSrc).toContain('checkCatalog');
      expect(appSrc).toContain('syncCatalog');
      expect(appSrc).toContain('catalogAutoSync !== false');

      const miniBlockStart = appSrc.indexOf("{:else if activeView === 'mini-player'}");
      const appShellStart = appSrc.indexOf('<div class="app-shell">');
      const catalogBannerIndex = appSrc.indexOf('<CatalogBanner');
      expect(miniBlockStart).toBeGreaterThan(-1);
      expect(appShellStart).toBeGreaterThan(miniBlockStart);
      expect(catalogBannerIndex).toBeGreaterThan(appShellStart);
    });

    it('Alineación estricta de contrato IPC entre client.ts, commands.rs, events.rs, state.rs y lib.rs', () => {
      const clientSrc = readWorkspaceFile('src/lib/ipc/client.ts');
      const commandsSrc = readWorkspaceFile('src-tauri/src/commands.rs');
      const eventsSrc = readWorkspaceFile('src-tauri/src/events.rs');
      const stateSrc = readWorkspaceFile('src-tauri/src/state.rs');
      const libSrc = readWorkspaceFile('src-tauri/src/lib.rs');

      expect(clientSrc).toContain("invoke<CatalogCheckResult>('catalog_check', {");
      expect(clientSrc).toContain('url: urlOverride ?? null');
      expect(clientSrc).toContain("invoke<void>('catalog_sync', {");
      expect(clientSrc).toContain('url: options?.urlOverride ?? null');
      expect(clientSrc).toContain('destDir: options?.destDirOverride ?? null');

      expect(commandsSrc).toMatch(/pub async fn catalog_check[\s\S]*?url:\s*Option<String>/);
      expect(commandsSrc).toMatch(
        /pub fn catalog_sync[\s\S]*?url:\s*Option<String>,[\s\S]*?dest_dir:\s*Option<String>/,
      );
      expect(libSrc).toContain('commands::catalog_check');
      expect(libSrc).toContain('commands::catalog_sync');
      expect(eventsSrc).toContain('pub const EVENT_CATALOG_SYNC: &str = "catalog://sync";');
      expect(stateSrc).toContain('pub struct CatalogCheckResult');
      expect(stateSrc).toContain('pub struct CatalogSyncProgressEvent');
      expect(stateSrc).toContain('pub enum CatalogSyncPhase');
      expect(stateSrc).toContain('pub catalog_url: Option<String>');
      expect(stateSrc).toContain('pub catalog_auto_sync: bool');
      expect(stateSrc).toContain('pub catalog_dest_dir: Option<String>');
    });
  });
});
