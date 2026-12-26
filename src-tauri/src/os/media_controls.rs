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
                let res = controls.set_metadata(metadata);
                if let Err(err) = res {
                    eprintln!("Advertencia: error en SMTC set_metadata (con portada): {err}");
                    if cover_url.is_some() {
                        let fallback = MediaMetadata {
                            title,
                            artist,
                            album,
                            cover_url: None,
                            duration,
                        };
                        if let Err(err2) = controls.set_metadata(fallback) {
                            eprintln!(
                                "Advertencia: error en SMTC set_metadata (sin portada): {err2}"
                            );
                        }
                    }
                }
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
                if let Err(err) = controls.set_playback(playback) {
                    eprintln!("Advertencia: error en SMTC set_playback: {err}");
                }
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
            let _ = crate::commands::player_seek(app.clone(), state, pos.0.as_millis() as u64);
        }
        MediaControlEvent::Seek(direction) => {
            let current_pos = *state.last_position_ms.lock().unwrap();
            let step = 5000u64;
            let target = match direction {
                SeekDirection::Forward => current_pos.saturating_add(step),
                SeekDirection::Backward => current_pos.saturating_sub(step),
            };
            let _ = crate::commands::player_seek(app.clone(), state, target);
        }
        _ => {}
    }
}

/// Convierte una ruta local (o nombre relativo en caché) o URL remota en una `cover_url` válida
/// para `souvlaki` 0.9.x en Windows.
///
/// Importante: en Windows, `souvlaki` hace `url.trim_start_matches("file://")` y pasa el resto
/// literalmente a `StorageFile::GetFileFromPathAsync(...)`. Por eso para archivos locales se
/// debe usar `file://C:\ruta\con\barras\invertidas.jpg` (sin `/` inicial ni percent-encoding);
/// para URLs remotas se conserva `https://...`.
fn resolve_smtc_cover_url(raw: &str, cache_dir: &std::path::Path) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Some(trimmed.to_string());
    }

    let stripped = if let Some(rest) = trimmed.strip_prefix("file:///") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("file://") {
        rest
    } else {
        trimmed
    };

    let path = std::path::Path::new(stripped);
    let resolved = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cache_dir.join(path)
    };
    Some(encode_souvlaki_file_url(&resolved))
}

#[cfg(target_os = "windows")]
fn encode_souvlaki_file_url(path: &std::path::Path) -> String {
    let win_path = path.to_string_lossy().replace('/', "\\");
    format!("file://{win_path}")
}

#[cfg(not(target_os = "windows"))]
fn encode_souvlaki_file_url(path: &std::path::Path) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    if normalized.starts_with('/') {
        format!("file://{normalized}")
    } else {
        format!("file:///{normalized}")
    }
}

/// Re-sincroniza únicamente la posición del timeline en SMTC (por ejemplo al hacer `seek`).
pub fn sync_position<R: Runtime>(app: &AppHandle<R>, position_ms: u64) {
    if let Some(manager) = app.try_state::<Arc<MediaControlsManager>>() {
        let state = app.state::<crate::state::AppState>();
        let status = state
            .status
            .lock()
            .map(|g| *g)
            .unwrap_or(crate::state::PlayerStatus::Stopped);
        manager.update_playback(status, Some(Duration::from_millis(position_ms)));
    }
}

/// Devuelve la URL local de la portada por defecto (logo CX Player) guardada una sola vez en
/// caché. Se usa porque `souvlaki` 0.9.x omite `SetThumbnail` cuando `cover_url` es `None`,
/// dejando pegada la portada de la canción anterior en Windows SMTC.
fn ensure_default_cover_url(cache_dir: &std::path::Path) -> Option<String> {
    static DEFAULT_COVER: &[u8] = include_bytes!("../../icons/128x128.png");
    let path = cache_dir.join("cx-smtc-default.png");
    let needs_write = std::fs::metadata(&path)
        .map(|m| m.len() != DEFAULT_COVER.len() as u64)
        .unwrap_or(true);
    if needs_write {
        let _ = std::fs::create_dir_all(cache_dir);
        if std::fs::write(&path, DEFAULT_COVER).is_err() {
            return None;
        }
    }
    Some(encode_souvlaki_file_url(&path))
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn fallback_title_from_path(raw_path: &str) -> Option<String> {
    let stem = std::path::Path::new(raw_path).file_stem()?.to_str()?.trim();
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_string())
    }
}

