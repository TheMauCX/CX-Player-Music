/**
 * Wrappers IPC v4 de descargas con yt-dlp (`docs/contracts/ipc.md` §2.15, §3.2 y §4).
 * Fuera de Tauri (navegador/Vitest) usan mocks deterministas 100 % ficticios y neutrales.
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { isTauri, mockBus } from './client';
import {
  DEFAULT_DOWNLOAD_SETTINGS,
  IPC_EVENTS,
  type DownloadItem,
  type DownloadRequest,
  type DownloadSettings,
  type DownloadStatus,
  type DownloadToolsProgressEvent,
  type DownloadToolsStatus,
  type ProbeEntry,
  type ProbeResult,
} from './types';

// ---------------------------------------------------------------------------
// Metadatos informativos de herramientas externas (PLAN-YTDLP.md §4 y WP54)
// ---------------------------------------------------------------------------

export interface DownloadToolSpec {
  id: 'ytdlp' | 'jsRuntime';
  name: string;
  origin: string;
  approxSizeLabel: string;
  license: string;
}

export const DOWNLOAD_TOOL_SPECS: readonly DownloadToolSpec[] = [
  {
    id: 'ytdlp',
    name: 'yt-dlp',
    origin: 'github.com/yt-dlp/yt-dlp',
    approxSizeLabel: '~22.5 MB',
    license: 'Unlicense',
  },
  {
    id: 'jsRuntime',
    name: 'QuickJS',
    origin: 'github.com/quickjs-ng/quickjs',
    approxSizeLabel: '~1.8 MB',
    license: 'MIT',
  },
];

export const DOWNLOAD_MAX_PLAYLIST_ENTRIES = 200;
export const DOWNLOAD_MIN_CONCURRENT = 1;
export const DOWNLOAD_MAX_CONCURRENT = 3;

/** Completa una configuración parcial de descargas con valores por defecto seguros. */
export function normalizeDownloadSettings(
  config: Partial<DownloadSettings> | null | undefined,
): DownloadSettings {
  const merged = { ...DEFAULT_DOWNLOAD_SETTINGS, ...(config ?? {}) };
  const maxConcurrent = Number.isFinite(merged.maxConcurrent)
    ? Math.min(
        DOWNLOAD_MAX_CONCURRENT,
        Math.max(DOWNLOAD_MIN_CONCURRENT, Math.round(merged.maxConcurrent)),
      )
    : DEFAULT_DOWNLOAD_SETTINGS.maxConcurrent;
  const maxFileSizeMb =
    merged.maxFileSizeMb !== undefined && Number.isFinite(merged.maxFileSizeMb)
      ? Math.max(0, Math.round(merged.maxFileSizeMb))
      : (DEFAULT_DOWNLOAD_SETTINGS.maxFileSizeMb ?? 100);
  const destDir = merged.destDir && merged.destDir.trim().length > 0 ? merged.destDir.trim() : null;
  return {
    enabled: Boolean(merged.enabled),
    disclaimerAccepted: Boolean(merged.disclaimerAccepted),
    destDir,
    maxConcurrent,
    maxFileSizeMb,
  };
}

/** Formatea una velocidad en bytes/segundo a texto legible. */
export function formatSpeedBps(speedBps: number | null | undefined): string {
  if (speedBps === null || speedBps === undefined || !Number.isFinite(speedBps) || speedBps <= 0) {
    return '—';
  }
  if (speedBps >= 1024 * 1024) {
    return `${(speedBps / (1024 * 1024)).toFixed(1)} MB/s`;
  }
  if (speedBps >= 1024) {
    return `${Math.round(speedBps / 1024)} KB/s`;
  }
  return `${Math.round(speedBps)} B/s`;
}

/** Formatea una estimación de tiempo restante (segundos) a `mm:ss` o `Xh Ym`. */
export function formatEtaSeconds(etaS: number | null | undefined): string {
  if (etaS === null || etaS === undefined || !Number.isFinite(etaS) || etaS < 0) {
    return '—';
  }
  const total = Math.round(etaS);
  const hours = Math.floor(total / 3600);
  const mins = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  if (hours > 0) {
    return `${hours}h ${String(mins).padStart(2, '0')}m`;
  }
  return `${mins}:${String(secs).padStart(2, '0')}`;
}

/** Formatea una duración en milisegundos a `m:ss` o `h:mm:ss`. */
export function formatDurationMs(durationMs: number | null | undefined): string {
  if (
    durationMs === null ||
    durationMs === undefined ||
    !Number.isFinite(durationMs) ||
    durationMs < 0
  ) {
    return '--:--';
  }
  const totalSec = Math.floor(durationMs / 1000);
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }
  return `${m}:${String(s).padStart(2, '0')}`;
}

