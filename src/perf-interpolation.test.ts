import { describe, expect, it } from 'vitest';

import { playerStore } from './lib/stores';
import { interpolationStepMs } from './lib/stores/player.svelte';

describe('Rendimiento: interpolación de posición sin fotogramas inútiles', () => {
  it('el paso es menor que un píxel en una barra de 4096 px y queda acotado a [16, 100] ms', () => {
    expect(interpolationStepMs(null)).toBe(16);
    expect(interpolationStepMs(0)).toBe(16);
    expect(interpolationStepMs(30_000)).toBe(16);
    const step = interpolationStepMs(214_000);
    expect(step).toBeCloseTo(214_000 / 4096, 5);
    expect(step / 214_000).toBeLessThanOrEqual(1 / 4096);
    expect(interpolationStepMs(2 * 60 * 60 * 1000)).toBe(100);
  });

  it('las peticiones de posición fluida se liberan una sola vez', () => {
    const releaseA = playerStore.requestSmoothPosition();
    const releaseB = playerStore.requestSmoothPosition();
    releaseA();
    releaseA();
    releaseB();
    const releaseC = playerStore.requestSmoothPosition();
    releaseC();
    expect(() => releaseC()).not.toThrow();
  });
});
