/**
 * Wrappers IPC v3 de integraciones: atajos globales y scrobbling (`docs/contracts/ipc.md`
 * §2.13, §3.1 y §4). Fuera de Tauri (navegador/Vitest) usan un estado mock en memoria y no
 * hacen ninguna petición.
 *
 * Las credenciales (token de ListenBrainz, sesión de Last.fm) solo viajan hacia Rust al conectar
 * y nunca se guardan en el frontend.
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { isTauri, mockBus, settingsGet } from './client';
import {
  DEFAULT_SHORTCUTS,
  IPC_EVENTS,
  type ScrobbleAuthStart,
  type ScrobbleService,
  type ScrobbleStatus,
  type ShortcutAction,
  type ShortcutBinding,
  type ShortcutStatus,
} from './types';

// ---------------------------------------------------------------------------
// Utilidades puras (atajos)
// ---------------------------------------------------------------------------

/** Acciones asignables, en el orden en que se muestran. */
export const SHORTCUT_ACTIONS: readonly ShortcutAction[] = [
  'toggle',
  'next',
  'prev',
  'stop',
  'volumeUp',
  'volumeDown',
  'toggleFavorite',
  'toggleMiniPlayer',
];

export const SHORTCUT_ACTION_LABELS: Record<ShortcutAction, string> = {
  toggle: 'Reproducir / Pausa',
  next: 'Pista siguiente',
  prev: 'Pista anterior',
  stop: 'Detener',
  volumeUp: 'Subir volumen',
  volumeDown: 'Bajar volumen',
  toggleFavorite: 'Marcar como favorita',
  toggleMiniPlayer: 'Mini reproductor',
};

