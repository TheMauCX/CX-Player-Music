/**
 * Store reactivo de la biblioteca y escáner (Svelte 5 runes).
 */

import {
  albumSetCover,
  artistSetCover,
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
  pickFolderDialog,
  pickOpenFile,
  pickSaveFile,
} from '../ipc';
import type {
  AlbumSummary,
  ArtistSummary,
  FolderNode,
  LibraryScanEvent,
  PackProgressEvent,
  Root,
  RootKind,
} from '../ipc';

export class LibraryStore {
  roots = $state<Root[]>([]);
  albums = $state<AlbumSummary[]>([]);
  artists = $state<ArtistSummary[]>([]);
  folders = $state<FolderNode[]>([]);
  isScanning = $state<boolean>(false);
  /** Última notificación de exportación/importación de paquete (null si no hay operación). */
  pack = $state<PackProgressEvent | null>(null);
  scanProgress = $state<LibraryScanEvent | null>(null);

  private unlistenPack: (() => void) | null = null;
  private unlistenScan: (() => void) | null = null;
  private initialized = false;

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
    this.initialized = false;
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
