//! Integración con System Media Transport Controls (SMTC) de Windows.

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Listener, Manager, Runtime};

/// Administrador thread-safe de los controles multimedia del sistema operativo.
pub struct MediaControlsManager {
    controls: Mutex<Option<MediaControls>>,
}

impl MediaControlsManager {
    pub fn new(controls: Option<MediaControls>) -> Self {
        Self {
            controls: Mutex::new(controls),
        }
    }

    /// Actualiza los metadatos de la pista en reproducción en SMTC.
    pub fn update_metadata(
        &self,
        title: Option<&str>,
        artist: Option<&str>,
        album: Option<&str>,
        cover_url: Option<&str>,
        duration: Option<Duration>,
    ) {
        if let Ok(mut lock) = self.controls.lock() {
            if let Some(controls) = lock.as_mut() {
                let metadata = MediaMetadata {
                    title,
                    artist,
                    album,
                    cover_url,
                    duration,
                };
                let _ = controls.set_metadata(metadata);
            }
        }
    }

    /// Actualiza el estado de reproducción (Playing, Paused, Stopped) en SMTC.
    pub fn update_playback(&self, status: crate::state::PlayerStatus, position: Option<Duration>) {
        if let Ok(mut lock) = self.controls.lock() {
            if let Some(controls) = lock.as_mut() {
                let playback = match status {
                    crate::state::PlayerStatus::Playing => MediaPlayback::Playing {
                        progress: position.map(MediaPosition),
                    },
                    crate::state::PlayerStatus::Paused => MediaPlayback::Paused {
                        progress: position.map(MediaPosition),
                    },
                    crate::state::PlayerStatus::Stopped | crate::state::PlayerStatus::Loading => {
                        MediaPlayback::Stopped
                    }
                };
                let _ = controls.set_playback(playback);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn get_hwnd<R: Runtime>(window: &tauri::WebviewWindow<R>) -> Option<*mut std::ffi::c_void> {
    use raw_window_handle::HasWindowHandle;
    if let Ok(handle) = window.window_handle() {
        if let raw_window_handle::RawWindowHandle::Win32(w) = handle.as_raw() {
            return Some(w.hwnd.get() as *mut std::ffi::c_void);
        }
    }
    if let Ok(hwnd) = window.hwnd() {
        return Some(hwnd.0);
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn get_hwnd<R: Runtime>(_window: &tauri::WebviewWindow<R>) -> Option<*mut std::ffi::c_void> {
    None
}

/// Crea una ventana Win32 oculta (clase predefinida `STATIC`, nunca visible) que vive toda la
/// sesión y sirve de anfitriona para SMTC, como el `DummyWindow` del ejemplo oficial de `souvlaki`.
/// Se llama desde `setup` (hilo principal), cuyo bucle de mensajes de `tao` la atiende.
#[cfg(target_os = "windows")]
fn smtc_host_hwnd() -> Option<*mut std::ffi::c_void> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_EX_TOOLWINDOW};

    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let title: Vec<u16> = "CX Player SMTC\0".encode_utf16().collect();
    // SAFETY: cadenas UTF-16 terminadas en NUL que viven durante la llamada; sin ventana padre ni
    // menú; la ventana se mantiene durante toda la vida del proceso (no se destruye).
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        None
    } else {
        Some(hwnd)
    }
}

#[cfg(not(target_os = "windows"))]
fn smtc_host_hwnd() -> Option<*mut std::ffi::c_void> {
    None
}

/// Maneja los eventos originados en el teclado multimedia o la interfaz SMTC.
pub fn handle_media_control_event<R: Runtime>(app: &AppHandle<R>, event: MediaControlEvent) {
    let state = app.state::<crate::state::AppState>();
    match event {
        MediaControlEvent::Play => {
            let status = *state.status.lock().unwrap();
            if status != crate::state::PlayerStatus::Playing {
                let _ = crate::commands::player_toggle(app.clone(), state);
            }
        }
        MediaControlEvent::Pause => {
            let status = *state.status.lock().unwrap();
            if status == crate::state::PlayerStatus::Playing {
                let _ = crate::commands::player_toggle(app.clone(), state);
            }
        }
        MediaControlEvent::Toggle => {
            let _ = crate::commands::player_toggle(app.clone(), state);
        }
        MediaControlEvent::Next => {
            let _ = crate::commands::player_next(app.clone(), state);
        }
        MediaControlEvent::Previous => {
            let _ = crate::commands::player_prev(app.clone(), state);
        }
        MediaControlEvent::Stop => {
            let _ = crate::commands::player_stop(app.clone(), state);
        }
        MediaControlEvent::SetPosition(pos) => {
            let _ = crate::commands::player_seek(state, pos.0.as_millis() as u64);
        }
        MediaControlEvent::Seek(direction) => {
            let current_pos = *state.last_position_ms.lock().unwrap();
            let step = 5000u64;
            let target = match direction {
                SeekDirection::Forward => current_pos.saturating_add(step),
                SeekDirection::Backward => current_pos.saturating_sub(step),
            };
            let _ = crate::commands::player_seek(state, target);
        }
        _ => {}
    }
}

/// Sincroniza el estado actual del reproductor con los controles SMTC.
pub fn sync_player_state<R: Runtime>(app: &AppHandle<R>, evt: &crate::state::PlayerStateEvent) {
    if let Some(manager) = app.try_state::<Arc<MediaControlsManager>>() {
        let state = app.state::<crate::state::AppState>();
        let position = Some(Duration::from_millis(
            *state.last_position_ms.lock().unwrap(),
        ));
        manager.update_playback(evt.status, position);

        if let Some(track_id) = evt.track_id {
            if let Ok(track) = state
                .db
                .read(|conn| crate::db::repo_tracks::get_track_detail(conn, track_id))
            {
                let cover_url = track.artwork_path.as_deref().map(|p| {
                    if p.starts_with("file://") {
                        p.to_string()
                    } else {
                        format!("file:///{}", p.replace('\\', "/"))
                    }
                });
                let dur = track.duration_ms.map(|d| Duration::from_millis(d as u64));
                manager.update_metadata(
                    track.title.as_deref(),
                    track.artist.as_deref(),
                    track.album.as_deref(),
                    cover_url.as_deref(),
                    dur,
                );
            }
        } else if evt.status == crate::state::PlayerStatus::Stopped {
            manager.update_metadata(None, None, None, None, None);
        }
    }
}

/// Inicializa los controles multimedia SMTC de Windows. Si no hay ventana principal (ej. tests unitarios),
/// degrada limpiamente sin provocar pánico ni error.
pub fn setup_media_controls<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Arc<MediaControlsManager>, Box<dyn std::error::Error>> {
    // SMTC se ata a una ventana nativa oculta propia (no a la del WebView) para seguir funcionando
    // cuando el modo ligero en bandeja destruye la ventana principal.
    let hwnd =
        smtc_host_hwnd().or_else(|| app.get_webview_window("main").and_then(|w| get_hwnd(&w)));

    let controls = if let Some(hwnd) = hwnd {
        let config = PlatformConfig {
            dbus_name: "cx_player",
            display_name: "CX Player",
            hwnd: Some(hwnd),
        };
        match MediaControls::new(config) {
            Ok(mut mc) => {
                let app_handle = app.clone();
                let attach_res = mc.attach(move |event| {
                    handle_media_control_event(&app_handle, event);
                });
                if let Err(e) = attach_res {
                    eprintln!("Advertencia: error al conectar listener de SMTC: {e}");
                }
                Some(mc)
            }
            Err(e) => {
                eprintln!("Advertencia: no se pudieron inicializar controles SMTC: {e}");
                None
            }
        }
    } else {
        None
    };

    let manager = Arc::new(MediaControlsManager::new(controls));
    app.manage(Arc::clone(&manager));

    let app_handle = app.clone();
    app.listen("player://state", move |event| {
        if let Ok(evt) = serde_json::from_str::<crate::state::PlayerStateEvent>(event.payload()) {
            sync_player_state(&app_handle, &evt);
        }
    });

    let state = app.state::<crate::state::AppState>();
    let initial_track_id = *state.current_track_id.lock().unwrap();
    let initial_status = *state.status.lock().unwrap();
    if let Some(track_id) = initial_track_id {
        let evt = crate::state::PlayerStateEvent {
            status: initial_status,
            track_id: Some(track_id),
            duration_ms: *state.duration_ms.lock().unwrap(),
            volume: *state.volume.lock().unwrap(),
        };
        sync_player_state(app, &evt);
    }

    Ok(manager)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_media_controls_manager_degradation() {
        let manager = MediaControlsManager::new(None);
        // Debe degradar limpiamente y no hacer panic
        manager.update_metadata(Some("Title"), Some("Artist"), None, None, None);
        manager.update_playback(crate::state::PlayerStatus::Playing, None);
        manager.update_playback(crate::state::PlayerStatus::Paused, None);
        manager.update_playback(crate::state::PlayerStatus::Stopped, None);
    }

    #[test]
    fn test_media_controls_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Arc<MediaControlsManager>>();
    }
}
