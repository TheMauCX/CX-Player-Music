/**
 * Controles nativos de ventana para barra de título integrada (`decorations: false`).
 * Aislado en `src/lib/ipc/` cumpliendo la frontera IPC de `AGENTS.md`.
 */

import { getCurrentWindow } from '@tauri-apps/api/window';

function isTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

let mockMaximized = false;
const mockResizeListeners = new Set<() => void>();

export async function windowIsMaximized(): Promise<boolean> {
  if (!isTauri()) {
    return mockMaximized;
  }
  return getCurrentWindow().isMaximized();
}

export async function windowMinimize(): Promise<void> {
  if (!isTauri()) {
    return;
  }
  await getCurrentWindow().minimize();
}

export async function windowToggleMaximize(): Promise<boolean> {
  if (!isTauri()) {
    mockMaximized = !mockMaximized;
    for (const listener of mockResizeListeners) {
      listener();
    }
    return mockMaximized;
  }
  const win = getCurrentWindow();
  await win.toggleMaximize();
  return win.isMaximized();
}

export async function windowClose(): Promise<void> {
  if (!isTauri()) {
    return;
  }
  await getCurrentWindow().close();
}

export async function windowShow(): Promise<void> {
  if (!isTauri()) {
    return;
  }
  await getCurrentWindow().show();
}

export async function listenWindowResized(callback: () => void): Promise<() => void> {
  if (!isTauri()) {
    mockResizeListeners.add(callback);
    const onBrowserResize = () => callback();
    if (typeof window !== 'undefined') {
      window.addEventListener('resize', onBrowserResize);
    }
    return () => {
      mockResizeListeners.delete(callback);
      if (typeof window !== 'undefined') {
        window.removeEventListener('resize', onBrowserResize);
      }
    };
  }
  const unlisten = await getCurrentWindow().onResized(() => {
    callback();
  });
  return unlisten;
}
