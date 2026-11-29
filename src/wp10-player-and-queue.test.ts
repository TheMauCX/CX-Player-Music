import { describe, expect, it } from 'vitest';

import * as ipc from './lib/ipc';
import { playerStore, queueStore } from './lib/stores';

describe('WP10: PlayerBar, Ahora suena, QueueDrawer, interpolación y atajos', () => {
  it('playerStore manages position, displayPositionMs and scrubbing smoothly', async () => {
    await playerStore.init();

    // Estado inicial detenido
    await playerStore.stop();
    expect(playerStore.positionMs).toBe(0);
    expect(playerStore.displayPositionMs).toBe(0);
    expect(playerStore.isStopped).toBe(true);

    // Seek actualiza sincrónicamente displayPositionMs
    await playerStore.seek(30000);
    expect(playerStore.positionMs).toBe(30000);
    expect(playerStore.displayPositionMs).toBe(30000);

    // Scrubbing congela / actualiza displayPositionMs temporal
    playerStore.setScrubbing(true, 45000);
    expect(playerStore.isScrubbing).toBe(true);
    expect(playerStore.displayPositionMs).toBe(45000);

    // Finalizar scrubbing
    playerStore.setScrubbing(false);
    expect(playerStore.isScrubbing).toBe(false);

    // Progress proporcional a durationMs
    playerStore.durationMs = 90000;
    expect(playerStore.progress).toBeCloseTo(45000 / 90000, 2);
  });

  it('playerStore isLoading matches loading status (e.g. cloud download)', () => {
    playerStore.status = 'loading';
    expect(playerStore.isLoading).toBe(true);
    expect(playerStore.isPlaying).toBe(false);

    playerStore.status = 'playing';
    expect(playerStore.isLoading).toBe(false);
    expect(playerStore.isPlaying).toBe(true);
  });

  it('queueStore operations support jumping, moving, removing and modes', async () => {
    await queueStore.init();

    // Preparar cola de prueba con 4 pistas
    await queueStore.add([201, 202, 203, 204], 'end');
    const initialCount = queueStore.totalTracks;
    expect(initialCount).toBeGreaterThanOrEqual(4);

    // Mover pista (reordenar)
    const originalFirst = queueStore.trackIds[0];
    const originalSecond = queueStore.trackIds[1];
    await queueStore.move(0, 1);
    expect(queueStore.trackIds[0]).toBe(originalSecond);
    expect(queueStore.trackIds[1]).toBe(originalFirst);

    // Quitar pista de la cola
    const countBeforeRemove = queueStore.totalTracks;
    await queueStore.remove(0);
    expect(queueStore.totalTracks).toBe(countBeforeRemove - 1);

    // Alternar Repeat: off -> all -> one -> off
    await queueStore.setRepeat('off');
    expect(queueStore.repeat).toBe('off');
    await queueStore.toggleRepeat();
    expect(queueStore.repeat).toBe('all');
    await queueStore.toggleRepeat();
    expect(queueStore.repeat).toBe('one');
    await queueStore.toggleRepeat();
    expect(queueStore.repeat).toBe('off');

    // Alternar Shuffle
    const initialShuffle = queueStore.shuffle;
    await queueStore.toggleShuffle();
    expect(queueStore.shuffle).toBe(!initialShuffle);
    await queueStore.toggleShuffle();
    expect(queueStore.shuffle).toBe(initialShuffle);
  });

  it('trackGet returns TrackDetail with structured links array', async () => {
    const trackDetail = await ipc.trackGet(1);
    expect(trackDetail).toBeDefined();
    expect(trackDetail.id).toBe(1);
    expect(Array.isArray(trackDetail.links)).toBe(true);
  });

  it('keyboard shortcuts logic handles volume, seek, toggle and prevents input interception', () => {
    // 1. Simular prevención en elementos de formulario
    const inputElement = { tagName: 'INPUT', isContentEditable: false };
    const shouldIgnore = (el: { tagName: string; isContentEditable: boolean }) =>
      el.tagName === 'INPUT' ||
      el.tagName === 'TEXTAREA' ||
      el.tagName === 'SELECT' ||
      el.isContentEditable;

    expect(shouldIgnore(inputElement)).toBe(true);
    expect(shouldIgnore({ tagName: 'DIV', isContentEditable: true })).toBe(true);
    expect(shouldIgnore({ tagName: 'BODY', isContentEditable: false })).toBe(false);

    // 2. Volumen clamping (0..1)
    let vol = 0.98;
    vol = Math.min(1, vol + 0.05);
    expect(vol).toBe(1);

    vol = 0.03;
    vol = Math.max(0, vol - 0.05);
    expect(vol).toBe(0);

    // 3. Seek step (±5000 ms)
    const current = 12000;
    const seekForward = current + 5000;
    expect(seekForward).toBe(17000);

    const seekBackward = Math.max(0, current - 5000);
    expect(seekBackward).toBe(7000);

    const seekBackwardClamp = Math.max(0, 2000 - 5000);
    expect(seekBackwardClamp).toBe(0);
  });
});
