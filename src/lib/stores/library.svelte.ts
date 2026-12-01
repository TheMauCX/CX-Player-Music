/**
 * Store reactivo de la biblioteca y escáner (Svelte 5 runes).
 */

import {
  albumSetCover,
  artistSetCover,
  catalogCheck,
  catalogSync,
  libraryAddRoot,
  libraryExportPack,
  libraryImportPack,
  libraryListAlbums,
  libraryListArtists,
  libraryListFolders,
  libraryListRoots,
  libraryRemoveRoot,
  libraryRescan,
  listenLibraryScan,
  listenPackProgress,
  onCatalogSync,
  pickFolderDialog,
  pickOpenFile,
  pickSaveFile,
} from '../ipc';
import type {
  AlbumSummary,
  ArtistSummary,
  CatalogCheckResult,
  CatalogSyncOptions,
  CatalogSyncProgressEvent,
  FolderNode,
  LibraryScanEvent,
  PackProgressEvent,
  Root,
  RootKind,
} from '../ipc';

export type CatalogSyncUiState = 'idle' | 'checking' | 'syncing' | 'done' | 'error';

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

export class LibraryStore {
  roots = $state<Root[]>([]);
  albums = $state<AlbumSummary[]>([]);
  artists = $state<ArtistSummary[]>([]);
  folders = $state<FolderNode[]>([]);
  isScanning = $state<boolean>(false);
  /** Última notificación de exportación/importación de paquete (null si no hay operación). */
  pack = $state<PackProgressEvent | null>(null);
  scanProgress = $state<LibraryScanEvent | null>(null);

  /** Estado de sincronización del catálogo remoto oficial (WP37). */
  catalogStatus = $state<CatalogCheckResult | null>(null);
  catalogSyncState = $state<CatalogSyncUiState>('idle');
  catalogProgress = $state<CatalogSyncProgressEvent | null>(null);
  catalogError = $state<string | null>(null);
  catalogBannerDismissed = $state<boolean>(false);

  private unlistenPack: (() => void) | null = null;
  private unlistenScan: (() => void) | null = null;
  private unlistenCatalog: (() => void) | null = null;
  private initialized = false;
  private catalogCheckInFlight = false;
  private catalogSyncInFlight = false;
  private catalogSyncCompletedInEvent = false;
  private catalogSyncFailedInEvent = false;

  get totalRoots(): number {
    return this.roots.length;
  }

  get localRoots(): Root[] {
    return this.roots.filter((r) => r.kind === 'local');
  }

  get driveRoots(): Root[] {
    return this.roots.filter((r) => r.kind === 'drive');
  }

  async init(): Promise<void> {
    if (this.initialized) return;
    this.initialized = true;

    try {
      await Promise.all([this.loadRoots(), this.loadCollections()]);
    } catch {
      // Ignora error inicial en tests
    }

    this.unlistenPack = await listenPackProgress((event: PackProgressEvent) => {
      this.pack = event;
      if (event.operation === 'import' && event.phase === 'done') {
        void this.loadRoots();
        void this.loadCollections();
      }
    });

    this.unlistenScan = await listenLibraryScan((event: LibraryScanEvent) => {
      this.scanProgress = event;
      if (event.phase === 'done') {
        this.isScanning = false;
        void this.loadCollections();
      } else {
        this.isScanning = true;
      }
    });

    await this.ensureCatalogListener();
  }

  destroy(): void {
    if (this.unlistenPack) {
      this.unlistenPack();
      this.unlistenPack = null;
    }
    if (this.unlistenScan) {
      this.unlistenScan();
      this.unlistenScan = null;
    }
    if (this.unlistenCatalog) {
      this.unlistenCatalog();
      this.unlistenCatalog = null;
    }
    this.initialized = false;
    this.catalogCheckInFlight = false;
    this.catalogSyncInFlight = false;
  }

  private async ensureCatalogListener(): Promise<void> {
    if (this.unlistenCatalog) return;
    const unlisten = await onCatalogSync((event: CatalogSyncProgressEvent) => {
      this.handleCatalogSyncEvent(event);
    });
    if (this.unlistenCatalog) {
      unlisten();
      return;
    }
    this.unlistenCatalog = unlisten;
  }

