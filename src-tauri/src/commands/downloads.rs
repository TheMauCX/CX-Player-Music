//! Comandos IPC v4 de descargas con `yt-dlp` (`docs/contracts/ipc.md` §3.2 — WP53).

use crate::error::AppResult;
use crate::state::{AppState, DownloadItem, DownloadRequest, DownloadToolsStatus, ProbeResult};

/// Devuelve el estado local de `yt-dlp` y el motor JavaScript sin realizar peticiones de red.
#[tauri::command]
pub fn download_tools_status(state: tauri::State<'_, AppState>) -> AppResult<DownloadToolsStatus> {
    Ok(state.download_manager.tools_status())
}

/// Instala o actualiza `yt-dlp` y QuickJS verificando SHA-256 (progreso por `download://tools`).
#[tauri::command]
pub async fn download_tools_install(state: tauri::State<'_, AppState>) -> AppResult<()> {
    let _ = state.download_manager.install_tools().await?;
    Ok(())
}

/// Sondea una URL pública `https://` y devuelve título, autor, duración, miniatura y entradas (máx. 200).
#[tauri::command]
pub async fn download_probe(
    state: tauri::State<'_, AppState>,
    url: String,
) -> AppResult<ProbeResult> {
    state.download_manager.probe(url).await
}

/// Encola una o varias URLs para descarga (concurrencia máx. 1..3; progreso por `download://progress`).
#[tauri::command]
pub fn download_start(
    state: tauri::State<'_, AppState>,
    request: DownloadRequest,
) -> AppResult<Vec<DownloadItem>> {
    state.download_manager.start_downloads(request)
}

/// Cancela una descarga en cola o activa, matando el árbol de procesos y limpiando parciales.
#[tauri::command]
pub fn download_cancel(state: tauri::State<'_, AppState>, id: i64) -> AppResult<()> {
    state.download_manager.cancel_download(id)
}

/// Reencola una descarga en estado `error` o `cancelled`.
#[tauri::command]
pub fn download_retry(state: tauri::State<'_, AppState>, id: i64) -> AppResult<DownloadItem> {
    state.download_manager.retry_download(id)
}

/// Lista las descargas ordenadas por `created_at DESC`.
#[tauri::command]
pub fn download_list(state: tauri::State<'_, AppState>) -> AppResult<Vec<DownloadItem>> {
    state.download_manager.list_downloads()
}

/// Borra filas terminales (`done`, `error`, `cancelled`) del historial SQLite. Nunca borra archivos.
#[tauri::command]
pub fn download_clear_history(state: tauri::State<'_, AppState>) -> AppResult<usize> {
    state.download_manager.clear_history()
}