/** Indica si un estado de descarga es terminal (puede limpiarse del historial). */
export function isTerminalDownloadStatus(status: DownloadStatus): boolean {
  return status === 'done' || status === 'error' || status === 'cancelled';
}

// ---------------------------------------------------------------------------
// Estado mock determinista (navegador / Vitest, 100 % ficticio y neutral)
// ---------------------------------------------------------------------------

function freshMockToolsStatus(): DownloadToolsStatus {
  return {
    ytdlp: { installed: false, version: null, path: null, installedAt: null },
    jsRuntime: { installed: false, version: null, path: null, installedAt: null },
    jsRuntimeKind: 'quickjs',
    updateAvailable: false,
    staleWarning: false,
  };
}

let mockToolsStatus: DownloadToolsStatus = freshMockToolsStatus();
let mockDownloads: DownloadItem[] = [];
let mockNextDownloadId = 1;

const MOCK_SINGLE_ENTRY: ProbeEntry = {
  url: 'https://example.invalid/media/sample-01',
  title: 'Grabación de prueba libre (CC0)',
  uploader: 'Archivo de dominio público',
  durationMs: 142_000,
  thumbnailUrl: null,
};

const MOCK_PLAYLIST_ENTRIES: readonly ProbeEntry[] = [
  {
    url: 'https://example.invalid/media/sample-01',
    title: 'Grabación de prueba libre (CC0) — Parte 1',
    uploader: 'Archivo de dominio público',
    durationMs: 142_000,
    thumbnailUrl: null,
  },
  {
    url: 'https://example.invalid/media/sample-02',
    title: 'Paisaje sonoro de campo (CC0) — Parte 2',
    uploader: 'Archivo de dominio público',
    durationMs: 198_000,
    thumbnailUrl: null,
  },
  {
    url: 'https://example.invalid/media/sample-03',
    title: 'Tono de referencia acústica (Dominio público)',
    uploader: 'Laboratorio de audio abierto',
    durationMs: 95_000,
    thumbnailUrl: null,
  },
];

function validateMockUrl(raw: string): string {
  const url = raw.trim();
  if (url.length === 0) {
    throw { code: 'INVALID_INPUT', message: 'Introduce una URL HTTPS válida.' };
  }
  if (url.startsWith('-')) {
    throw { code: 'INVALID_INPUT', message: 'La URL no puede comenzar por guion.' };
  }
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    throw { code: 'INVALID_INPUT', message: 'Formato de URL no válido.' };
  }
  if (parsed.protocol !== 'https:') {
    throw { code: 'INVALID_INPUT', message: 'Solo se permiten URLs públicas con https://.' };
  }
  const host = parsed.hostname.toLowerCase();
  if (
    host === 'localhost' ||
    host === '127.0.0.1' ||
    host === '::1' ||
    host.startsWith('10.') ||
    host.startsWith('192.168.') ||
    host.endsWith('.local')
  ) {
    throw {
      code: 'INVALID_INPUT',
      message: 'No se permiten direcciones locales ni de red privada.',
    };
  }
  return url;
}

/** Restablece el estado mock de descargas (para tests). */
export function resetMockDownloads(): void {
  mockToolsStatus = freshMockToolsStatus();
  mockDownloads = [];
  mockNextDownloadId = 1;
}

/** Sobrescribe el estado mock de herramientas (para tests de UI y estados). */
export function setMockDownloadToolsStatus(status: DownloadToolsStatus): void {
  mockToolsStatus = {
    ytdlp: { ...status.ytdlp },
    jsRuntime: { ...status.jsRuntime },
    jsRuntimeKind: status.jsRuntimeKind ?? 'quickjs',
    updateAvailable: status.updateAvailable,
    staleWarning: status.staleWarning ?? false,
  };
}

function cloneToolsStatus(status: DownloadToolsStatus): DownloadToolsStatus {
  return {
    ytdlp: { ...status.ytdlp },
    jsRuntime: { ...status.jsRuntime },
    jsRuntimeKind: status.jsRuntimeKind ?? 'quickjs',
    updateAvailable: status.updateAvailable,
    staleWarning: status.staleWarning ?? false,
  };
}

function cloneItem(item: DownloadItem): DownloadItem {
  return { ...item };
}

function emitProgress(item: DownloadItem): void {
  mockBus.emit<DownloadItem>(IPC_EVENTS.DOWNLOAD_PROGRESS, cloneItem(item));
}

function emitTools(ev: DownloadToolsProgressEvent): void {
  mockBus.emit<DownloadToolsProgressEvent>(IPC_EVENTS.DOWNLOAD_TOOLS, { ...ev });
}

// ---------------------------------------------------------------------------
// Comandos Tauri (§3.2) y listeners (§4)
// ---------------------------------------------------------------------------