  private handleCatalogSyncEvent(event: CatalogSyncProgressEvent): void {
    this.catalogProgress = event;
    if (event.phase === 'checking' || event.phase === 'downloading' || event.phase === 'applying') {
      this.catalogSyncState = 'syncing';
      this.catalogError = null;
      return;
    }
    if (event.phase === 'done') {
      this.catalogSyncState = 'done';
      this.catalogError = null;
      if (this.catalogStatus) {
        this.catalogStatus = {
          ...this.catalogStatus,
          newOrUpdatedTracks: 0,
          pendingBytes: 0,
          pendingKeys: [],
          upToDate: true,
        };
      }
      this.catalogSyncCompletedInEvent = true;
      void this.refreshCatalogLibrary();
      return;
    }
    if (event.phase === 'error') {
      this.catalogSyncState = 'error';
      this.catalogError = event.message?.trim() || 'No se pudo sincronizar el catálogo.';
      this.catalogSyncFailedInEvent = true;
    }
  }

  private async refreshCatalogLibrary(): Promise<void> {
    await Promise.all([this.loadRoots(), this.refresh()]);
  }

  async refresh(): Promise<void> {
    await this.loadCollections();
  }

  async checkCatalog(
    urlOverride?: string | null,
    options?: { silent?: boolean },
  ): Promise<CatalogCheckResult | null> {
    if (
      this.catalogCheckInFlight ||
      this.catalogSyncInFlight ||
      this.catalogSyncState === 'syncing'
    ) {
      return this.catalogStatus;
    }
    this.catalogCheckInFlight = true;
    const silent = options?.silent ?? false;
    if (!silent) {
      this.catalogSyncState = 'checking';
      this.catalogError = null;
    }
    try {
      const result = await catalogCheck(urlOverride);
      this.catalogStatus = result;
      this.catalogError = null;
      this.catalogSyncState = 'idle';
      if (result.newOrUpdatedTracks > 0) {
        this.catalogBannerDismissed = false;
      }
      return result;
    } catch (err) {
      if (silent) {
        this.catalogSyncState = 'idle';
        this.catalogError = null;
        return null;
      }
      this.catalogSyncState = 'error';
      this.catalogError = extractErrorMessage(err, 'No se pudo comprobar el catálogo remoto.');
      return null;
    } finally {
      this.catalogCheckInFlight = false;
    }
  }

  async syncCatalog(options?: CatalogSyncOptions): Promise<void> {
    if (this.catalogSyncInFlight || this.catalogSyncState === 'syncing') {
      return;
    }
    this.catalogSyncInFlight = true;
    this.catalogSyncCompletedInEvent = false;
    this.catalogSyncFailedInEvent = false;
    this.catalogSyncState = 'syncing';
    this.catalogError = null;
    this.catalogBannerDismissed = false;

    await this.ensureCatalogListener();

    this.catalogProgress = {
      phase: 'checking',
      doneFiles: 0,
      totalFiles: this.catalogStatus?.newOrUpdatedTracks ?? 0,
      downloadedBytes: 0,
      totalBytes: this.catalogStatus?.pendingBytes ?? 0,
      currentFile: null,
      addedTracks: 0,
      message: null,
    };

    try {
      await catalogSync(options);
      if (!this.catalogSyncCompletedInEvent && !this.catalogSyncFailedInEvent) {
        this.catalogSyncState = 'done';
        if (this.catalogStatus) {
          this.catalogStatus = {
            ...this.catalogStatus,
            newOrUpdatedTracks: 0,
            pendingBytes: 0,
            pendingKeys: [],
            upToDate: true,
          };
        }
        await this.refreshCatalogLibrary();
      }
    } catch (err) {
      const msg = extractErrorMessage(err, 'No se pudo sincronizar el catálogo.');
      this.catalogSyncState = 'error';
      this.catalogError = msg;
      this.catalogProgress = {
        phase: 'error',
        doneFiles: this.catalogProgress?.doneFiles ?? 0,
        totalFiles: this.catalogProgress?.totalFiles ?? 0,
        downloadedBytes: this.catalogProgress?.downloadedBytes ?? 0,
        totalBytes: this.catalogProgress?.totalBytes ?? 0,
        currentFile: this.catalogProgress?.currentFile ?? null,
        addedTracks: this.catalogProgress?.addedTracks ?? 0,
        message: msg,
      };
    } finally {
      this.catalogSyncInFlight = false;
    }
  }

