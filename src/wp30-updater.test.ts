import { afterEach, beforeEach, describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

import {
  appCheckUpdate,
  appInstallUpdate,
  DEFAULT_SETTINGS,
  IPC_EVENTS,
  listenUpdateProgress,
  mockBus,
  setMockUpdateInfo,
  settingsGet,
  settingsSet,
  type UpdateInfo,
  type UpdateProgressEvent,
} from './lib/ipc';
import { SettingsStore, settingsStore } from './lib/stores/settings.svelte';

declare const process: { cwd: () => string };

const HASH = String.fromCharCode(35);

function readWorkspaceFile(relPath: string): string {
  return fs.readFileSync(path.resolve(process.cwd(), relPath), 'utf-8');
}

describe('WP30: Auto-Updater IPC, Store y UI', () => {
  beforeEach(async () => {
    setMockUpdateInfo(null);
    await settingsSet({ ...DEFAULT_SETTINGS });
    await settingsStore.load();
  });

  afterEach(async () => {
    setMockUpdateInfo(null);
    await settingsSet({ ...DEFAULT_SETTINGS });
    await settingsStore.load();
  });

  describe('1. Contratos y wrappers IPC en modo mock', () => {
    it('Declara IPC_EVENTS.UPDATE_PROGRESS y devuelve estado sin actualización por defecto', async () => {
      expect(IPC_EVENTS.UPDATE_PROGRESS).toBe('app://update-progress');

      const pkg = JSON.parse(readWorkspaceFile('package.json')) as { version: string };
      const info = await appCheckUpdate();
      expect(info).toEqual({
        available: false,
        currentVersion: pkg.version,
        version: null,
        body: null,
        date: null,
      });
    });

    it('Permite configurar y restablecer la respuesta mock con setMockUpdateInfo', async () => {
      const mockUpdate: UpdateInfo = {
        available: true,
        currentVersion: '1.0.0',
        version: '1.1.0',
        body: 'Mejoras de rendimiento y soporte para actualizaciones automáticas.',
        date: '2026-11-30T00:00:00Z',
      };

      setMockUpdateInfo(mockUpdate);
      const info = await appCheckUpdate();
      expect(info).toEqual(mockUpdate);

      setMockUpdateInfo(null);
      const reset = await appCheckUpdate();
      expect(reset.available).toBe(false);
      expect(reset.version).toBeNull();
    });

    it('appInstallUpdate emite progreso simulado por mockBus y listenUpdateProgress permite desuscribirse', async () => {
      const received: UpdateProgressEvent[] = [];
      const unlisten = await listenUpdateProgress((payload) => {
        received.push(payload);
      });

      await appInstallUpdate();

      expect(received.length).toBeGreaterThanOrEqual(3);
      expect(received.some((e) => e.stage === 'downloading')).toBe(true);
      expect(received.some((e) => e.stage === 'installing')).toBe(true);
      expect(received[received.length - 1]?.stage).toBe('restarting');
      expect(received[received.length - 1]?.percent).toBe(100);

      const countBeforeUnlisten = received.length;
      unlisten();

      mockBus.emit<UpdateProgressEvent>(IPC_EVENTS.UPDATE_PROGRESS, {
        stage: 'error',
        downloadedBytes: 0,
        totalBytes: null,
        percent: null,
        message: 'Error simulado',
      });
      expect(received.length).toBe(countBeforeUnlisten);
    });
  });

  describe('2. Store de configuración (settingsStore.autoCheckUpdates)', () => {
    it('Tiene autoCheckUpdates activado por defecto en DEFAULT_SETTINGS y settingsStore', () => {
      expect(DEFAULT_SETTINGS.autoCheckUpdates).toBe(true);
      expect(settingsStore.autoCheckUpdates).toBe(true);
    });

    it('Actualiza y persiste autoCheckUpdates mediante setAutoCheckUpdates', async () => {
      await settingsStore.setAutoCheckUpdates(false);
      expect(settingsStore.autoCheckUpdates).toBe(false);

      const persistedFalse = await settingsGet();
      expect(persistedFalse.autoCheckUpdates).toBe(false);

      const freshStore = new SettingsStore();
      await freshStore.load();
      expect(freshStore.autoCheckUpdates).toBe(false);

      await settingsStore.setAutoCheckUpdates(true);
      expect(settingsStore.autoCheckUpdates).toBe(true);

      const persistedTrue = await settingsGet();
      expect(persistedTrue.autoCheckUpdates).toBe(true);
    });
  });

  describe('3. Cobertura visual, multi-tema y contratos UI del actualizador', () => {
    const updateBannerSrc = readWorkspaceFile('src/lib/components/UpdateBanner.svelte');
    const settingsViewSrc = readWorkspaceFile('src/views/SettingsView.svelte');
    const appSrc = readWorkspaceFile('src/App.svelte');

    it("UpdateBanner.svelte incluye estilos completos para :global([data-style='retro-jp']) y tipografía mono tabular", () => {
      expect(updateBannerSrc).toMatch(/:global\(\[data-style=['"]retro-jp['"]\]\)/);
      expect(updateBannerSrc).toContain('font-family: var(--font-mono);');
      expect(updateBannerSrc).toContain('font-variant-numeric: tabular-nums;');
      expect(updateBannerSrc).toContain('Descargar e instalar');
      expect(updateBannerSrc).toContain('Más tarde');
      expect(updateBannerSrc).toContain('Descargando…');
      expect(updateBannerSrc).toContain('Instalando…');
      expect(updateBannerSrc).toContain('Reiniciando…');
    });

    it('SettingsView.svelte integra toggle de auto-comprobación y búsqueda/instalación manual', () => {
      expect(settingsViewSrc).toContain('Buscar actualizaciones al iniciar');
      expect(settingsViewSrc).toContain('settingsStore.autoCheckUpdates');
      expect(settingsViewSrc).toContain('settingsStore.setAutoCheckUpdates');
      expect(settingsViewSrc).toContain('Buscar actualizaciones');
      expect(settingsViewSrc).toContain('Comprobando…');
      expect(settingsViewSrc).toContain('Estás en la última versión');
      expect(settingsViewSrc).toContain('Instalar ahora');
      expect(settingsViewSrc).toContain('appCheckUpdate');
    });

    it('App.svelte monta UpdateBanner en la vista principal (no en mini-player), realiza check silencioso y limpia listenUpdateProgress', () => {
      expect(appSrc).toContain('<UpdateBanner');
      expect(appSrc).toContain('listenUpdateProgress');
      expect(appSrc).toContain('appCheckUpdate');
      expect(appSrc).toContain('settingsStore.autoCheckUpdates');
      expect(appSrc).toContain('if (unlistenUpdateProgress) unlistenUpdateProgress();');

      // Verifica que UpdateBanner está montado dentro de .app-shell (después del bloque mini-player)
      const miniBlockStart = appSrc.indexOf("{:else if activeView === 'mini-player'}");
      const appShellStart = appSrc.indexOf('<div class="app-shell">');
      const bannerIndex = appSrc.indexOf('<UpdateBanner');
      expect(miniBlockStart).toBeGreaterThan(-1);
      expect(appShellStart).toBeGreaterThan(miniBlockStart);
      expect(bannerIndex).toBeGreaterThan(appShellStart);
    });

    it('Cero colores hex/rgb/hsl literales, cero box-shadow animado, runes Svelte 5 y frontera IPC respetada', () => {
      const hexRegex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b', 'g');
      const rgbRegex = /\brgba?\(\s*\d+/gi;
      const hslRegex = /\bhsla?\(\s*\d+/gi;
      const transitionBoxShadowRegex = /transition(?:-property)?\s*:[^;{}]*box-shadow[^;{}]*/gi;
      const transitionAllRegex = /transition\s*:\s*all\b/gi;
      const keyframesRegex = /@keyframes\s+[^{]+\{[\s\S]*?\}\s*\}/gi;

      const svelteTargets = [
        'src/lib/components/UpdateBanner.svelte',
        'src/views/SettingsView.svelte',
        'src/App.svelte',
      ];

      for (const relPath of svelteTargets) {
        const content = readWorkspaceFile(relPath);
        expect(content.match(hexRegex), `${relPath} no debe contener hex`).toBeNull();
        expect(content.match(rgbRegex), `${relPath} no debe contener rgb/rgba`).toBeNull();
        expect(content.match(hslRegex), `${relPath} no debe contener hsl/hsla`).toBeNull();
        expect(
          content.match(transitionBoxShadowRegex),
          `${relPath} no debe animar box-shadow`,
        ).toBeNull();
        expect(
          content.match(transitionAllRegex),
          `${relPath} no debe usar transition: all`,
        ).toBeNull();

        for (const match of content.matchAll(keyframesRegex)) {
          expect(/box-shadow/i.test(match[0]), `${relPath} keyframes con box-shadow`).toBe(false);
        }

        // Svelte 5 runes exclusivamente
        expect(content).not.toMatch(/\bexport\s+let\b/);
        expect(content).not.toMatch(/^\s*\$:/m);
        expect(content).not.toContain('createEventDispatcher');

        // Frontera IPC: prohibido importar @tauri-apps/* fuera de src/lib/ipc/
        expect(content).not.toContain('@tauri-apps/');
      }
    });
  });
});