export async function downloadToolsStatus(): Promise<DownloadToolsStatus> {
  if (!isTauri()) {
    return cloneToolsStatus(mockToolsStatus);
  }
  return invoke<DownloadToolsStatus>('download_tools_status');
}

export async function downloadToolsInstall(): Promise<void> {
  if (!isTauri()) {
    const now = Math.floor(Date.now() / 1000);
    const ytdlpTotal = 23_592_960;
    const qjsTotal = 1_887_436;

    emitTools({
      tool: 'ytdlp',
      phase: 'checking',
      downloadedBytes: 0,
      totalBytes: ytdlpTotal,
      percent: 0,
      message: 'Consultando última release de yt-dlp…',
    });
    emitTools({
      tool: 'ytdlp',
      phase: 'downloading',
      downloadedBytes: Math.round(ytdlpTotal * 0.5),
      totalBytes: ytdlpTotal,
      percent: 50,
      message: 'Descargando yt-dlp…',
    });
    emitTools({
      tool: 'ytdlp',
      phase: 'verifying',
      downloadedBytes: ytdlpTotal,
      totalBytes: ytdlpTotal,
      percent: 100,
      message: 'Verificando SHA-256 de yt-dlp…',
    });
    emitTools({
      tool: 'ytdlp',
      phase: 'done',
      downloadedBytes: ytdlpTotal,
      totalBytes: ytdlpTotal,
      percent: 100,
      message: 'yt-dlp verificado e instalado.',
    });

    emitTools({
      tool: 'jsRuntime',
      phase: 'downloading',
      downloadedBytes: qjsTotal,
      totalBytes: qjsTotal,
      percent: 100,
      message: 'Descargando QuickJS…',
    });
    emitTools({
      tool: 'jsRuntime',
      phase: 'verifying',
      downloadedBytes: qjsTotal,
      totalBytes: qjsTotal,
      percent: 100,
      message: 'Verificando SHA-256 de QuickJS…',
    });
    emitTools({
      tool: 'jsRuntime',
      phase: 'done',
      downloadedBytes: qjsTotal,
      totalBytes: qjsTotal,
      percent: 100,
      message: 'QuickJS verificado e instalado.',
    });

    mockToolsStatus = {
      ytdlp: {
        installed: true,
        version: '2026.11.01',
        path: 'C:\\Users\\Demo\\AppData\\Roaming\\com.maucx.cxplayer\\tools\\yt-dlp.exe',
        installedAt: now,
      },
      jsRuntime: {
        installed: true,
        version: '0.11.0',
        path: 'C:\\Users\\Demo\\AppData\\Roaming\\com.maucx.cxplayer\\tools\\qjs.exe',
        installedAt: now,
      },
      jsRuntimeKind: 'quickjs',
      updateAvailable: false,
      staleWarning: false,
    };
    return;
  }
  return invoke<void>('download_tools_install');
}

export async function downloadProbe(url: string): Promise<ProbeResult> {
  if (!isTauri()) {
    const cleanUrl = validateMockUrl(url);
    if (!mockToolsStatus.ytdlp.installed || !mockToolsStatus.jsRuntime.installed) {
      throw {
        code: 'TOOL_ERROR',
        message: 'Las herramientas de descarga no están instaladas todavía.',
      };
    }
    const lower = cleanUrl.toLowerCase();
    const isPlaylist = lower.includes('playlist') || lower.includes('list');
    const truncated = lower.includes('truncated') || lower.includes('large');
    if (isPlaylist) {
      return {
        isPlaylist: true,
        title: 'Colección de audio libre de prueba (CC0)',
        entries: MOCK_PLAYLIST_ENTRIES.map((e) => ({ ...e })),
        truncated,
      };
    }
    return {
      isPlaylist: false,
      title: MOCK_SINGLE_ENTRY.title,
      entries: [{ ...MOCK_SINGLE_ENTRY, url: cleanUrl }],
      truncated: false,
    };
  }
  return invoke<ProbeResult>('download_probe', { url });
}

