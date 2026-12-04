//! Comandos v3 de integraciones (WP48, `docs/contracts/ipc.md` §3.1): atajos globales y
//! scrobbling. Los comandos de red son `async` para no bloquear el hilo principal.

use crate::error::AppResult;
use crate::integrations::Integrations;
use crate::state::{ScrobbleAuthStart, ScrobbleService, ScrobbleStatus, ShortcutStatus};

/// Re-registra los atajos según `Settings` y devuelve el estado de cada combinación.
///
/// Es `async` a propósito: registrar atajos pide trabajo al hilo principal y un comando
/// síncrono ya se ejecutaría en él.
#[tauri::command]
pub async fn shortcuts_status<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    integrations: tauri::State<'_, Integrations>,
) -> AppResult<Vec<ShortcutStatus>> {
    Ok(integrations.sync_shortcuts(&app, true))
}

/// Inicia la conexión: Last.fm devuelve la URL de autorización; ListenBrainz, `null`.
#[tauri::command]
pub async fn scrobble_begin_auth(
    integrations: tauri::State<'_, Integrations>,
    service: ScrobbleService,
) -> AppResult<ScrobbleAuthStart> {
    integrations.scrobble.begin_auth(service).await
}

/// Completa la conexión (ListenBrainz: `token` pegado; Last.fm: intercambia el token pendiente).
#[tauri::command]
pub async fn scrobble_connect(
    integrations: tauri::State<'_, Integrations>,
    service: ScrobbleService,
    token: Option<String>,
) -> AppResult<ScrobbleStatus> {
    integrations.scrobble.connect(service, token).await
}

/// Olvida la credencial del servicio en el almacén seguro del sistema.
#[tauri::command]
pub async fn scrobble_disconnect(
    integrations: tauri::State<'_, Integrations>,
    service: ScrobbleService,
) -> AppResult<ScrobbleStatus> {
    integrations.scrobble.disconnect(service)
}

/// Estado de ambos servicios (conexión, cola pendiente y último error).
#[tauri::command]
pub async fn scrobble_status(
    integrations: tauri::State<'_, Integrations>,
) -> AppResult<Vec<ScrobbleStatus>> {
    Ok(integrations.scrobble.all_status())
}
