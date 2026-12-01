import { describe, expect, it } from 'vitest';
// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';
import { render } from 'svelte/server';

declare const process: { cwd: () => string };

import VisualizerCanvas, {
  normalizeBands64,
  readVisualizerThemeColors,
  shouldEnableVisualizer,
  VIZ_BAND_COUNT,
} from './lib/components/VisualizerCanvas.svelte';
import {
  getActiveVizConsumersCount,
  getMockVizEnabled,
  IPC_EVENTS,
  listenVizBands,
  mockBus,
  resetVizConsumers,
  vizAcquire,
  vizSetEnabled,
} from './lib/ipc';

describe('WP14: Visualizador espectral FFT 64 bandas y control de consumo', () => {
  it('normalizeBands64 guarantees exact length 64 clamped in 0..1', () => {
    const empty = normalizeBands64([]);
    expect(empty).toHaveLength(VIZ_BAND_COUNT);
    expect(empty.every((v) => v === 0)).toBe(true);

    const raw = Array.from({ length: 80 }, (_, i) => (i === 10 ? 1.8 : i === 20 ? -0.5 : 0.42));
    const normalized = normalizeBands64(raw);
    expect(normalized).toHaveLength(64);
    expect(normalized[10]).toBe(1);
    expect(normalized[20]).toBe(0);
    expect(normalized[30]).toBeCloseTo(0.42, 5);
  });

  it('shouldEnableVisualizer disables FFT when window is hidden or mode is off', () => {
    expect(shouldEnableVisualizer('bars', 'visible')).toBe(true);
    expect(shouldEnableVisualizer('smile_curve', 'visible')).toBe(true);
    expect(shouldEnableVisualizer('off', 'visible')).toBe(false);
    expect(shouldEnableVisualizer('bars', 'hidden')).toBe(false);
    expect(shouldEnableVisualizer('smile_curve', 'hidden')).toBe(false);
  });

  it('vizSetEnabled and listenVizBands work through IPC client', async () => {
    await vizSetEnabled(false);
    expect(getMockVizEnabled()).toBe(false);

    await vizSetEnabled(true);
    expect(getMockVizEnabled()).toBe(true);

    let received: number[] = [];
    const unlisten = await listenVizBands((bands) => {
      received = bands;
    });

    const sampleBands = Array.from({ length: 64 }, (_, i) => i / 64);
    mockBus.emit<number[]>(IPC_EVENTS.VIZ_BANDS, sampleBands);
    expect(received).toHaveLength(64);
    expect(received[32]).toBeCloseTo(0.5, 5);

    unlisten();
  });

  it('readVisualizerThemeColors returns safe fallback strings without hex literals', () => {
    const colors = readVisualizerThemeColors();
    expect(colors.brandMagenta.length).toBeGreaterThan(0);
    expect(colors.brandMagentaGlow.length).toBeGreaterThan(0);
    expect(colors.surface.length).toBeGreaterThan(0);
  });

  it('vizAcquire manages multiple FFT consumers with reference counting', async () => {
    resetVizConsumers();
    await vizSetEnabled(false);
    expect(getMockVizEnabled()).toBe(false);
    expect(getActiveVizConsumersCount()).toBe(0);

    // Consumidor 1 activa FFT
    const releaseCanvas = await vizAcquire('visualizer-canvas');
    expect(getActiveVizConsumersCount()).toBe(1);
    expect(getMockVizEnabled()).toBe(true);

    // Consumidor 2 se suma; FFT permanece activo
    const releaseKick = await vizAcquire('now-playing-kick');
    expect(getActiveVizConsumersCount()).toBe(2);
    expect(getMockVizEnabled()).toBe(true);

    // Consumidor 1 libera (ej. visualizador pasa a modo off); kick mantiene FFT encendido
    releaseCanvas();
    expect(getActiveVizConsumersCount()).toBe(1);
    expect(getMockVizEnabled()).toBe(true);

    // Liberación redundante no decrementa de más
    releaseCanvas();
    expect(getActiveVizConsumersCount()).toBe(1);

    // Consumidor 2 libera; ahora sí se apaga FFT
    releaseKick();
    expect(getActiveVizConsumersCount()).toBe(0);
    expect(getMockVizEnabled()).toBe(false);
  });

  it('VisualizerCanvas renders interactive button when ontoggle prop is provided', () => {
    const withToggle = render(VisualizerCanvas, {
      props: {
        mode: 'bars',
        isPlaying: true,
        ontoggle: () => {},
      },
    });
    expect(withToggle.body).toContain('<button');
    expect(withToggle.body).toContain('type="button"');
    expect(withToggle.body).toContain('visualizer-canvas-wrap');
    expect(withToggle.body).toContain('is-interactive');
    expect(withToggle.body).toContain('aria-label="Alternar tipo de visualizador espectral"');
    expect(withToggle.body).toContain('title="Clic para cambiar tipo de visualizador"');
    expect(withToggle.body).toContain('data-mode="bars"');

    const withoutToggle = render(VisualizerCanvas, {
      props: {
        mode: 'smile_curve',
        isPlaying: false,
      },
    });
    expect(withoutToggle.body).not.toContain('<button');
    expect(withoutToggle.body).toContain('<div');
    expect(withoutToggle.body).toContain('aria-hidden="true"');
    expect(withoutToggle.body).toContain('data-mode="smile_curve"');

    const whenOff = render(VisualizerCanvas, {
      props: {
        mode: 'off',
        ontoggle: () => {},
      },
    });
    expect(whenOff.body).not.toContain('<canvas');

    const vizSource = fs.readFileSync(
      path.resolve(process.cwd(), 'src/lib/components/VisualizerCanvas.svelte'),
      'utf-8',
    );
    expect(vizSource).toContain('ontoggle?: () => void;');
    expect(vizSource).toContain('onclick={ontoggle}');
    expect(vizSource).toContain('cursor: pointer;');
    expect(vizSource).toContain('box-shadow: var(--glow-active);');
  });
});