export async function downloadStart(request: DownloadRequest): Promise<DownloadItem[]> {
  if (!isTauri()) {
    if (!request.urls || request.urls.length === 0) {
      throw { code: 'INVALID_INPUT', message: 'Selecciona al menos una URL para descargar.' };
    }
    if (request.urls.length > DOWNLOAD_MAX_PLAYLIST_ENTRIES) {
      throw {
        code: 'INVALID_INPUT',
        message: `El máximo por tanda es de ${DOWNLOAD_MAX_PLAYLIST_ENTRIES} elementos.`,
      };
    }
    if (!mockToolsStatus.ytdlp.installed || !mockToolsStatus.jsRuntime.installed) {
      throw {
        code: 'TOOL_ERROR',
        message: 'Instala yt-dlp y QuickJS antes de iniciar descargas.',
      };
    }

    const now = Math.floor(Date.now() / 1000);
    const created: DownloadItem[] = [];

    for (const rawUrl of request.urls) {
      const cleanUrl = validateMockUrl(rawUrl);
      const id = mockNextDownloadId++;
      const shouldFail =
        cleanUrl.toLowerCase().includes('error') || cleanUrl.toLowerCase().includes('fail');
      const matched = MOCK_PLAYLIST_ENTRIES.find((e) => e.url === cleanUrl);
      const title = matched?.title ?? `Grabación de prueba libre #${id} (CC0)`;

      const item: DownloadItem = {
        id,
        url: cleanUrl,
        title,
        status: 'queued',
        percent: 0,
        speedBps: null,
        etaS: null,
        trackId: null,
        errorMessage: null,
        createdAt: now + id,
      };
      mockDownloads = [item, ...mockDownloads];
      created.push(cloneItem(item));
      emitProgress(item);

      // Transición determinista para entorno navegador/tests
      item.status = 'downloading';
      item.percent = 45;
      item.speedBps = 1_450_000;
      item.etaS = 4;
      emitProgress(item);

      if (shouldFail) {
        item.status = 'error';
        item.speedBps = null;
        item.etaS = null;
        item.errorMessage = 'No se pudo obtener el flujo de audio de prueba (simulación).';
        emitProgress(item);
      } else {
        item.status = 'processing';
        item.percent = 100;
        item.speedBps = null;
        item.etaS = 0;
        emitProgress(item);

        item.status = 'done';
        item.percent = 100;
        item.trackId = 1000 + id;
        emitProgress(item);
      }
    }

    return created;
  }
  return invoke<DownloadItem[]>('download_start', { request });
}

export async function downloadCancel(id: number): Promise<void> {
  if (!isTauri()) {
    const target = mockDownloads.find((d) => d.id === id);
    if (!target) {
      throw { code: 'NOT_FOUND', message: `Descarga #${id} no encontrada.` };
    }
    if (!isTerminalDownloadStatus(target.status)) {
      target.status = 'cancelled';
      target.speedBps = null;
      target.etaS = null;
      target.errorMessage = null;
      emitProgress(target);
    }
    return;
  }
  return invoke<void>('download_cancel', { id });
}

export async function downloadRetry(id: number): Promise<DownloadItem> {
  if (!isTauri()) {
    const target = mockDownloads.find((d) => d.id === id);
    if (!target) {
      throw { code: 'NOT_FOUND', message: `Descarga #${id} no encontrada.` };
    }
    if (target.status !== 'error' && target.status !== 'cancelled') {
      throw {
        code: 'INVALID_INPUT',
        message: 'Solo se pueden reintentar descargas en estado de error o canceladas.',
      };
    }
    target.status = 'queued';
    target.percent = 0;
    target.speedBps = null;
    target.etaS = null;
    target.errorMessage = null;
    emitProgress(target);

    target.status = 'downloading';
    target.percent = 60;
    target.speedBps = 1_800_000;
    target.etaS = 2;
    emitProgress(target);

    target.status = 'done';
    target.percent = 100;
    target.speedBps = null;
    target.etaS = 0;
    target.trackId = 1000 + target.id;
    emitProgress(target);

    return cloneItem(target);
  }
  return invoke<DownloadItem>('download_retry', { id });
}

export async function downloadList(): Promise<DownloadItem[]> {
  if (!isTauri()) {
    return [...mockDownloads]
      .sort((a, b) => b.createdAt - a.createdAt || b.id - a.id)
      .map(cloneItem);
  }
  return invoke<DownloadItem[]>('download_list');
}

export async function downloadClearHistory(): Promise<number> {
  if (!isTauri()) {
    const before = mockDownloads.length;
    mockDownloads = mockDownloads.filter((d) => !isTerminalDownloadStatus(d.status));
    return before - mockDownloads.length;
  }
  return invoke<number>('download_clear_history');
}

export async function listenDownloadProgress(
  cb: (item: DownloadItem) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<DownloadItem>(IPC_EVENTS.DOWNLOAD_PROGRESS, cb);
  }
  return listen<DownloadItem>(IPC_EVENTS.DOWNLOAD_PROGRESS, (e) => cb(e.payload));
}

export async function listenDownloadTools(
  cb: (event: DownloadToolsProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return mockBus.on<DownloadToolsProgressEvent>(IPC_EVENTS.DOWNLOAD_TOOLS, cb);
  }
  return listen<DownloadToolsProgressEvent>(IPC_EVENTS.DOWNLOAD_TOOLS, (e) => cb(e.payload));
}