/// Sincroniza el estado actual del reproductor (local y online) con los controles SMTC.
/// Publica siempre metadatos ANTES del estado de reproducción, y envía cadenas vacías `""` y
/// portada por defecto cuando faltan campos porque `souvlaki` 0.9.x ignora `None` en Windows y
/// deja pegados el título, artista, álbum y portada de la pista anterior.
pub fn sync_player_state<R: Runtime>(app: &AppHandle<R>, evt: &crate::state::PlayerStateEvent) {
    if let Some(manager) = app.try_state::<Arc<MediaControlsManager>>() {
        let state = app.state::<crate::state::AppState>();
        let position = Some(Duration::from_millis(
            state.last_position_ms.lock().map(|g| *g).unwrap_or(0),
        ));

        if let Some(track_id) = evt.track_id {
            if let Ok(track) = state
                .db
                .read(|conn| crate::db::repo_tracks::get_track_detail(conn, track_id))
            {
                let fallback_title = fallback_title_from_path(&track.path);
                let title = non_empty(track.title.as_deref())
                    .or(fallback_title.as_deref())
                    .unwrap_or("CX Player");
                let artist = non_empty(track.artist.as_deref()).unwrap_or("");
                let album = non_empty(track.album.as_deref()).unwrap_or("");
                let cover_url = track
                    .artwork_path
                    .as_deref()
                    .and_then(|p| resolve_smtc_cover_url(p, &state.cache_dir))
                    .or_else(|| ensure_default_cover_url(&state.cache_dir));
                let dur = track
                    .duration_ms
                    .or(evt.duration_ms)
                    .filter(|d| *d > 0)
                    .map(|d| Duration::from_millis(d as u64));
                manager.update_metadata(
                    Some(title),
                    Some(artist),
                    Some(album),
                    cover_url.as_deref(),
                    dur,
                );
            }
        } else if let Some(online) = crate::online::resolver::active_online_metadata() {
            let title = non_empty(Some(online.title.as_str())).unwrap_or("CX Player");
            let artist = non_empty(Some(online.artist.as_str())).unwrap_or("");
            let album = non_empty(online.album.as_deref()).unwrap_or("");
            let cover_url = online
                .thumbnail_url
                .as_deref()
                .and_then(|p| resolve_smtc_cover_url(p, &state.cache_dir))
                .or_else(|| ensure_default_cover_url(&state.cache_dir));
            let dur = online
                .duration_ms
                .or(evt.duration_ms)
                .filter(|d| *d > 0)
                .map(|d| Duration::from_millis(d as u64));
            manager.update_metadata(
                Some(title),
                Some(artist),
                Some(album),
                cover_url.as_deref(),
                dur,
            );
        } else if evt.status == crate::state::PlayerStatus::Stopped {
            let default_cover = ensure_default_cover_url(&state.cache_dir);
            manager.update_metadata(
                Some(""),
                Some(""),
                Some(""),
                default_cover.as_deref(),
                Some(Duration::ZERO),
            );
        }

        manager.update_playback(evt.status, position);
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

    #[test]
    fn test_resolve_smtc_cover_url() {
        let cache = std::path::Path::new(r"C:\Users\Test\AppData\Local\CX Player\covers");
        assert_eq!(
            resolve_smtc_cover_url("https://i.ytimg.com/vi/abc/hq720.jpg", cache),
            Some("https://i.ytimg.com/vi/abc/hq720.jpg".to_string())
        );
        #[cfg(target_os = "windows")]
        {
            assert_eq!(
                resolve_smtc_cover_url(r"C:\Mi Música\portada 1.jpg", cache),
                Some(r"file://C:\Mi Música\portada 1.jpg".to_string())
            );
            assert_eq!(
                resolve_smtc_cover_url("file:///C:/Mi Música/portada 1.jpg", cache),
                Some(r"file://C:\Mi Música\portada 1.jpg".to_string())
            );
            assert_eq!(
                resolve_smtc_cover_url("deadbeef.jpg", cache),
                Some(
                    r"file://C:\Users\Test\AppData\Local\CX Player\covers\deadbeef.jpg".to_string()
                )
            );
        }
        assert_eq!(resolve_smtc_cover_url("   ", cache), None);
    }
}
