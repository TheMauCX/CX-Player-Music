/**
 * Store reactivo de la cola de reproducción (Svelte 5 runes).
 */

import {
  listenQueueChanged,
  queueAdd,
  queueGet,
  queueMove,
  queueRemove,
  queueSetRepeat,
  queueSetRepeatN,
  queueSetShuffle,
} from '../ipc';
import type { QueueAddMode, QueueState, RepeatMode } from '../ipc';

export class QueueStore {
  trackIds = $state<number[]>([]);
  originalTrackIds = $state<number[]>([]);
  currentIndex = $state<number | null>(null);
  repeat = $state<RepeatMode>('off');
  shuffle = $state<boolean>(false);
  /** v3: repeticiones restantes de la pista actual (`null` = desactivado). */
  repeatN = $state<number | null>(null);
  /** v3: índice de la última pista insertada con `next`/`afterLastInserted`. */
  lastInsertedIndex = $state<number | null>(null);

  private unlistenQueue: (() => void) | null = null;
  private initialized = false;

  get currentTrackId(): number | null {
    if (
      this.currentIndex === null ||
      this.currentIndex < 0 ||
      this.currentIndex >= this.trackIds.length
    ) {
      return null;
    }
    return this.trackIds[this.currentIndex];
  }

  get totalTracks(): number {
    return this.trackIds.length;
  }

  get isEmpty(): boolean {
    return this.trackIds.length === 0;
  }

  get hasNext(): boolean {
    if (this.currentIndex === null) return false;
    if (this.repeat === 'all') return this.trackIds.length > 0;
    return this.currentIndex + 1 < this.trackIds.length;
  }

  get hasPrev(): boolean {
    if (this.currentIndex === null) return false;
    return this.currentIndex > 0 || this.repeat === 'all';
  }

  async init(): Promise<void> {
    if (this.initialized) return;
    this.initialized = true;

    try {
      const state = await queueGet();
      this.syncState(state);
    } catch {
      // Ignora error inicial en tests
    }

    this.unlistenQueue = await listenQueueChanged((state: QueueState) => {
      this.syncState(state);
    });
  }

  destroy(): void {
    if (this.unlistenQueue) {
      this.unlistenQueue();
      this.unlistenQueue = null;
    }
    this.initialized = false;
  }

  private syncState(state: QueueState): void {
    this.trackIds = [...state.trackIds];
    this.originalTrackIds = [...state.originalTrackIds];
    this.currentIndex = state.currentIndex;
    this.repeat = state.repeat;
    this.shuffle = state.shuffle;
    // Una cola guardada con v2 no trae estos campos: se leen como "desactivado".
    this.repeatN = state.repeatN ?? null;
    this.lastInsertedIndex = state.lastInsertedIndex ?? null;
  }

  async refresh(): Promise<void> {
    const state = await queueGet();
    this.syncState(state);
  }

  async add(trackIds: number[], mode: QueueAddMode): Promise<void> {
    const state = await queueAdd(trackIds, mode);
    this.syncState(state);
  }

  async remove(index: number): Promise<void> {
    const state = await queueRemove(index);
    this.syncState(state);
  }

  async move(from: number, to: number): Promise<void> {
    const state = await queueMove(from, to);
    this.syncState(state);
  }

  async setRepeat(mode: RepeatMode): Promise<void> {
    const state = await queueSetRepeat(mode);
    this.syncState(state);
  }

  /** Repite `count` veces más la pista actual (1..99); `null` lo desactiva. */
  async setRepeatN(count: number | null): Promise<void> {
    const state = await queueSetRepeatN(count);
    this.syncState(state);
  }

  /** Inserta tras lo último insertado con `next`/`afterLastInserted` (o tras la actual). */
  async addAfterLastInserted(trackIds: number[]): Promise<void> {
    await this.add(trackIds, 'afterLastInserted');
  }

  async toggleRepeat(): Promise<void> {
    const nextMode: RepeatMode =
      this.repeat === 'off' ? 'all' : this.repeat === 'all' ? 'one' : 'off';
    await this.setRepeat(nextMode);
  }

  async setShuffle(enabled: boolean): Promise<void> {
    const state = await queueSetShuffle(enabled);
    this.syncState(state);
  }

  async toggleShuffle(): Promise<void> {
    await this.setShuffle(!this.shuffle);
  }
}

export const queueStore = new QueueStore();
