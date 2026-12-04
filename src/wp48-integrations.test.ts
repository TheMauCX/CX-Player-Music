import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

const invokeMock = vi.hoisted(() => vi.fn());
const listenMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
  convertFileSrc: (p: string) => p,
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: listenMock,
}));

import {
  DEFAULT_SETTINGS,
  DEFAULT_SHORTCUTS,
  IPC_EVENTS,
  LASTFM_UNAVAILABLE_MESSAGE,
  SHORTCUT_ACTIONS,
  SHORTCUT_ACTION_LABELS,
  acceleratorFromKeyEvent,
  findAcceleratorConflict,
  formatAccelerator,
  isScrobbleUnavailable,
  listenScrobbleStatus,
  resetMockIntegrations,
  scrobbleBeginAuth,
  scrobbleConnect,
  scrobbleDisconnect,
  scrobbleStatus,
  setMockLastfmAvailable,
  settingsSet,
  shortcutsStatus,
  withShortcutBinding,
  type AcceleratorKeyEvent,
  type ScrobbleStatus,
  type ShortcutBinding,
} from './lib/ipc';

declare const process: { cwd: () => string };

function readWorkspaceFile(relPath: string): string {
  return fs.readFileSync(path.resolve(process.cwd(), relPath), 'utf-8') as string;
}

/** El entorno de Vitest es Node: `isTauri()` detecta Tauri por `window.__TAURI_INTERNALS__`. */
function enableTauri(): void {
  Reflect.set(globalThis, 'window', { __TAURI_INTERNALS__: {} });
}

function disableTauri(): void {
  Reflect.deleteProperty(globalThis, 'window');
}

function key(code: string, mods: Partial<AcceleratorKeyEvent> = {}): AcceleratorKeyEvent {
  return {
    key: code,
    code,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    metaKey: false,
    ...mods,
  };
}

describe('WP48: wrappers IPC de integraciones (modo Tauri)', () => {
  beforeEach(() => {
    enableTauri();
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    listenMock.mockReset();
  });

  afterEach(() => {
    disableTauri();
  });

  it('invocan los comandos de §3.1 con sus argumentos', async () => {
    await shortcutsStatus();
    expect(invokeMock).toHaveBeenLastCalledWith('shortcuts_status');

    await scrobbleBeginAuth('lastfm');
    expect(invokeMock).toHaveBeenLastCalledWith('scrobble_begin_auth', { service: 'lastfm' });

    await scrobbleConnect('listenbrainz', 'tok');
    expect(invokeMock).toHaveBeenLastCalledWith('scrobble_connect', {
      service: 'listenbrainz',
      token: 'tok',
    });

    await scrobbleConnect('lastfm');
    expect(invokeMock).toHaveBeenLastCalledWith('scrobble_connect', {
      service: 'lastfm',
      token: null,
    });

    await scrobbleDisconnect('lastfm');
    expect(invokeMock).toHaveBeenLastCalledWith('scrobble_disconnect', { service: 'lastfm' });

    await scrobbleStatus();
    expect(invokeMock).toHaveBeenLastCalledWith('scrobble_status');
  });

  it('escucha el evento scrobble://status', async () => {
    const unlisten = vi.fn();
    listenMock.mockResolvedValue(unlisten);
    const cb = vi.fn();
    const result = await listenScrobbleStatus(cb);
    expect(listenMock).toHaveBeenCalledWith('scrobble://status', expect.any(Function));
    expect(result).toBe(unlisten);

    const status: ScrobbleStatus = {
      service: 'listenbrainz',
      enabled: true,
      connected: true,
      username: 'maucx',
      pending: 2,
      lastError: null,
    };
    const handler = listenMock.mock.calls[0][1] as (e: { payload: ScrobbleStatus }) => void;
    handler({ payload: status });
    expect(cb).toHaveBeenCalledWith(status);
  });
});

