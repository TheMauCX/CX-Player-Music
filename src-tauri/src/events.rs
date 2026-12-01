//! Eventos emitidos desde el backend hacia el frontend (`docs/contracts/ipc.md` §4).

use std::time::{Duration, Instant};

use tauri::Emitter;

use crate::error::{AppError, AppResult};
use crate::state::{
    LibraryScanEvent, PackProgressEvent, PlayerErrorEvent, PlayerPositionEvent, PlayerStateEvent,
    QueueState, UpdateProgressEvent,
};

pub use crate::state::{CatalogSyncPhase, CatalogSyncProgressEvent};

pub const EVENT_PLAYER_STATE: &str = "player://state";
pub const EVENT_PLAYER_POSITION: &str = "player://position";
pub const EVENT_PLAYER_ERROR: &str = "player://error";
pub const EVENT_QUEUE_CHANGED: &str = "queue://changed";
pub const EVENT_LIBRARY_SCAN: &str = "library://scan";
pub const EVENT_PACK_PROGRESS: &str = "pack://progress";
/// La ventana se minimizó y pasó a modo mini-player: el frontend debe mostrar esa vista.
pub const EVENT_ENTER_MINI_MODE: &str = "app://enter-mini-mode";
/// La ventana mini-player se maximizó o expandió: el frontend vuelve a la vista anterior.
pub const EVENT_EXIT_MINI_MODE: &str = "app://exit-mini-mode";
/// Progreso de descarga/instalación del actualizador automático.
pub const EVENT_UPDATE_PROGRESS: &str = "app://update-progress";
/// Progreso de sincronización del catálogo remoto.
pub const EVENT_CATALOG_SYNC: &str = "catalog://sync";
pub const EVENT_VIZ_BANDS: &str = "viz://bands";

/// Emite el evento `player://state` al cambiar estado, pista o volumen.
pub fn emit_player_state<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    payload: &PlayerStateEvent,
) -> AppResult<()> {
    app.emit(EVENT_PLAYER_STATE, payload)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite el evento `player://position` a 4 Hz únicamente mientras `status === 'playing'`.
pub fn emit_player_position<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    payload: &PlayerPositionEvent,
) -> AppResult<()> {
    app.emit(EVENT_PLAYER_POSITION, payload)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite el evento `player://error` al producirse un fallo de lectura o decodificación.
pub fn emit_player_error<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    payload: &PlayerErrorEvent,
) -> AppResult<()> {
    app.emit(EVENT_PLAYER_ERROR, payload)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite el evento `queue://changed` al mutar la cola, índice, repeat o shuffle.
pub fn emit_queue_changed<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    payload: &QueueState,
) -> AppResult<()> {
    app.emit(EVENT_QUEUE_CHANGED, payload)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite el evento `library://scan` throttled a máx. 10 Hz y siempre al entrar en `'done'`.
pub fn emit_library_scan<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    payload: &LibraryScanEvent,
) -> AppResult<()> {
    app.emit(EVENT_LIBRARY_SCAN, payload)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite el evento `viz://bands` con 64 bandas calculadas (WP14).
pub fn emit_viz_bands<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    payload: &[f32],
) -> AppResult<()> {
    app.emit(EVENT_VIZ_BANDS, payload)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite `app://enter-mini-mode` cuando la ventana pasa a mini-player por minimizarse.
pub fn emit_enter_mini_mode<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> AppResult<()> {
    app.emit(EVENT_ENTER_MINI_MODE, ())
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite `app://exit-mini-mode` cuando la ventana mini-player se maximiza o expande al modo normal.
pub fn emit_exit_mini_mode<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> AppResult<()> {
    app.emit(EVENT_EXIT_MINI_MODE, ())
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite `pack://progress` durante la exportación/importación de un paquete de biblioteca.
pub fn emit_pack_progress<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    payload: &PackProgressEvent,
) -> AppResult<()> {
    app.emit(EVENT_PACK_PROGRESS, payload)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite `app://update-progress` durante la descarga, instalación o reinicio de una actualización.
pub fn emit_update_progress<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    payload: &UpdateProgressEvent,
) -> AppResult<()> {
    app.emit(EVENT_UPDATE_PROGRESS, payload)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Controlador de frecuencia (~100 ms) para eventos `catalog://sync` sin perder cambios de fase.
pub struct CatalogSyncThrottle {
    last_emit: Instant,
    min_interval: Duration,
}

impl Default for CatalogSyncThrottle {
    fn default() -> Self {
        Self::new()
    }
}

impl CatalogSyncThrottle {
    pub fn new() -> Self {
        let past = Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or_else(Instant::now);
        Self {
            last_emit: past,
            min_interval: Duration::from_millis(100),
        }
    }

    pub fn should_emit(&mut self, phase: CatalogSyncPhase) -> bool {
        let force = !matches!(phase, CatalogSyncPhase::Downloading);
        let now = Instant::now();
        if force || now.duration_since(self.last_emit) >= self.min_interval {
            self.last_emit = now;
            true
        } else {
            false
        }
    }
}

/// Emite `catalog://sync` inmediatamente.
pub fn emit_catalog_sync<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    payload: &CatalogSyncProgressEvent,
) -> AppResult<()> {
    app.emit(EVENT_CATALOG_SYNC, payload)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Emite `catalog://sync` respetando el throttle (~100 ms) durante `downloading` y garantizando
/// la entrega en fases `checking`, `applying`, `done` y `error`.
pub fn emit_catalog_sync_throttled<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    throttle: &mut CatalogSyncThrottle,
    payload: &CatalogSyncProgressEvent,
) -> AppResult<()> {
    if throttle.should_emit(payload.phase) {
        emit_catalog_sync(app, payload)?;
    }
    Ok(())
}
