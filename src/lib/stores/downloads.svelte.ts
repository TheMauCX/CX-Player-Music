/**
 * Store reactivo de descargas con yt-dlp (Svelte 5 runes, WP54).
 *
 * Privacidad por defecto: mientras `settingsStore.downloads.enabled !== true`,
 * no inicia peticiones de red ni llamadas automáticas al arrancar.
 */

import {
  downloadCancel,
  downloadClearHistory,
  downloadList,
  downloadProbe,
  downloadRetry,
  downloadStart,
  downloadToolsInstall,
  downloadToolsStatus,
  isTerminalDownloadStatus,
  listenDownloadProgress,
  listenDownloadTools,
} from '../ipc';
import type {
  DownloadItem,
  DownloadRequest,
  DownloadToolsProgressEvent,
  DownloadToolsStatus,
  ProbeResult,
} from '../ipc';
import { libraryStore } from './library.svelte';
import { playlistsStore } from './playlists.svelte';
import { settingsStore } from './settings.svelte';

function extractErrorMessage(err: unknown, fallback: string): string {
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message.trim();
  }
  if (typeof err === 'object' && err !== null && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim().length > 0) return msg.trim();
  }
  if (typeof err === 'string' && err.trim().length > 0) {
    return err.trim();
  }
  return fallback;
}

export class DownloadsStore {
  toolsStatus = $state<DownloadToolsStatus | null>(null);
  toolsProgress = $state<DownloadToolsProgressEvent | null>(null);
  isInstallingTools = $state<boolean>(false);
  toolsError = $state<string | null>(null);

  probeResult = $state<ProbeResult | null>(null);
  isProbing = $state<boolean>(false);
  probeError = $state<string | null>(null);

  items = $state<DownloadItem[]>([]);
  isStarting = $state<boolean>(false);
  actionError = $state<string | null>(null);

  private unlistenProgress: (() => void) | null = null;
  private unlistenTools: (() => void) | null = null;
  private initialized = false;
  private completedIds = new Set<number>();

  get toolsReady(): boolean {
    return Boolean(this.toolsStatus?.ytdlp.installed && this.toolsStatus?.jsRuntime.installed);
  }

  get staleWarning(): boolean {
    return Boolean(this.toolsStatus?.staleWarning);
  }

  get activeItems(): DownloadItem[] {
    return this.items.filter((item) => !isTerminalDownloadStatus(item.status));
  }

  get historyItems(): DownloadItem[] {
    return this.items.filter((item) => isTerminalDownloadStatus(item.status));
  }

  get activeCount(): number {
    return this.activeItems.length;
  }

  get hasHistory(): boolean {
    return this.historyItems.length > 0;
  }

  async init(): Promise<void> {
    if (this.initialized) return;
    this.initialized = true;

    this.unlistenProgress = await listenDownloadProgress((item: DownloadItem) => {
      this.upsertItem(item);
      if (item.status === 'done' && !this.completedIds.has(item.id)) {
        this.completedIds.add(item.id);
        void this.refreshLibraryAfterDownload();
      }
    });

    this.unlistenTools = await listenDownloadTools((event: DownloadToolsProgressEvent) => {
      this.toolsProgress = event;
      if (event.phase === 'error') {
        this.toolsError = event.message ?? 'Error al instalar las herramientas.';
      }
    });

    if (settingsStore.downloads.enabled) {
      await this.syncIfEnabled();
    }
  }

  async syncIfEnabled(): Promise<void> {
    if (!settingsStore.downloads.enabled) return;
    await Promise.all([this.refreshToolsStatus(), this.refreshList()]);
  }

  async refreshToolsStatus(): Promise<DownloadToolsStatus | null> {
    try {
      const status = await downloadToolsStatus();
      this.toolsStatus = status;
      this.toolsError = null;
      return status;
    } catch (err) {
      this.toolsError = extractErrorMessage(
        err,
        'No se pudo comprobar el estado de las herramientas.',
      );
      return null;
    }
  }

