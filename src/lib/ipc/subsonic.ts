/**
 * Wrappers IPC v3 del servidor Subsonic integrado (`docs/contracts/ipc.md` §2.13, §3.1 y §4).
 * Fuera de Tauri (navegador/Vitest) usan un estado mock en memoria y no abren ningún puerto.
 *
 * La contraseña solo viaja hacia Rust al guardarla (se guarda en el almacén de credenciales del
 * sistema) y nunca se devuelve ni se guarda en el frontend.
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { isTauri, mockBus, settingsGet, settingsSet } from './client';
import {
  DEFAULT_SUBSONIC_SERVER,
  IPC_EVENTS,
  type SubsonicServerConfig,
  type SubsonicServerStatus,
} from './types';

// ---------------------------------------------------------------------------
// Utilidades puras
// ---------------------------------------------------------------------------

export const SUBSONIC_MIN_PORT = 1024;
export const SUBSONIC_MAX_PORT = 65535;
export const SUBSONIC_MAX_USERNAME = 64;

/** Mensaje de error cuando se activa sin contraseña (coincide con el backend). */
export const SUBSONIC_MISSING_PASSWORD =
  'Define una contraseña para el servidor Subsonic antes de activarlo.';

/** `true` si `port` es un entero dentro de 1024..65535. */
export function isValidSubsonicPort(port: number): boolean {
  return Number.isInteger(port) && port >= SUBSONIC_MIN_PORT && port <= SUBSONIC_MAX_PORT;
}

/** Valida la configuración; devuelve un mensaje de error o `null`. */
export function validateSubsonicConfig(config: SubsonicServerConfig): string | null {
  if (!isValidSubsonicPort(config.port)) {
    return `El puerto debe estar entre ${SUBSONIC_MIN_PORT} y ${SUBSONIC_MAX_PORT}.`;
  }
  const user = config.username.trim();
  if (user.length === 0 || user.length > SUBSONIC_MAX_USERNAME) {
    return `El usuario debe tener entre 1 y ${SUBSONIC_MAX_USERNAME} caracteres.`;
  }
  return null;
}

/** Completa una configuración parcial con los valores por defecto. */
export function normalizeSubsonicConfig(
  config: Partial<SubsonicServerConfig> | null | undefined,
): SubsonicServerConfig {
  return { ...DEFAULT_SUBSONIC_SERVER, ...(config ?? {}) };
}

/** Texto de estado para la interfaz. */
export function subsonicStatusText(status: SubsonicServerStatus | null): string {
  if (status === null) return 'Comprobando…';
  if (status.running) {
    const streams =
      status.activeStreams === 1 ? '1 reproducción' : `${status.activeStreams} reproducciones`;
    return `En marcha · ${streams} en curso`;
  }
  if (status.error) return 'Detenido por un error';
  return 'Apagado';
}

// ---------------------------------------------------------------------------
// Estado mock (navegador / Vitest)
// ---------------------------------------------------------------------------

let mockHasPassword = false;
let mockStatus: SubsonicServerStatus = freshMockStatus();

function freshMockStatus(): SubsonicServerStatus {
  return {
    running: false,
    address: null,
    port: DEFAULT_SUBSONIC_SERVER.port,
    activeStreams: 0,
    error: null,
  };
}

/** Restablece el estado mock del servidor Subsonic (tests). */
export function resetMockSubsonic(): void {
  mockHasPassword = false;
  mockStatus = freshMockStatus();
}

async function mockSet(
  config: SubsonicServerConfig,
  password: string | null | undefined,
): Promise<SubsonicServerStatus> {
  const normalized = { ...config, username: config.username.trim() };
  const invalid = validateSubsonicConfig(normalized);
  if (invalid !== null) throw { code: 'INVALID_INPUT', message: invalid };
  if (password !== undefined && password !== null) mockHasPassword = password.length > 0;
  if (normalized.enabled && !mockHasPassword) {
    throw { code: 'AUTH_ERROR', message: SUBSONIC_MISSING_PASSWORD };
  }
  const settings = await settingsGet();
  await settingsSet({ ...settings, subsonicServer: normalized });
  const host = normalized.bindLan ? '192.168.1.20' : '127.0.0.1';
  mockStatus = {
    running: normalized.enabled,
    address: normalized.enabled ? `http://${host}:${normalized.port}` : null,
    port: normalized.port,
    activeStreams: 0,
    error: null,
  };
  mockBus.emit<SubsonicServerStatus>(IPC_EVENTS.SUBSONIC_STATUS, { ...mockStatus });
  return { ...mockStatus };
}

// ---------------------------------------------------------------------------
// Comandos y eventos
// ---------------------------------------------------------------------------

/**
 * Guarda la configuración y arranca o detiene el servidor.
 * `password`: `undefined`/`null` conserva la actual; `''` la borra; otro valor la reemplaza.
 */
export async function subsonicServerSet(
  config: SubsonicServerConfig,
  password?: string | null,
): Promise<SubsonicServerStatus> {
  if (!isTauri()) return mockSet(config, password);
  return invoke<SubsonicServerStatus>('subsonic_server_set', {
    config,
    password: password ?? null,
  });
}

export async function subsonicServerStatus(): Promise<SubsonicServerStatus> {
  if (!isTauri()) return { ...mockStatus };
  return invoke<SubsonicServerStatus>('subsonic_server_status');
}

export async function listenSubsonicStatus(
  cb: (status: SubsonicServerStatus) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<SubsonicServerStatus>(IPC_EVENTS.SUBSONIC_STATUS, cb);
  }
  return listen<SubsonicServerStatus>(IPC_EVENTS.SUBSONIC_STATUS, (e) => cb(e.payload));
}
