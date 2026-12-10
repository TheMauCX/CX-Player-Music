//! Integración con la bandeja del sistema (system tray).

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

/// Configura el icono en la bandeja del sistema y su menú contextual.
pub fn setup_tray<R: Runtime>(app: &AppHandle<R>) -> Result<(), Box<dyn std::error::Error>> {
    let play_pause = MenuItem::with_id(
        app,
        "toggle_play",
        "Reproducir / Pausar",
        true,
        None::<&str>,
    )?;
    let next = MenuItem::with_id(app, "next", "Siguiente", true, None::<&str>)?;
    let prev = MenuItem::with_id(app, "prev", "Anterior", true, None::<&str>)?;
    let show = MenuItem::with_id(app, "show", "Mostrar CX Player", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&play_pause, &next, &prev, &show, &quit])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "toggle_play" => {
                let state = app.state::<crate::state::AppState>();
                let _ = crate::commands::player_toggle(app.clone(), state);
            }
            "next" => {
                let state = app.state::<crate::state::AppState>();
                let _ = crate::commands::player_next(app.clone(), state);
            }
            "prev" => {
                let state = app.state::<crate::state::AppState>();
                let _ = crate::commands::player_prev(app.clone(), state);
            }
            "show" => {
                crate::os::light_tray::show_main_window(app);
            }
            "quit" => {
                let state = app.state::<crate::state::AppState>();
                crate::commands::save_session_snapshot(&state);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                let app = tray.app_handle();
                crate::os::light_tray::show_main_window(app);
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let _ = builder.build(app)?;

    Ok(())
}
