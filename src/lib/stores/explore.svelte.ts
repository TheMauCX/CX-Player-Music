/**
 * Store en memoria para conservar la búsqueda, resultados y navegación de Explorar Online
 * al cambiar a "Ahora suena" u otras vistas y volver.
 */

import type { OnlineSearchResult, OnlineTrack } from '../ipc/types';

export type ExploreFilter = 'all' | 'songs' | 'albums' | 'artists';

export class ExploreStore {
  query = $state('');
  filter = $state<ExploreFilter>('all');
  results = $state<OnlineSearchResult | null>(null);
  feedHeading = $state<string | null>(null);
  activeAlbum = $state<{ title: string; artist: string; tracks: OnlineTrack[] } | null>(null);
  activeArtist = $state<{ name: string; data: OnlineSearchResult } | null>(null);
  notice = $state<string | null>(null);
  errorMsg = $state<string | null>(null);
  loadedInitial = $state(false);
  /** Cola de reproducción online activa (resultados de búsqueda, álbum o artista). */
  onlineQueue = $state<OnlineTrack[]>([]);
  onlineQueueIndex = $state<number>(-1);

  setOnlineQueue(tracks: OnlineTrack[], index: number): void {
    this.onlineQueue = [...tracks];
    this.onlineQueueIndex = index >= 0 && index < tracks.length ? index : -1;
  }

  removeFromOnlineQueue(index: number): void {
    if (index < 0 || index >= this.onlineQueue.length) return;
    const next = [...this.onlineQueue];
    next.splice(index, 1);
    this.onlineQueue = next;
    if (next.length === 0) {
      this.onlineQueueIndex = -1;
    } else if (index < this.onlineQueueIndex) {
      this.onlineQueueIndex -= 1;
    } else if (index === this.onlineQueueIndex) {
      this.onlineQueueIndex = Math.min(index, next.length - 1);
    }
  }

  moveOnlineQueueItem(from: number, to: number): void {
    if (
      from === to ||
      from < 0 ||
      to < 0 ||
      from >= this.onlineQueue.length ||
      to >= this.onlineQueue.length
    ) {
      return;
    }
    const next = [...this.onlineQueue];
    const [moved] = next.splice(from, 1);
    next.splice(to, 0, moved);
    this.onlineQueue = next;
    if (this.onlineQueueIndex === from) {
      this.onlineQueueIndex = to;
    } else if (from < this.onlineQueueIndex && to >= this.onlineQueueIndex) {
      this.onlineQueueIndex -= 1;
    } else if (from > this.onlineQueueIndex && to <= this.onlineQueueIndex) {
      this.onlineQueueIndex += 1;
    }
  }

  peekAdjacent(delta: 1 | -1): { track: OnlineTrack; index: number } | null {
    if (this.onlineQueue.length === 0 || this.onlineQueueIndex < 0) return null;
    const nextIdx = this.onlineQueueIndex + delta;
    if (nextIdx < 0 || nextIdx >= this.onlineQueue.length) return null;
    return { track: this.onlineQueue[nextIdx], index: nextIdx };
  }

  reset(): void {
    this.query = '';
    this.filter = 'all';
    this.results = null;
    this.feedHeading = null;
    this.activeAlbum = null;
    this.activeArtist = null;
    this.notice = null;
    this.errorMsg = null;
    this.loadedInitial = false;
    this.onlineQueue = [];
    this.onlineQueueIndex = -1;
  }
}

export const exploreStore = new ExploreStore();
