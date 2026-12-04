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
  DEFAULT_SUBSONIC_SERVER,
  IPC_EVENTS,
  SUBSONIC_MISSING_PASSWORD,
  isValidSubsonicPort,
  listenSubsonicStatus,
  normalizeSubsonicConfig,
  resetMockSubsonic,
  settingsGet,
  settingsSet,
  subsonicServerSet,
  subsonicServerStatus,
  subsonicStatusText,
  validateSubsonicConfig,
  type SubsonicServerConfig,
  type SubsonicServerStatus,
} from './lib/ipc';

declare const process: { cwd: () => string };

function readWorkspaceFile(relPath: string): string {
  return fs.readFileSync(path.resolve(process.cwd(), relPath), 'utf-8') as string;
}

function enableTauri(): void {
  Reflect.set(globalThis, 'window', { __TAURI_INTERNALS__: {} });
}

function disableTauri(): void {
  Reflect.deleteProperty(globalThis, 'window');
}

const ENABLED: SubsonicServerConfig = {
  enabled: true,
  port: 4533,
  bindLan: false,
  username: 'cx',
};

describe('WP49: utilidades puras del servidor Subsonic', () => {
  it('valida puerto y usuario', () => {
    expect(isValidSubsonicPort(4533)).toBe(true);
    expect(isValidSubsonicPort(1024)).toBe(true);
    expect(isValidSubsonicPort(65535)).toBe(true);
    expect(isValidSubsonicPort(80)).toBe(false);
    expect(isValidSubsonicPort(70000)).toBe(false);
    expect(isValidSubsonicPort(4533.5)).toBe(false);
    expect(isValidSubsonicPort(Number.NaN)).toBe(false);
    expect(validateSubsonicConfig(ENABLED)).toBeNull();
    expect(validateSubsonicConfig({ ...ENABLED, username: '   ' })).not.toBeNull();
    expect(validateSubsonicConfig({ ...ENABLED, username: 'x'.repeat(65) })).not.toBeNull();
    expect(validateSubsonicConfig({ ...ENABLED, port: 22 })).not.toBeNull();
  });

  it('completa la configuración con los valores por defecto (apagado, 127.0.0.1)', () => {
    expect(normalizeSubsonicConfig(undefined)).toEqual(DEFAULT_SUBSONIC_SERVER);
    expect(DEFAULT_SUBSONIC_SERVER.enabled).toBe(false);
    expect(DEFAULT_SUBSONIC_SERVER.bindLan).toBe(false);
    expect(normalizeSubsonicConfig({ port: 5000 })).toEqual({
      ...DEFAULT_SUBSONIC_SERVER,
      port: 5000,
    });
  });

  it('describe el estado', () => {
    expect(subsonicStatusText(null)).toBe('Comprobando…');
    const base: SubsonicServerStatus = {
      running: false,
      address: null,
      port: 4533,
      activeStreams: 0,
      error: null,
    };
    expect(subsonicStatusText(base)).toBe('Apagado');
    expect(subsonicStatusText({ ...base, error: 'x' })).toBe('Detenido por un error');
    expect(subsonicStatusText({ ...base, running: true, activeStreams: 1 })).toContain(
      '1 reproducción',
    );
  });
});

describe('WP49: wrappers IPC (modo Tauri)', () => {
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
    await subsonicServerSet(ENABLED, 'secreto');
    expect(invokeMock).toHaveBeenLastCalledWith('subsonic_server_set', {
      config: ENABLED,
      password: 'secreto',
    });
    await subsonicServerSet(ENABLED);
    expect(invokeMock).toHaveBeenLastCalledWith('subsonic_server_set', {
      config: ENABLED,
      password: null,
    });
    await subsonicServerStatus();
    expect(invokeMock).toHaveBeenLastCalledWith('subsonic_server_status');
  });

  it('escucha el evento subsonic://status', async () => {
    const unlisten = vi.fn();
    listenMock.mockResolvedValue(unlisten);
    const cb = vi.fn();
    const result = await listenSubsonicStatus(cb);
    expect(listenMock).toHaveBeenCalledWith('subsonic://status', expect.any(Function));
    expect(IPC_EVENTS.SUBSONIC_STATUS).toBe('subsonic://status');
    expect(result).toBe(unlisten);
    const status: SubsonicServerStatus = {
      running: true,
      address: 'http://127.0.0.1:4533',
      port: 4533,
      activeStreams: 2,
      error: null,
    };
    const handler = listenMock.mock.calls[0][1] as (e: { payload: SubsonicServerStatus }) => void;
    handler({ payload: status });
    expect(cb).toHaveBeenCalledWith(status);
  });
});

