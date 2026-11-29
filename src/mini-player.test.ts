import { describe, expect, it, vi } from 'vitest';
// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';
import { IPC_EVENTS, listenEnterMiniMode, listenExitMiniMode, mockBus } from './lib/ipc';

declare const process: { cwd: () => string };

type AppView = 'library' | 'now-playing' | 'mini-player' | 'settings' | 'showcase';
type NormalView = Exclude<AppView, 'mini-player'>;

/**
 * Réplica pura del coordinador de modo mini de `App.svelte` para verificar que:
 * - Los eventos originados en el backend no disparan llamadas IPC redundantes.
 * - Las navegaciones desde la UI invocan `setMiniMode` una única vez por transición real.
 * - Se restaura la vista anterior al salir del mini-player.
 */
function createMiniModeCoordinator(
  setMiniMode: (enabled: boolean, alwaysOnTop: boolean) => void,
  alwaysOnTop = true,
) {
  let activeView: AppView = 'library';
  let viewBeforeMini: NormalView = 'library';
  let windowInMiniMode = false;

  function syncWindowMiniMode(targetMini: boolean) {
    if (windowInMiniMode === targetMini) return;
    windowInMiniMode = targetMini;
    setMiniMode(targetMini, targetMini ? alwaysOnTop : false);
  }

  return {
    get activeView() {
      return activeView;
    },
    get viewBeforeMini() {
      return viewBeforeMini;
    },
    get windowInMiniMode() {
      return windowInMiniMode;
    },
    navigateFromUi(view: AppView) {
      if (view === 'mini-player' && activeView !== 'mini-player') {
        viewBeforeMini = activeView;
      }
      activeView = view;
      syncWindowMiniMode(activeView === 'mini-player');
    },
    closeMiniFromUi() {
      if (activeView === 'mini-player') {
        activeView = viewBeforeMini;
        syncWindowMiniMode(false);
      }
    },
    onBackendEnterMini() {
      windowInMiniMode = true;
      if (activeView !== 'mini-player') {
        viewBeforeMini = activeView;
      }
      activeView = 'mini-player';
      syncWindowMiniMode(true);
    },
    onBackendExitMini() {
      windowInMiniMode = false;
      if (activeView === 'mini-player') {
        activeView = viewBeforeMini;
      }
      syncWindowMiniMode(false);
    },
  };
}

describe('Mini-player: Eventos de transición y salida de modo mini', () => {
  it('listenExitMiniMode registra callback y reacciona al evento EXIT_MINI_MODE', async () => {
    let exited = 0;
    const unlisten = await listenExitMiniMode(() => {
      exited += 1;
    });

    expect(exited).toBe(0);
    mockBus.emit<void>(IPC_EVENTS.EXIT_MINI_MODE, undefined);
    expect(exited).toBe(1);

    mockBus.emit<void>(IPC_EVENTS.EXIT_MINI_MODE, undefined);
    expect(exited).toBe(2);

    unlisten();
    mockBus.emit<void>(IPC_EVENTS.EXIT_MINI_MODE, undefined);
    expect(exited).toBe(2);
  });

  it('listenEnterMiniMode registra callback y reacciona al evento ENTER_MINI_MODE', async () => {
    let entered = 0;
    const unlisten = await listenEnterMiniMode(() => {
      entered += 1;
    });

    expect(entered).toBe(0);
    mockBus.emit<void>(IPC_EVENTS.ENTER_MINI_MODE, undefined);
    expect(entered).toBe(1);

    unlisten();
    mockBus.emit<void>(IPC_EVENTS.ENTER_MINI_MODE, undefined);
    expect(entered).toBe(1);
  });

  it('restauración lógica de vista previa al salir del mini-player', () => {
    const spy = vi.fn();
    const coord = createMiniModeCoordinator(spy);

    // Caso 1: entrar desde 'now-playing' vía evento de backend (minimizar)
    coord.navigateFromUi('now-playing');
    coord.onBackendEnterMini();
    expect(coord.activeView).toBe('mini-player');
    expect(coord.viewBeforeMini).toBe('now-playing');
    // El backend ya redimensionó la ventana: cero llamadas redundantes a windowSetMiniMode
    expect(spy).not.toHaveBeenCalled();

    coord.onBackendExitMini();
    expect(coord.activeView).toBe('now-playing');
    expect(spy).not.toHaveBeenCalled();

    // Caso 2: entrar desde 'settings' vía botón de UI y cerrar vía UI
    coord.navigateFromUi('settings');
    coord.navigateFromUi('mini-player');
    expect(coord.activeView).toBe('mini-player');
    expect(coord.viewBeforeMini).toBe('settings');
    expect(spy).toHaveBeenCalledTimes(1);
    expect(spy).toHaveBeenLastCalledWith(true, true);

    // Navegación repetida a mini-player es idempotente
    coord.navigateFromUi('mini-player');
    expect(spy).toHaveBeenCalledTimes(1);

    coord.closeMiniFromUi();
    expect(coord.activeView).toBe('settings');
    expect(spy).toHaveBeenCalledTimes(2);
    expect(spy).toHaveBeenLastCalledWith(false, false);
  });

  it('combinación mixta: entrar desde backend y salir desde UI (o viceversa) sin llamadas duplicadas', () => {
    const spy = vi.fn();
    const coord = createMiniModeCoordinator(spy, false);

    // Minimizar nativo -> cerrar con botón expandir de la UI
    coord.onBackendEnterMini();
    expect(coord.windowInMiniMode).toBe(true);
    expect(spy).not.toHaveBeenCalled();

    coord.closeMiniFromUi();
    expect(coord.activeView).toBe('library');
    expect(coord.windowInMiniMode).toBe(false);
    expect(spy).toHaveBeenCalledTimes(1);
    expect(spy).toHaveBeenLastCalledWith(false, false);

    // Abrir mini desde UI -> maximizar nativo desde backend
    coord.navigateFromUi('mini-player');
    expect(spy).toHaveBeenCalledTimes(2);
    expect(spy).toHaveBeenLastCalledWith(true, false);

    coord.onBackendExitMini();
    expect(coord.activeView).toBe('library');
    expect(coord.windowInMiniMode).toBe(false);
    // El backend ya restauró la ventana: no se vuelve a invocar IPC
    expect(spy).toHaveBeenCalledTimes(2);
  });

  it('arquitectura sin carreras: App.svelte centraliza windowSetMiniMode y usa fade por opacity', () => {
    const rootDir = process.cwd();
    const appSource = fs.readFileSync(path.resolve(rootDir, 'src/App.svelte'), 'utf-8');
    const miniSource = fs.readFileSync(
      path.resolve(rootDir, 'src/views/MiniPlayerView.svelte'),
      'utf-8',
    );

    // MiniPlayerView no debe invocar windowSetMiniMode ni tener $effect de redimensionamiento
    expect(miniSource).not.toContain('windowSetMiniMode');
    expect(miniSource).not.toContain('$effect(');

    // App.svelte centraliza la sincronización con guarda de estado del backend
    expect(appSource).toContain('windowSetMiniMode');
    expect(appSource).toContain('windowInMiniMode');

    // Transiciones limpias por opacity sin scale() ni box-shadow animado, respetando reduced-motion
    expect(miniSource).toContain('opacity: 0');
    expect(miniSource).toContain('prefers-reduced-motion: reduce');
    expect(miniSource).not.toMatch(/scale\(/);

    expect(appSource).toContain('opacity: 0');
    expect(appSource).toContain('prefers-reduced-motion: reduce');
    expect(appSource).not.toMatch(/scale\(/);
  });
});
