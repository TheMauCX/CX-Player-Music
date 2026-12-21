//! Modo ligero en bandeja (experimento `exp/tray-ligero`).
//!
//! Al cerrar la ventana con `close_to_tray` activo, en lugar de ocultarla se destruye la
//! `WebviewWindow` principal: WebView2 cierra sus procesos `msedgewebview2.exe` y solo queda vivo
//! `cx-player.exe` (motor de audio, cola, SQLite, SMTC, atajos e integraciones). Al volver desde la
//! bandeja, la instancia única o un archivo abierto, la ventana se recrea desde `tauri.conf.json` y
//! el backend reenvía el estado del reproductor por los eventos ya existentes del contrato IPC.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime, WebviewWindow, WebviewWindowBuilder};

use crate::state::{AppState, PlayerPositionEvent, PlayerStateEvent, PlayerStatus};

/// Etiqueta de la ventana principal definida en `tauri.conf.json`.
pub const MAIN_LABEL: &str = "main";

/// `true` mientras la ventana principal está destruida y la app vive solo en la bandeja.
static RELEASED: AtomicBool = AtomicBool::new(false);
/// Evita recrear dos ventanas si llegan varias peticiones de "mostrar" seguidas.
static RECREATING: AtomicBool = AtomicBool::new(false);

/// Retrasos tras recrear la ventana en los que se reenvía el estado del reproductor. El frontend
/// registra sus listeners de forma asíncrona al montar, así que se repite el envío (es idempotente).
const RESYNC_DELAYS_MS: [u64; 3] = [900, 2_000, 4_000];

/// Indica si la ventana principal fue liberada para ahorrar memoria en la bandeja.
pub fn is_released() -> bool {
    RELEASED.load(Ordering::Acquire)
}

/// Decide si el cierre de la ventana debe liberar el WebView en lugar de solo ocultarlo.
/// En modo mini-player se conserva el comportamiento anterior (ocultar) para no perder el tamaño.
pub fn should_release_on_close(close_to_tray: bool, in_mini_mode: bool) -> bool {
    close_to_tray && !in_mini_mode
}

/// Prepara la liberación: apaga el analizador FFT (nadie lo va a pintar) y marca el estado
/// para que `RunEvent::ExitRequested` no cierre la aplicación al destruirse la última ventana.
pub fn mark_released<R: Runtime>(app: &AppHandle<R>) {
    if let Some(state) = app.try_state::<AppState>() {
        state.viz_enabled.store(false, Ordering::Relaxed);
        if let Ok(engine) = state.audio_engine.lock() {
            engine.set_tap_enabled(false);
        }
    }
    RELEASED.store(true, Ordering::Release);
}

/// Muestra la ventana principal; si fue liberada, la recrea en un hilo aparte (crear ventanas
/// desde el hilo del bucle de eventos puede bloquearse en Windows).
pub fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        set_webview_background(&window, false);
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }
    if RECREATING.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("cx-recreate-window".into())
        .spawn(move || {
            if let Err(e) = recreate_main_window(&app) {
                eprintln!("Advertencia: no se pudo recrear la ventana principal: {e}");
            }
            RECREATING.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        RECREATING.store(false, Ordering::Release);
    }
}

/// Oculta la ventana sin destruirla (cierre a bandeja en modo mini-player) y pasa el WebView a
/// segundo plano mientras no se ve.
pub fn hide_main_window<R: Runtime>(window: &WebviewWindow<R>) {
    let _ = window.hide();
    set_webview_background(window, true);
}

/// Pasa el WebView a segundo plano (`hidden = true`) o lo devuelve al primer plano.
///
/// Nota de estabilidad: se omiten `ICoreWebView2Controller::SetIsVisible` y
/// `ICoreWebView2_19::SetMemoryUsageTargetLevel` porque en WebView2 159 en Windows provocan
/// caídas de `dxgi.dll` / GPU al redimensionar o restaurar la ventana (dejándola oscura/vacía).
/// El ahorro principal de memoria en bandeja se mantiene destruyendo la `WebviewWindow` al cerrar.
pub fn set_webview_background<R: Runtime>(_window: &WebviewWindow<R>, _hidden: bool) {}