describe('WP49: estado mock (navegador, sin puertos)', () => {
  beforeEach(async () => {
    resetMockSubsonic();
    await settingsSet({ ...DEFAULT_SETTINGS });
  });

  it('por defecto está apagado', async () => {
    const status = await subsonicServerStatus();
    expect(status.running).toBe(false);
    expect(status.address).toBeNull();
  });

  it('activar sin contraseña devuelve AUTH_ERROR y no guarda nada', async () => {
    await expect(subsonicServerSet(ENABLED)).rejects.toMatchObject({
      code: 'AUTH_ERROR',
      message: SUBSONIC_MISSING_PASSWORD,
    });
    const settings = await settingsGet();
    expect(settings.subsonicServer?.enabled ?? false).toBe(false);
  });

  it('con contraseña arranca, guarda la configuración y emite el estado', async () => {
    const cb = vi.fn();
    const unlisten = await listenSubsonicStatus(cb);
    const status = await subsonicServerSet({ ...ENABLED, username: '  maucx ' }, 'secreto');
    expect(status.running).toBe(true);
    expect(status.address).toBe('http://127.0.0.1:4533');
    expect(cb).toHaveBeenCalledWith(expect.objectContaining({ running: true }));
    const settings = await settingsGet();
    expect(settings.subsonicServer).toEqual({ ...ENABLED, username: 'maucx' });
    // La contraseña nunca se guarda en Settings.
    expect(JSON.stringify(settings)).not.toContain('secreto');

    // Apagar conserva la contraseña y no deja nada en marcha.
    const off = await subsonicServerSet({ ...ENABLED, enabled: false });
    expect(off.running).toBe(false);
    const again = await subsonicServerSet(ENABLED);
    expect(again.running).toBe(true);
    unlisten();
  });

  it('rechaza un puerto fuera de rango', async () => {
    await expect(subsonicServerSet({ ...ENABLED, port: 80 }, 'x')).rejects.toMatchObject({
      code: 'INVALID_INPUT',
    });
  });
});

describe('WP49: reglas de arquitectura y seguridad', () => {
  const component = readWorkspaceFile('src/lib/components/settings/IntegrationSettings.svelte');
  const server = readWorkspaceFile('src-tauri/src/integrations/subsonic/mod.rs');
  const api = readWorkspaceFile('src-tauri/src/integrations/subsonic/api.rs');

  it('la UI no importa @tauri-apps ni usa colores literales', () => {
    expect(component).not.toMatch(/@tauri-apps\//);
    expect(component).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(component).not.toMatch(/rgba?\(/);
    expect(component).toContain('subsonicServerSet');
    expect(component).toContain('type="password"');
  });

  it('el backend escucha en 127.0.0.1 salvo con bindLan y guarda la contraseña en keyring', () => {
    expect(server).toContain('Ipv4Addr::LOCALHOST');
    expect(server).toMatch(/if config\.bind_lan\s*\{\s*IpAddr::V4\(Ipv4Addr::UNSPECIFIED\)/);
    expect(server).toContain('pub const ACCOUNT_SUBSONIC: &str = "subsonic";');
    expect(server).toContain('MAX_STREAMS: u32 = 4');
    // Solo `scrobble` escribe en la base de datos.
    expect(api.match(/db\s*\.write\(/g)?.length ?? 0).toBe(1);
  });

  it('registra los comandos y el arranque en lib.rs', () => {
    const lib = readWorkspaceFile('src-tauri/src/lib.rs');
    expect(lib).toContain('commands::subsonic::subsonic_server_set');
    expect(lib).toContain('commands::subsonic::subsonic_server_status');
    expect(lib).toContain('integrations::subsonic::init(&app_handle)');
  });
});