  dismissCatalogBanner(): void {
    this.catalogBannerDismissed = true;
  }

  async loadRoots(): Promise<void> {
    const list = await libraryListRoots();
    this.roots = list;
  }

  async loadCollections(): Promise<void> {
    try {
      const [albums, artists, folders] = await Promise.all([
        libraryListAlbums(),
        libraryListArtists(),
        libraryListFolders(),
      ]);
      this.albums = albums;
      this.artists = artists;
      this.folders = folders;
    } catch {
      // Ignora error si BD vacía o en tests
    }
  }

  async addRoot(path: string, kind: RootKind): Promise<Root> {
    const root = await libraryAddRoot(path, kind);
    this.roots = [...this.roots, root];
    return root;
  }

  async removeRoot(id: number): Promise<void> {
    await libraryRemoveRoot(id);
    this.roots = this.roots.filter((r) => r.id !== id);
  }

  async rescan(rootId?: number): Promise<void> {
    this.isScanning = true;
    await libraryRescan(rootId);
    await this.loadCollections();
  }

  /** Elige una imagen y la asigna como portada propia del álbum (las pistas conservan la suya). */
  async changeAlbumCover(album: string): Promise<boolean> {
    const imagePath = await this.pickImage();
    if (!imagePath) return false;
    await albumSetCover(album, imagePath);
    await this.loadCollections();
    return true;
  }

  /** Elige una imagen y la asigna como imagen propia del artista (las pistas conservan la suya). */
  async changeArtistCover(artist: string): Promise<boolean> {
    const imagePath = await this.pickImage();
    if (!imagePath) return false;
    await artistSetCover(artist, imagePath);
    await this.loadCollections();
    return true;
  }

  private pickImage(): Promise<string | null> {
    return pickOpenFile([{ name: 'Imágenes', extensions: ['jpg', 'jpeg', 'png', 'webp'] }]);
  }

  /** Elige el destino y exporta la biblioteca como paquete portable (`.cxpack`). */
  async exportPack(root: Root): Promise<void> {
    const folderName = root.path.split(/[\\/]/).filter(Boolean).pop() ?? 'Biblioteca';
    const target = await pickSaveFile(`${folderName}.cxpack`, [
      { name: 'Paquete de biblioteca CX Player', extensions: ['cxpack'] },
    ]);
    if (!target) return;
    this.pack = { operation: 'export', phase: 'working', done: 0, total: 1, message: null };
    try {
      await libraryExportPack(root.id, target);
    } catch (err) {
      this.pack = { operation: 'export', phase: 'error', done: 0, total: 1, message: String(err) };
    }
  }

  /** Elige un paquete y una carpeta de destino, y lo importa a la biblioteca. */
  async importPack(): Promise<void> {
    const packPath = await pickOpenFile([
      { name: 'Paquete de biblioteca CX Player', extensions: ['cxpack', 'zip'] },
    ]);
    if (!packPath) return;
    const destDir = await pickFolderDialog();
    if (!destDir) return;
    this.pack = { operation: 'import', phase: 'working', done: 0, total: 1, message: null };
    try {
      await libraryImportPack(packPath, destDir);
    } catch (err) {
      this.pack = { operation: 'import', phase: 'error', done: 0, total: 1, message: String(err) };
    }
  }

  dismissPack(): void {
    if (this.pack?.phase !== 'working') this.pack = null;
  }

  async pickAndAddRoot(kind: RootKind = 'local'): Promise<Root | null> {
    const selected = await pickFolderDialog();
    if (!selected) return null;
    return this.addRoot(selected, kind);
  }
}

export const libraryStore = new LibraryStore();