fn recreate_main_window<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let Some(config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_LABEL)
        .cloned()
    else {
        return Ok(());
    };

    // `tauri-plugin-window-state` restaura posición/tamaño/maximizado en `on_window_ready`.
    let window = WebviewWindowBuilder::from_config(app, &config)?.build()?;
    let _ = window.set_decorations(false);
    // Botones de la vista previa en la barra de tareas y muestra de ventana en el hilo principal
    // (evita carreras COM/WebView2 al recrear desde un hilo secundario).
    let taskbar_window = window.clone();
    let _ = app.run_on_main_thread(move || {
        crate::os::taskbar::install_on_window(&taskbar_window);
        let _ = taskbar_window.show();
        let _ = taskbar_window.unminimize();
        let _ = taskbar_window.set_focus();
    });
    RELEASED.store(false, Ordering::Release);

    for delay in RESYNC_DELAYS_MS {
        std::thread::sleep(Duration::from_millis(
            delay.saturating_sub(elapsed_before(delay)),
        ));
        resync_frontend(app);
    }
    Ok(())
}

/// Programa una resincronización rápida y no bloqueante tras el arranque inicial para que la UI
/// reciba el estado real del motor/cola (y las rutas CLI de arranque en frío) incluso si el
/// frontend monta después de `setup()`.
pub fn schedule_resync<R: Runtime>(app: &AppHandle<R>, initial_cli_files: Vec<String>) {
    use tauri::Emitter;
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("cx-ui-resync".into())
        .spawn(move || {
            const DELAYS_MS: [u64; 4] = [150, 500, 1_100, 2_200];
            let mut waited = 0u64;
            for delay in DELAYS_MS {
                std::thread::sleep(Duration::from_millis(delay.saturating_sub(waited)));
                waited = delay;
                resync_frontend(&app);
                if !initial_cli_files.is_empty() {
                    let _ = app.emit("os://cli-files", &initial_cli_files);
                }
            }
        });
}

/// Tiempo ya esperado antes de `delay` dentro de `RESYNC_DELAYS_MS` (esperas acumulativas).
fn elapsed_before(delay: u64) -> u64 {
    RESYNC_DELAYS_MS
        .iter()
        .copied()
        .take_while(|d| *d < delay)
        .last()
        .unwrap_or(0)
}

/// Reenvía `player://state`, `player://position` y `queue://changed` con el estado actual del backend.
pub fn resync_frontend<R: Runtime>(app: &AppHandle<R>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let status = state
        .status
        .lock()
        .map(|s| *s)
        .unwrap_or(PlayerStatus::Stopped);
    let track_id = state.current_track_id.lock().map(|t| *t).unwrap_or(None);
    let duration_ms = state.duration_ms.lock().map(|d| *d).unwrap_or(None);
    let volume = state.volume.lock().map(|v| *v).unwrap_or(1.0);
    let position_ms = state.last_position_ms.lock().map(|p| *p).unwrap_or(0);
    let q_state = state.queue.lock().ok().map(|q| q.state().clone());

    let _ = crate::events::emit_player_state(
        app,
        &PlayerStateEvent {
            status,
            track_id,
            duration_ms,
            volume,
        },
    );
    let _ = crate::events::emit_player_position(app, &PlayerPositionEvent { position_ms });
    if let Some(q) = q_state {
        let _ = crate::events::emit_queue_changed(app, &q);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_only_when_closing_to_tray_outside_mini_mode() {
        assert!(should_release_on_close(true, false));
        assert!(!should_release_on_close(true, true));
        assert!(!should_release_on_close(false, false));
        assert!(!should_release_on_close(false, true));
    }

    #[test]
    fn resync_delays_are_cumulative() {
        assert_eq!(elapsed_before(900), 0);
        assert_eq!(elapsed_before(2_000), 900);
        assert_eq!(elapsed_before(4_000), 2_000);
    }
}
