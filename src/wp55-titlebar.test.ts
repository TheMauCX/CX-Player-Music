import { afterEach, describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

import {
  listenWindowResized,
  windowClose,
  windowIsMaximized,
  windowMinimize,
  windowToggleMaximize,
} from './lib/ipc';

declare const process: { cwd: () => string };

const ROOT = process.cwd();
const HASH = String.fromCharCode(35);

function read(relPath: string): string {
  return fs.readFileSync(path.resolve(ROOT, relPath), 'utf-8').replace(/\r\n/g, '\n');
}

describe('WP55 · Barra de título integrada (Opción 1)', () => {
  afterEach(async () => {
    if (await windowIsMaximized()) {
      await windowToggleMaximize();
    }
  });

  it('desactiva las decoraciones nativas en tauri.conf.json manteniendo resizable y otorga permisos en capabilities', () => {
    const tauriConf = JSON.parse(read('src-tauri/tauri.conf.json')) as {
      app: { windows: Array<{ label: string; decorations?: boolean; resizable?: boolean }> };
    };
    const mainWin = tauriConf.app.windows.find((w) => w.label === 'main');
    expect(mainWin).toBeDefined();
    expect(mainWin?.decorations).toBe(false);
    expect(mainWin?.resizable).toBe(true);

    const caps = JSON.parse(read('src-tauri/capabilities/default.json')) as {
      permissions: string[];
    };
    for (const perm of [
      'core:window:allow-minimize',
      'core:window:allow-toggle-maximize',
      'core:window:allow-close',
      'core:window:allow-start-dragging',
    ]) {
      expect(caps.permissions, perm).toContain(perm);
    }

    const rustLib = read('src-tauri/src/lib.rs');
    expect(rustLib).toContain('StateFlags::DECORATIONS');
    expect(rustLib).toContain('set_decorations(false)');
  });

  it('el módulo IPC window.ts funciona en modo navegador/mock y notifica cambios de tamaño', async () => {
    let resizedCalls = 0;
    const unlisten = await listenWindowResized(() => {
      resizedCalls += 1;
    });

    const initial = await windowIsMaximized();
    expect(initial).toBe(false);

    const toggled = await windowToggleMaximize();
    expect(toggled).toBe(true);
    expect(await windowIsMaximized()).toBe(true);
    expect(resizedCalls).toBe(1);

    await expect(windowMinimize()).resolves.toBeUndefined();
    await expect(windowClose()).resolves.toBeUndefined();

    unlisten();
    await windowToggleMaximize();
    expect(resizedCalls).toBe(1);
  });

  it('integra WindowControls y data-tauri-drag-region en TopBar, NowPlayingView, Showcase y MiniPlayerView', () => {
    const topBar = read('src/lib/components/TopBar.svelte');
    expect(topBar).toContain('data-tauri-drag-region');
    expect(topBar).toContain('<WindowControls');

    const nowPlaying = read('src/views/NowPlayingView.svelte');
    expect(nowPlaying).toContain('data-tauri-drag-region');
    expect(nowPlaying).toContain('<WindowControls');

    const app = read('src/App.svelte');
    expect(app).toContain('showcase-nav-bar" data-tauri-drag-region');
    expect(app).toContain('<WindowControls');

    const mini = read('src/views/MiniPlayerView.svelte');
    expect(mini).toContain('data-tauri-drag-region');
    expect(mini).toContain('windowClose');
  });

  it('WindowControls.svelte cumple diseño multi-tema sin colores literales ni @tauri-apps directo', () => {
    const controls = read('src/lib/components/WindowControls.svelte');
    expect(controls).not.toMatch(/from\s+['"]@tauri-apps\//);
    expect(controls).toContain("[data-style='retro-jp']");
    expect(controls).toContain("[data-style='bw']");
    const hex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b');
    expect(hex.test(controls)).toBe(false);
    expect(/\b(?:rgba?|hsla?)\(\s*\d+/i.test(controls)).toBe(false);
  });
});
