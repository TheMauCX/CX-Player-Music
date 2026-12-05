import { beforeEach, describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

import {
  DEFAULT_DOWNLOAD_SETTINGS,
  DEFAULT_SETTINGS,
  DOWNLOAD_TOOL_SPECS,
  IPC_EVENTS,
  downloadClearHistory,
  downloadList,
  downloadProbe,
  downloadRetry,
  downloadStart,
  downloadToolsInstall,
  downloadToolsStatus,
  formatDurationMs,
  formatEtaSeconds,
  formatSpeedBps,
  listenDownloadProgress,
  listenDownloadTools,
  normalizeDownloadSettings,
  resetMockDownloads,
  setMockDownloadToolsStatus,
  type DownloadItem,
  type DownloadToolsProgressEvent,
} from './lib/ipc';
import { DownloadsStore } from './lib/stores/downloads.svelte';
import { settingsStore } from './lib/stores/settings.svelte';

declare const process: { cwd: () => string };

const ROOT = process.cwd();

function readNormalized(relPath: string): string {
  return fs.readFileSync(path.resolve(ROOT, relPath), 'utf-8').replace(/\r\n/g, '\n');
}

describe('WP54 · 1. IPC mock y utilidades de descargas', () => {
  beforeEach(() => {
    resetMockDownloads();
  });

  it('expone los eventos v4 en IPC_EVENTS y metadatos oficiales de herramientas', () => {
    expect(IPC_EVENTS.DOWNLOAD_PROGRESS).toBe('download://progress');
    expect(IPC_EVENTS.DOWNLOAD_TOOLS).toBe('download://tools');
    expect(DOWNLOAD_TOOL_SPECS.map((s) => s.origin)).toEqual([
      'github.com/yt-dlp/yt-dlp',
      'github.com/quickjs-ng/quickjs',
    ]);
  });

  it('formatea velocidad, ETA y duración de forma determinista', () => {
    expect(formatSpeedBps(null)).toBe('—');
    expect(formatSpeedBps(512)).toBe('512 B/s');
    expect(formatSpeedBps(204_800)).toBe('200 KB/s');
    expect(formatSpeedBps(2_621_440)).toBe('2.5 MB/s');
    expect(formatEtaSeconds(null)).toBe('—');
    expect(formatEtaSeconds(65)).toBe('1:05');
    expect(formatEtaSeconds(3665)).toBe('1h 01m');
    expect(formatDurationMs(null)).toBe('--:--');
    expect(formatDurationMs(142_000)).toBe('2:22');
  });

  it('normaliza DownloadSettings acotando maxConcurrent a 1..3 y maxFileSizeMb >= 0', () => {
    expect(normalizeDownloadSettings(undefined)).toEqual(DEFAULT_DOWNLOAD_SETTINGS);
    expect(
      normalizeDownloadSettings({
        enabled: true,
        disclaimerAccepted: true,
        destDir: '  D:\\Audio  ',
        maxConcurrent: 9,
        maxFileSizeMb: -5,
      }),
    ).toEqual({
      enabled: true,
      disclaimerAccepted: true,
      destDir: 'D:\\Audio',
      maxConcurrent: 3,
      maxFileSizeMb: 0,
    });
  });

  it('instala herramientas emitiendo download://tools y actualiza downloadToolsStatus', async () => {
    const initial = await downloadToolsStatus();
    expect(initial.ytdlp.installed).toBe(false);
    expect(initial.jsRuntime.installed).toBe(false);

    const events: DownloadToolsProgressEvent[] = [];
    const unlisten = await listenDownloadTools((ev) => events.push(ev));
    try {
      await downloadToolsInstall();
    } finally {
      unlisten();
    }

    expect(events.length).toBeGreaterThanOrEqual(4);
    expect(events.some((e) => e.tool === 'ytdlp' && e.phase === 'done')).toBe(true);
    expect(events.some((e) => e.tool === 'jsRuntime' && e.phase === 'done')).toBe(true);

    const after = await downloadToolsStatus();
    expect(after.ytdlp.installed).toBe(true);
    expect(after.jsRuntime.installed).toBe(true);
    expect(after.jsRuntimeKind).toBe('quickjs');
  });

  it('valida URLs en downloadProbe (rechaza http, file, localhost y prefijo -)', async () => {
    await downloadToolsInstall();
    await expect(downloadProbe('')).rejects.toMatchObject({ code: 'INVALID_INPUT' });
    await expect(downloadProbe('--exec=calc')).rejects.toMatchObject({ code: 'INVALID_INPUT' });
    await expect(downloadProbe('http://example.invalid/audio')).rejects.toMatchObject({
      code: 'INVALID_INPUT',
    });
    await expect(downloadProbe('file:///C:/Windows/win.ini')).rejects.toMatchObject({
      code: 'INVALID_INPUT',
    });
    await expect(downloadProbe('https://127.0.0.1/test')).rejects.toMatchObject({
      code: 'INVALID_INPUT',
    });

    const single = await downloadProbe('https://example.invalid/media/sample-01');
    expect(single.isPlaylist).toBe(false);
    expect(single.entries).toHaveLength(1);
    expect(single.truncated).toBe(false);

    const playlist = await downloadProbe('https://example.invalid/media/playlist-truncated');
    expect(playlist.isPlaylist).toBe(true);
    expect(playlist.entries.length).toBeGreaterThan(1);
    expect(playlist.truncated).toBe(true);
  });

  it('ejecuta ciclo start -> progress -> done / error -> retry -> clearHistory', async () => {
    await downloadToolsInstall();
    const progressEvents: DownloadItem[] = [];
    const unlisten = await listenDownloadProgress((item) => progressEvents.push(item));

    try {
      const created = await downloadStart({
        urls: [
          'https://example.invalid/media/sample-01',
          'https://example.invalid/media/sample-error',
        ],
        destDir: null,
        playlistId: null,
      });
      expect(created).toHaveLength(2);
      expect(progressEvents.some((e) => e.status === 'downloading')).toBe(true);
      expect(progressEvents.some((e) => e.status === 'done')).toBe(true);
      expect(progressEvents.some((e) => e.status === 'error')).toBe(true);

      const list = await downloadList();
      const failed = list.find((d) => d.status === 'error');
      expect(failed).toBeDefined();

      const retried = await downloadRetry(failed!.id);
      expect(retried.status).toBe('done');
      expect(retried.trackId).not.toBeNull();

      const removed = await downloadClearHistory();
      expect(removed).toBe(2);
      expect(await downloadList()).toHaveLength(0);
    } finally {
      unlisten();
    }
  });
});

describe('WP54 · 2. DownloadsStore y privacidad por defecto', () => {
  beforeEach(async () => {
    resetMockDownloads();
    await settingsStore.update({ downloads: { ...DEFAULT_DOWNLOAD_SETTINGS } });
  });

  it('mantiene descargas desactivadas por defecto y no consulta herramientas al iniciar', async () => {
    expect(DEFAULT_SETTINGS.downloads?.enabled).toBe(false);
    expect(DEFAULT_SETTINGS.downloads?.disclaimerAccepted).toBe(false);
    expect(DEFAULT_SETTINGS.downloads?.maxConcurrent).toBe(2);
    expect(DEFAULT_SETTINGS.downloads?.maxFileSizeMb).toBe(100);

    const store = new DownloadsStore();
    await store.init();
    expect(store.toolsStatus).toBeNull();
    expect(store.items).toEqual([]);
    store.destroy();
  });

  it('completa el flujo de store: activar -> instalar -> sondear -> descargar -> limpiar', async () => {
    await settingsStore.updateDownloads({ enabled: true, disclaimerAccepted: true });
    const store = new DownloadsStore();
    await store.init();

    expect(store.toolsReady).toBe(false);
    const installed = await store.installTools();
    expect(installed).toBe(true);
    expect(store.toolsReady).toBe(true);

    const probe = await store.probe('https://example.invalid/media/sample-01');
    expect(probe?.entries).toHaveLength(1);

    const created = await store.start({
      urls: [probe!.entries[0].url],
      destDir: null,
      playlistId: null,
    });
    expect(created).toHaveLength(1);
    expect(store.historyItems).toHaveLength(1);
    expect(store.historyItems[0].status).toBe('done');

    const cleared = await store.clearHistory();
    expect(cleared).toBe(1);
    expect(store.items).toHaveLength(0);

    store.destroy();
  });

  it('refleja staleWarning cuando yt-dlp supera 30 días', async () => {
    setMockDownloadToolsStatus({
      ytdlp: {
        installed: true,
        version: '2026.01.01',
        path: 'C:\\tools\\yt-dlp.exe',
        installedAt: 1_700_000_000,
      },
      jsRuntime: {
        installed: true,
        version: '0.11.0',
        path: 'C:\\tools\\qjs.exe',
        installedAt: 1_700_000_000,
      },
      jsRuntimeKind: 'quickjs',
      updateAvailable: false,
      staleWarning: true,
    });
    const store = new DownloadsStore();
    await store.refreshToolsStatus();
    expect(store.toolsReady).toBe(true);
    expect(store.staleWarning).toBe(true);
    store.reset();
  });
});

describe('WP54 · 3. Auditoría de textos neutrales, estados UI y AGENTS.md', () => {
  const checkedFiles = [
    'src/lib/ipc/downloads.ts',
    'src/lib/stores/downloads.svelte.ts',
    'src/views/DownloadsView.svelte',
    'src/lib/components/settings/DownloadSettings.svelte',
  ];

  it('no contiene ejemplos con música, artistas o canales comerciales en código ni mocks', () => {
    const commercialExamples =
      /\b(rick\s*astley|vevo|taylor\s*swift|daft\s*punk|billie\s*eilish|bad\s*bunny)\b/i;
    for (const file of [...checkedFiles, 'README.md']) {
      expect(commercialExamples.test(readNormalized(file)), file).toBe(false);
    }
  });

  it('DownloadsView cubre los 9 estados obligatorios y textos de aviso legal/limpieza', () => {
    const view = readNormalized('src/views/DownloadsView.svelte');
    expect(view).toContain('Las descargas están desactivadas');
    expect(view).toContain(
      'Eres responsable de tener derecho a descargar este contenido; respeta los términos de cada',
    );
    expect(view).toContain('Instalar yt-dlp y QuickJS');
    expect(view).toContain('Sondear');
    expect(view).toContain('Analizando URL');
    expect(view).toContain('DOWNLOAD_MAX_PLAYLIST_ENTRIES');
    expect(view).toContain('Cancelar');
    expect(view).toContain('Reintentar');
    expect(view).toContain('Limpiar historial');
    expect(view).toContain('no borra los archivos del disco');
    expect(view).toContain('--neu-flat');
  });

  it('Sidebar, CommandPalette, App y SettingsView integran Descargas', () => {
    expect(readNormalized('src/lib/components/Sidebar.svelte')).toContain("'downloads'");
    expect(readNormalized('src/lib/components/CommandPalette.svelte')).toContain("'nav:downloads'");
    expect(readNormalized('src/App.svelte')).toContain('DownloadsView');
    expect(readNormalized('src/views/SettingsView.svelte')).toContain('DownloadSettings');
  });
});