  async installTools(): Promise<boolean> {
    if (this.isInstallingTools) return false;
    this.isInstallingTools = true;
    this.toolsError = null;
    try {
      await downloadToolsInstall();
      await this.refreshToolsStatus();
      return this.toolsReady;
    } catch (err) {
      this.toolsError = extractErrorMessage(
        err,
        'No se pudieron instalar o actualizar las herramientas.',
      );
      return false;
    } finally {
      this.isInstallingTools = false;
    }
  }

  async probe(url: string): Promise<ProbeResult | null> {
    const trimmed = url.trim();
    if (!trimmed) {
      this.probeError = 'Introduce una URL HTTPS válida para sondear.';
      return null;
    }
    this.isProbing = true;
    this.probeError = null;
    this.actionError = null;
    try {
      const result = await downloadProbe(trimmed);
      this.probeResult = result;
      return result;
    } catch (err) {
      this.probeResult = null;
      this.probeError = extractErrorMessage(err, 'No se pudo analizar la URL indicada.');
      return null;
    } finally {
      this.isProbing = false;
    }
  }

  clearProbe(): void {
    this.probeResult = null;
    this.probeError = null;
  }

  async start(request: DownloadRequest): Promise<DownloadItem[]> {
    this.isStarting = true;
    this.actionError = null;
    try {
      const created = await downloadStart(request);
      for (const item of created) {
        if (!this.items.some((existing) => existing.id === item.id)) {
          this.upsertItem(item);
        }
      }
      await this.refreshList();
      return created;
    } catch (err) {
      this.actionError = extractErrorMessage(err, 'No se pudo iniciar la descarga.');
      return [];
    } finally {
      this.isStarting = false;
    }
  }

  async cancel(id: number): Promise<void> {
    this.actionError = null;
    try {
      await downloadCancel(id);
      await this.refreshList();
    } catch (err) {
      this.actionError = extractErrorMessage(err, 'No se pudo cancelar la descarga.');
    }
  }

  async retry(id: number): Promise<DownloadItem | null> {
    this.actionError = null;
    this.completedIds.delete(id);
    try {
      const updated = await downloadRetry(id);
      this.upsertItem(updated);
      await this.refreshList();
      return updated;
    } catch (err) {
      this.actionError = extractErrorMessage(err, 'No se pudo reintentar la descarga.');
      return null;
    }
  }

  async refreshList(): Promise<DownloadItem[]> {
    try {
      const list = await downloadList();
      this.items = list;
      for (const item of list) {
        if (item.status === 'done') {
          this.completedIds.add(item.id);
        }
      }
      return list;
    } catch (err) {
      this.actionError = extractErrorMessage(err, 'No se pudo cargar la lista de descargas.');
      return this.items;
    }
  }

  async clearHistory(): Promise<number> {
    this.actionError = null;
    try {
      const removed = await downloadClearHistory();
      await this.refreshList();
      return removed;
    } catch (err) {
      this.actionError = extractErrorMessage(err, 'No se pudo limpiar el historial.');
      return 0;
    }
  }

  private upsertItem(item: DownloadItem): void {
    const idx = this.items.findIndex((existing) => existing.id === item.id);
    if (idx >= 0) {
      const next = [...this.items];
      next[idx] = { ...item };
      this.items = next;
    } else {
      this.items = [{ ...item }, ...this.items];
    }
  }

  private async refreshLibraryAfterDownload(): Promise<void> {
    try {
      await Promise.all([
        libraryStore.loadRoots(),
        libraryStore.loadCollections(),
        playlistsStore.load(),
      ]);
    } catch {
      // Ignora fallos de refresco en segundo plano
    }
  }

  destroy(): void {
    this.unlistenProgress?.();
    this.unlistenTools?.();
    this.unlistenProgress = null;
    this.unlistenTools = null;
    this.initialized = false;
  }

  /** Restablece el estado en memoria (útil en tests). */
  reset(): void {
    this.destroy();
    this.toolsStatus = null;
    this.toolsProgress = null;
    this.isInstallingTools = false;
    this.toolsError = null;
    this.probeResult = null;
    this.isProbing = false;
    this.probeError = null;
    this.items = [];
    this.isStarting = false;
    this.actionError = null;
    this.completedIds.clear();
  }
}

export const downloadsStore = new DownloadsStore();
