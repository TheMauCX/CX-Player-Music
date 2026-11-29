/**
 * Store reactivo de listas de reproducción (Svelte 5 runes).
 */

import {
  pickOpenFile,
  pickSaveFile,
  playlistAddTracks,
  playlistCreate,
  playlistCreateSmart,
  playlistDelete,
  playlistExportM3u8,
  playlistImportM3u8,
  playlistList,
  playlistMoveTrack,
  playlistRemoveTracks,
  playlistRename,
  playlistSetFolder,
  playlistUpdateSmart,
  tracksQuery,
} from '../ipc';
import type { Playlist, SmartPlaylistRules } from '../ipc';

export interface PlaylistSnapshot {
  id: number;
  name: string;
  trackIds: number[];
}

export class PlaylistsStore {
  playlists = $state<Playlist[]>([]);
  activePlaylistId = $state<number | null>(null);
  lastDeletedSnapshot = $state<PlaylistSnapshot | null>(null);

  get totalPlaylists(): number {
    return this.playlists.length;
  }

  get activePlaylist(): Playlist | null {
    if (this.activePlaylistId === null) return null;
    return this.playlists.find((p) => p.id === this.activePlaylistId) ?? null;
  }

  async init(): Promise<void> {
    try {
      await this.load();
    } catch {
      // Ignora error inicial en tests
    }
  }

  async load(): Promise<void> {
    const list = await playlistList();
    this.playlists = list;
  }

  async create(name: string): Promise<Playlist> {
    const p = await playlistCreate(name);
    this.playlists = [...this.playlists, p];
    return p;
  }

  async createSmart(
    name: string,
    rules: SmartPlaylistRules,
    folderName?: string | null,
  ): Promise<Playlist> {
    const p = await playlistCreateSmart(name, rules, folderName);
    this.playlists = [...this.playlists, p];
    return p;
  }

  async updateSmart(
    id: number,
    name: string,
    rules: SmartPlaylistRules,
    folderName?: string | null,
  ): Promise<Playlist> {
    const updated = await playlistUpdateSmart(id, name, rules, folderName);
    this.playlists = this.playlists.map((p) => (p.id === id ? updated : p));
    return updated;
  }

  async setFolder(id: number, folderName: string | null): Promise<Playlist> {
    const updated = await playlistSetFolder(id, folderName);
    this.playlists = this.playlists.map((p) => (p.id === id ? updated : p));
    return updated;
  }

  async exportM3u8(id: number, targetPath?: string): Promise<string | null> {
    const dest =
      targetPath ??
      (await pickSaveFile(undefined, [{ name: 'M3U8 Playlist', extensions: ['m3u8'] }]));
    if (!dest) return null;
    return playlistExportM3u8(id, dest);
  }

  async importM3u8(sourcePath?: string, name?: string): Promise<Playlist | null> {
    const src =
      sourcePath ?? (await pickOpenFile([{ name: 'M3U8 Playlist', extensions: ['m3u8'] }]));
    if (!src) return null;
    const p = await playlistImportM3u8(src, name);
    this.playlists = [...this.playlists, p];
    return p;
  }

  async rename(id: number, name: string): Promise<Playlist> {
    const updated = await playlistRename(id, name);
    this.playlists = this.playlists.map((p) => (p.id === id ? updated : p));
    return updated;
  }

  async delete(id: number): Promise<void> {
    await playlistDelete(id);
    this.playlists = this.playlists.filter((p) => p.id !== id);
    if (this.activePlaylistId === id) {
      this.activePlaylistId = null;
    }
  }

  /**
   * Guarda un snapshot de la playlist (nombre y pistas en su orden actual)
   * antes de invocar la eliminación, permitiendo restaurarla con Deshacer.
   */
  async deleteWithUndo(id: number): Promise<PlaylistSnapshot | null> {
    const pl = this.playlists.find((p) => p.id === id);
    let trackIds: number[] = [];
    try {
      const res = await tracksQuery({ playlistId: id, offset: 0, limit: 10000 });
      trackIds = res.items.map((t) => t.id);
    } catch {
      // Si falla la consulta de pistas, continúa con array vacío
    }

    const snapshot: PlaylistSnapshot = {
      id,
      name: pl ? pl.name : `Playlist ${id}`,
      trackIds,
    };
    this.lastDeletedSnapshot = snapshot;

    await this.delete(id);
    return snapshot;
  }

  /**
   * Restaura la última playlist eliminada mediante `playlistCreate` y `playlistAddTracks`.
   */
  async undoDelete(): Promise<Playlist | null> {
    const snapshot = this.lastDeletedSnapshot;
    if (!snapshot) return null;

    this.lastDeletedSnapshot = null;
    const restored = await this.create(snapshot.name);
    if (snapshot.trackIds.length > 0) {
      await this.addTracks(restored.id, snapshot.trackIds);
    }
    return restored;
  }

  clearSnapshot(): void {
    this.lastDeletedSnapshot = null;
  }

  async addTracks(playlistId: number, trackIds: number[]): Promise<void> {
    await playlistAddTracks(playlistId, trackIds);
    await this.load();
  }

  async removeTracks(playlistId: number, trackIds: number[]): Promise<void> {
    await playlistRemoveTracks(playlistId, trackIds);
    await this.load();
  }

  async moveTrack(playlistId: number, trackId: number, newPosition: number): Promise<void> {
    await playlistMoveTrack(playlistId, trackId, newPosition);
    await this.load();
  }

  setActive(id: number | null): void {
    this.activePlaylistId = id;
  }
}

export const playlistsStore = new PlaylistsStore();
