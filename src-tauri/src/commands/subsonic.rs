//! Comandos v3 del servidor Subsonic integrado (WP49, `docs/contracts/ipc.md` §3.1).
//!
//! Son `async` y delegan el trabajo bloqueante (almacén de credenciales, SQLite, abrir o cerrar
//! el puerto) a un hilo de bloqueo para no ocupar el hilo principal.

use std::sync::Arc;

use crate::error::{AppError, AppResult};
use crate::integrations::subsonic::SubsonicState;
use crate::state::{SubsonicServerConfig, SubsonicServerStatus};

/// Guarda la configuración (y la contraseña en `keyring`, si llega) y arranca o detiene el
/// servidor. Activarlo sin contraseña guardada devuelve `AUTH_ERROR`.
#[tauri::command]
pub async fn subsonic_server_set(
    subsonic: tauri::State<'_, SubsonicState>,
    config: SubsonicServerConfig,
    password: Option<String>,
) -> AppResult<SubsonicServerStatus> {
    let core = Arc::clone(&subsonic.0);
    tauri::async_runtime::spawn_blocking(move || core.configure(config, password))
        .await
        .map_err(|e| AppError::Internal(format!("Tarea del servidor Subsonic fallida: {e}")))?
}

/// Estado actual del servidor (en marcha, dirección, *streams* activos y último error).
#[tauri::command]
pub async fn subsonic_server_status(
    subsonic: tauri::State<'_, SubsonicState>,
) -> AppResult<SubsonicServerStatus> {
    Ok(subsonic.0.status())
}