describe('WP48: estado mock de integraciones (navegador, sin red)', () => {
  beforeEach(async () => {
    resetMockIntegrations();
    await settingsSet({ ...DEFAULT_SETTINGS });
  });

  it('por defecto todo está desactivado y Last.fm no está disponible', async () => {
    const statuses = await scrobbleStatus();
    expect(statuses.map((s) => s.service)).toEqual(['listenbrainz', 'lastfm']);
    expect(statuses.every((s) => !s.enabled && !s.connected && s.pending === 0)).toBe(true);
    const lastfm = statuses.find((s) => s.service === 'lastfm');
    expect(isScrobbleUnavailable(lastfm)).toBe(true);
    expect(lastfm?.lastError).toBe(LASTFM_UNAVAILABLE_MESSAGE);
    expect(isScrobbleUnavailable(statuses[0])).toBe(false);
    await expect(scrobbleBeginAuth('lastfm')).rejects.toMatchObject({ code: 'AUTH_ERROR' });
    await expect(scrobbleConnect('lastfm')).rejects.toMatchObject({ code: 'AUTH_ERROR' });
  });

  it('los atajos reflejan Settings: inactivos por defecto y registrados al activarlos', async () => {
    let statuses = await shortcutsStatus();
    expect(statuses).toHaveLength(DEFAULT_SHORTCUTS.length);
    expect(statuses.every((s) => !s.registered && s.error === null)).toBe(true);

    await settingsSet({ ...DEFAULT_SETTINGS, globalShortcutsEnabled: true });
    statuses = await shortcutsStatus();
    expect(statuses.every((s) => s.registered)).toBe(true);
  });

  it('conectar ListenBrainz valida el token y emite el estado', async () => {
    const seen: ScrobbleStatus[] = [];
    const off = await listenScrobbleStatus((s) => seen.push(s));
    await expect(scrobbleConnect('listenbrainz', '   ')).rejects.toMatchObject({
      code: 'INVALID_INPUT',
    });
    await expect(scrobbleConnect('listenbrainz', 'invalid')).rejects.toMatchObject({
      code: 'AUTH_ERROR',
    });
    const status = await scrobbleConnect('listenbrainz', 'un-token');
    expect(status.connected).toBe(true);
    expect(status.username).toBe('mock-listenbrainz');
    expect(seen.at(-1)?.connected).toBe(true);

    const after = await scrobbleDisconnect('listenbrainz');
    expect(after.connected).toBe(false);
    expect(seen.at(-1)?.connected).toBe(false);
    off();
  });

  it('con la clave de Last.fm disponible devuelve la URL de autorización', async () => {
    setMockLastfmAvailable(true);
    const start = await scrobbleBeginAuth('lastfm');
    expect(start.authUrl).toMatch(/^https:\/\/www\.last\.fm\/api\/auth\//);
    expect((await scrobbleBeginAuth('listenbrainz')).authUrl).toBeNull();
    const status = await scrobbleConnect('lastfm');
    expect(status.connected).toBe(true);
    expect(isScrobbleUnavailable(status)).toBe(false);
  });
});

describe('WP48: contrato de tipos y utilidades de atajos', () => {
  it('los valores por defecto cumplen §2.13 y §2.7', () => {
    expect(DEFAULT_SHORTCUTS.map((b) => b.accelerator)).toEqual([
      'Ctrl+Alt+Space',
      'Ctrl+Alt+Right',
      'Ctrl+Alt+Left',
      'Ctrl+Alt+Up',
      'Ctrl+Alt+Down',
    ]);
    expect(DEFAULT_SETTINGS.globalShortcutsEnabled).toBe(false);
    expect(DEFAULT_SETTINGS.discordRpc).toBe(false);
    expect(DEFAULT_SETTINGS.scrobbleListenbrainz).toBe(false);
    expect(DEFAULT_SETTINGS.scrobbleLastfm).toBe(false);
    expect(IPC_EVENTS.SCROBBLE_STATUS).toBe('scrobble://status');
  });

  it('los atajos se serializan como JSON con los nombres del contrato', () => {
    const json = JSON.stringify(DEFAULT_SHORTCUTS);
    const back = JSON.parse(json) as ShortcutBinding[];
    expect(back).toEqual([...DEFAULT_SHORTCUTS]);
    expect(back[0]).toEqual({ action: 'toggle', accelerator: 'Ctrl+Alt+Space' });
  });

  it('todas las acciones tienen etiqueta y están en la lista', () => {
    expect(SHORTCUT_ACTIONS).toHaveLength(8);
    for (const action of SHORTCUT_ACTIONS) {
      expect(SHORTCUT_ACTION_LABELS[action].length).toBeGreaterThan(0);
    }
  });

  it('acceleratorFromKeyEvent usa la sintaxis del plugin y exige modificador', () => {
    expect(acceleratorFromKeyEvent(key('Space', { ctrlKey: true, altKey: true }))).toBe(
      'Ctrl+Alt+Space',
    );
    expect(acceleratorFromKeyEvent(key('ArrowRight', { ctrlKey: true, altKey: true }))).toBe(
      'Ctrl+Alt+Right',
    );
    expect(acceleratorFromKeyEvent(key('KeyM', { ctrlKey: true, shiftKey: true }))).toBe(
      'Ctrl+Shift+M',
    );
    expect(acceleratorFromKeyEvent(key('Digit5', { altKey: true }))).toBe('Alt+5');
    expect(acceleratorFromKeyEvent(key('F11', { ctrlKey: true }))).toBe('Ctrl+F11');
    expect(acceleratorFromKeyEvent(key('PageUp', { metaKey: true, altKey: true }))).toBe(
      'Alt+Super+PageUp',
    );
    // Sin modificador, solo modificadores o teclas no soportadas: no hay acelerador.
    expect(acceleratorFromKeyEvent(key('KeyA'))).toBeNull();
    expect(acceleratorFromKeyEvent(key('ControlLeft', { ctrlKey: true }))).toBeNull();
    expect(acceleratorFromKeyEvent(key('Escape', { ctrlKey: true }))).toBeNull();
  });

  it('detecta conflictos y reasigna sin duplicar acciones', () => {
    const bindings = [...DEFAULT_SHORTCUTS];
    expect(findAcceleratorConflict(bindings, 'stop', 'ctrl+alt+space')).toBe('toggle');
    expect(findAcceleratorConflict(bindings, 'toggle', 'Ctrl+Alt+Space')).toBeNull();
    expect(findAcceleratorConflict(bindings, 'stop', 'Ctrl+Alt+S')).toBeNull();

    const added = withShortcutBinding(bindings, 'stop', 'Ctrl+Alt+S');
    expect(added.map((b) => b.action)).toEqual([
      'toggle',
      'next',
      'prev',
      'stop',
      'volumeUp',
      'volumeDown',
    ]);
    const changed = withShortcutBinding(added, 'toggle', 'Ctrl+Alt+P');
    expect(changed.filter((b) => b.action === 'toggle')).toEqual([
      { action: 'toggle', accelerator: 'Ctrl+Alt+P' },
    ]);
    const removed = withShortcutBinding(changed, 'toggle', null);
    expect(removed.some((b) => b.action === 'toggle')).toBe(false);
    // No muta la entrada.
    expect(bindings).toHaveLength(5);
    expect(formatAccelerator('Ctrl+Alt+Space')).toBe('Ctrl + Alt + Space');
  });
});

describe('WP48: reglas del proyecto y de seguridad (comprobaciones estáticas)', () => {
  const componentSource = readWorkspaceFile(
    'src/lib/components/settings/IntegrationSettings.svelte',
  );

  it('el componente usa solo runes de Svelte 5 y no importa @tauri-apps', () => {
    expect(componentSource).not.toMatch(/@tauri-apps/);
    expect(componentSource).not.toMatch(/export\s+let\s/);
    expect(componentSource).not.toMatch(/^\s*\$:\s/m);
    expect(componentSource).not.toMatch(/createEventDispatcher|writable\(|readable\(/);
    expect(componentSource).toMatch(/\$state/);
    expect(componentSource).toMatch(/\$derived/);
    expect(componentSource).toMatch(/\$effect/);
  });

  it('sin colores literales ni animación de box-shadow', () => {
    expect(componentSource).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(componentSource).not.toMatch(/\brgba?\(/);
    expect(componentSource).not.toMatch(/transition[^;]*box-shadow/);
    expect(componentSource).not.toMatch(/@keyframes[^}]*box-shadow/);
  });

  it('avisa de qué datos salen del equipo', () => {
    expect(componentSource).toMatch(/artista/);
    expect(componentSource).toMatch(/almacén de credenciales/);
    expect(componentSource).toMatch(/Discord/);
    expect(componentSource).toMatch(/desactivado por defecto/);
  });

  it('el frontend no persiste credenciales', () => {
    const wrapper = readWorkspaceFile('src/lib/ipc/integrations.ts');
    expect(wrapper).not.toMatch(/localStorage|sessionStorage|indexedDB/);
    expect(componentSource).not.toMatch(/localStorage|sessionStorage|indexedDB/);
  });

  it('las credenciales de aplicación llegan solo por option_env! y nunca están en el repositorio', () => {
    const scrobble = readWorkspaceFile('src-tauri/src/integrations/scrobble.rs');
    const discord = readWorkspaceFile('src-tauri/src/integrations/discord.rs');
    expect(scrobble).toMatch(/option_env!\(\s*"CX_LASTFM_API_KEY"\s*\)/);
    expect(scrobble).toMatch(/option_env!\(\s*"CX_LASTFM_SECRET"\s*\)/);
    expect(discord).toMatch(/option_env!\("CX_DISCORD_CLIENT_ID"\)/);
    // Ninguna asignación literal de esas variables en configuración o scripts versionados.
    for (const file of ['src-tauri/tauri.conf.json', 'package.json', 'src-tauri/Cargo.toml']) {
      const text = readWorkspaceFile(file);
      expect(text).not.toMatch(/CX_LASTFM_(API_KEY|SECRET)\s*[=:]/);
      expect(text).not.toMatch(/CX_DISCORD_CLIENT_ID\s*[=:]/);
    }
  });

  it('el plugin de atajos está registrado, con permiso y con los comandos del contrato', () => {
    const lib = readWorkspaceFile('src-tauri/src/lib.rs');
    expect(lib).toMatch(/tauri_plugin_global_shortcut::Builder::new\(\)\.build\(\)/);
    for (const cmd of [
      'shortcuts_status',
      'scrobble_begin_auth',
      'scrobble_connect',
      'scrobble_disconnect',
      'scrobble_status',
    ]) {
      expect(lib).toContain(`commands::integrations::${cmd}`);
    }
    const caps = JSON.parse(readWorkspaceFile('src-tauri/capabilities/default.json')) as {
      permissions: string[];
    };
    expect(caps.permissions.some((p) => p.startsWith('global-shortcut:'))).toBe(true);
  });

  it('los hooks solo encolan: sin SQLite ni red en hooks.rs', () => {
    const hooks = readWorkspaceFile('src-tauri/src/hooks.rs');
    expect(hooks).toContain('notify_now_playing');
    expect(hooks).toContain('notify_listen_counted');
    expect(hooks).not.toMatch(/reqwest|rusqlite|\.db\./);
  });
});