/** Subconjunto de `KeyboardEvent` que usa [`acceleratorFromKeyEvent`]. */
export interface AcceleratorKeyEvent {
  key: string;
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

const NAMED_KEYS: Record<string, string> = {
  Space: 'Space',
  Enter: 'Enter',
  Tab: 'Tab',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
  Insert: 'Insert',
  Delete: 'Delete',
  Backspace: 'Backspace',
};

function mainKeyName(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  return NAMED_KEYS[code] ?? null;
}

/**
 * Convierte una pulsación en un acelerador con la sintaxis de `tauri-plugin-global-shortcut`
 * (`"Ctrl+Alt+Space"`). Devuelve `null` si solo hay modificadores, si la tecla no es válida o
 * si no hay ningún modificador (un atajo global sin modificador secuestraría la tecla).
 */
export function acceleratorFromKeyEvent(ev: AcceleratorKeyEvent): string | null {
  const key = mainKeyName(ev.code);
  if (key === null) return null;
  const modifiers: string[] = [];
  if (ev.ctrlKey) modifiers.push('Ctrl');
  if (ev.altKey) modifiers.push('Alt');
  if (ev.shiftKey) modifiers.push('Shift');
  if (ev.metaKey) modifiers.push('Super');
  if (modifiers.length === 0) return null;
  return [...modifiers, key].join('+');
}

/** Presenta un acelerador con espacios alrededor del `+`. */
export function formatAccelerator(accelerator: string): string {
  return accelerator.split('+').join(' + ');
}

function sameAccelerator(a: string, b: string): boolean {
  return a.trim().toLowerCase() === b.trim().toLowerCase();
}

/** Acción que ya usa `accelerator` (distinta de `action`), si hay conflicto dentro de la lista. */
export function findAcceleratorConflict(
  bindings: readonly ShortcutBinding[],
  action: ShortcutAction,
  accelerator: string,
): ShortcutAction | null {
  const other = bindings.find(
    (b) => b.action !== action && sameAccelerator(b.accelerator, accelerator),
  );
  return other ? other.action : null;
}

/** Devuelve una copia de `bindings` con `action` asignada a `accelerator` (o sin asignar con `null`). */
export function withShortcutBinding(
  bindings: readonly ShortcutBinding[],
  action: ShortcutAction,
  accelerator: string | null,
): ShortcutBinding[] {
  const rest = bindings.filter((b) => b.action !== action).map((b) => ({ ...b }));
  if (accelerator === null) return rest;
  const next = [...rest, { action, accelerator }];
  return next.sort(
    (a, b) => SHORTCUT_ACTIONS.indexOf(a.action) - SHORTCUT_ACTIONS.indexOf(b.action),
  );
}

// ---------------------------------------------------------------------------
// Utilidades puras (scrobbling)
// ---------------------------------------------------------------------------

/** Mensaje con el que el backend marca Last.fm como no disponible (sin clave de aplicación). */
export const LASTFM_UNAVAILABLE_MESSAGE =
  'Last.fm no está disponible en esta compilación (falta la clave de la aplicación).';

/** `true` si el servicio no puede usarse en esta compilación. */
export function isScrobbleUnavailable(status: ScrobbleStatus | undefined): boolean {
  return status?.service === 'lastfm' && status.lastError === LASTFM_UNAVAILABLE_MESSAGE;
}

// ---------------------------------------------------------------------------
// Estado mock (navegador / Vitest)
// ---------------------------------------------------------------------------

interface MockScrobbleService {
  connected: boolean;
  username: string | null;
  pending: number;
  lastError: string | null;
}

let mockLastfmAvailable = false;
let mockScrobble: Record<ScrobbleService, MockScrobbleService> = freshMockScrobble();

function freshMockScrobble(): Record<ScrobbleService, MockScrobbleService> {
  return {
    listenbrainz: { connected: false, username: null, pending: 0, lastError: null },
    lastfm: { connected: false, username: null, pending: 0, lastError: null },
  };
}

/** Restablece el estado mock de integraciones (tests). */
export function resetMockIntegrations(): void {
  mockLastfmAvailable = false;
  mockScrobble = freshMockScrobble();
}

/** Simula una compilación con (o sin) la clave de Last.fm (tests). */
export function setMockLastfmAvailable(available: boolean): void {
  mockLastfmAvailable = available;
}

/** Fija el número de envíos pendientes de un servicio mock (tests). */
export function setMockScrobblePending(service: ScrobbleService, pending: number): void {
  mockScrobble[service].pending = pending;
}

function authError(message: string): { code: 'AUTH_ERROR'; message: string } {
  return { code: 'AUTH_ERROR', message };
}

async function mockStatus(service: ScrobbleService): Promise<ScrobbleStatus> {
  const settings = await settingsGet();
  const state = mockScrobble[service];
  const unavailable = service === 'lastfm' && !mockLastfmAvailable;
  const flag = service === 'listenbrainz' ? settings.scrobbleListenbrainz : settings.scrobbleLastfm;
  return {
    service,
    enabled: Boolean(flag) && !unavailable,
    connected: state.connected,
    username: state.username,
    pending: state.pending,
    lastError: unavailable ? LASTFM_UNAVAILABLE_MESSAGE : state.lastError,
  };
}

async function emitMockStatus(service: ScrobbleService): Promise<ScrobbleStatus> {
  const status = await mockStatus(service);
  mockBus.emit<ScrobbleStatus>(IPC_EVENTS.SCROBBLE_STATUS, status);
  return status;
}

// ---------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------

/** Re-registra los atajos según `Settings` y devuelve el estado de cada combinación. */
export async function shortcutsStatus(): Promise<ShortcutStatus[]> {
  if (!isTauri()) {
    const settings = await settingsGet();
    const enabled = settings.globalShortcutsEnabled === true;
    const bindings = settings.globalShortcuts ?? [...DEFAULT_SHORTCUTS];
    return bindings.map((b) => ({
      action: b.action,
      accelerator: b.accelerator,
      registered: enabled,
      error: null,
    }));
  }
  return invoke<ShortcutStatus[]>('shortcuts_status');
}

/** Last.fm: devuelve la URL de autorización; ListenBrainz: `authUrl = null`. */
export async function scrobbleBeginAuth(service: ScrobbleService): Promise<ScrobbleAuthStart> {
  if (!isTauri()) {
    if (service === 'lastfm') {
      if (!mockLastfmAvailable) throw authError(LASTFM_UNAVAILABLE_MESSAGE);
      return { service, authUrl: 'https://www.last.fm/api/auth/?api_key=mock&token=mock' };
    }
    return { service, authUrl: null };
  }
  return invoke<ScrobbleAuthStart>('scrobble_begin_auth', { service });
}

/**
 * Completa la conexión. ListenBrainz: `token` pegado por el usuario (se valida en el servidor).
 * Last.fm: sin `token`, tras haber autorizado en el navegador.
 */
export async function scrobbleConnect(
  service: ScrobbleService,
  token?: string | null,
): Promise<ScrobbleStatus> {
  if (!isTauri()) {
    if (service === 'lastfm') {
      if (!mockLastfmAvailable) throw authError(LASTFM_UNAVAILABLE_MESSAGE);
      mockScrobble.lastfm = { ...mockScrobble.lastfm, connected: true, username: 'mock-lastfm' };
    } else {
      const trimmed = (token ?? '').trim();
      if (trimmed.length === 0) {
        throw { code: 'INVALID_INPUT', message: 'Pega tu token de ListenBrainz.' };
      }
      if (trimmed === 'invalid') {
        throw authError('ListenBrainz rechazó el token. Revisa que esté copiado completo.');
      }
      mockScrobble.listenbrainz = {
        ...mockScrobble.listenbrainz,
        connected: true,
        username: 'mock-listenbrainz',
        lastError: null,
      };
    }
    return emitMockStatus(service);
  }
  return invoke<ScrobbleStatus>('scrobble_connect', { service, token: token ?? null });
}

/** Olvida la credencial del servicio (la cola pendiente se conserva). */
export async function scrobbleDisconnect(service: ScrobbleService): Promise<ScrobbleStatus> {
  if (!isTauri()) {
    mockScrobble[service] = { ...mockScrobble[service], connected: false, username: null };
    return emitMockStatus(service);
  }
  return invoke<ScrobbleStatus>('scrobble_disconnect', { service });
}

export async function scrobbleStatus(): Promise<ScrobbleStatus[]> {
  if (!isTauri()) {
    return Promise.all([mockStatus('listenbrainz'), mockStatus('lastfm')]);
  }
  return invoke<ScrobbleStatus[]>('scrobble_status');
}

export async function listenScrobbleStatus(
  cb: (status: ScrobbleStatus) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<ScrobbleStatus>(IPC_EVENTS.SCROBBLE_STATUS, cb);
  }
  return listen<ScrobbleStatus>(IPC_EVENTS.SCROBBLE_STATUS, (e) => cb(e.payload));
}
