//! Atajos globales de teclado (WP48, `docs/contracts/ipc.md` §2.13).
//!
//! El plugin `tauri-plugin-global-shortcut` se registra en `lib.rs`; el registro y baja de las
//! combinaciones se hace **solo desde Rust** según `Settings.globalShortcutsEnabled` y
//! `Settings.globalShortcuts` (no se exponen `register`/`unregister` al frontend).
//!
//! Cada acción llama a la misma lógica interna que los comandos `player_*`. Se ejecuta en un
//! hilo propio para no bloquear el hilo de eventos del sistema ni el de audio.

use std::collections::HashSet;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::Manager;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::commands;
use crate::db::repo_tracks;
use crate::error::{AppError, AppResult};
use crate::events;
use crate::state::{
    AppState, PlayerStateEvent, PlayerStatus, ShortcutAction, ShortcutBinding, ShortcutStatus,
};

/// Paso del volumen con los atajos de subir/bajar (5 %).
const VOLUME_STEP: f32 = 0.05;
/// Intervalo mínimo entre dos ejecuciones de la misma acción (evita la repetición de teclas).
const ACTION_MIN_INTERVAL: Duration = Duration::from_millis(250);
/// Intervalo mínimo para el volumen, que sí admite pulsación mantenida.
const VOLUME_MIN_INTERVAL: Duration = Duration::from_millis(60);

/// Una combinación ya interpretada (o el motivo por el que no es válida).
#[derive(Debug)]
pub struct PlannedBinding {
    pub binding: ShortcutBinding,
    pub shortcut: Result<Shortcut, String>,
}

/// Interpreta las combinaciones y marca las repetidas dentro de la propia configuración.
pub fn plan_bindings(bindings: &[ShortcutBinding]) -> Vec<PlannedBinding> {
    let mut seen: HashSet<u32> = HashSet::new();
    bindings
        .iter()
        .map(|binding| {
            let shortcut = match Shortcut::from_str(binding.accelerator.trim()) {
                Ok(sc) => {
                    if seen.insert(sc.id()) {
                        Ok(sc)
                    } else {
                        Err("La combinación está repetida en otra acción".to_string())
                    }
                }
                Err(e) => Err(format!("Combinación no válida: {e}")),
            };
            PlannedBinding {
                binding: binding.clone(),
                shortcut,
            }
        })
        .collect()
}

/// Estado de las combinaciones cuando los atajos están desactivados: nada registrado, sin error.
pub fn disabled_statuses(bindings: &[ShortcutBinding]) -> Vec<ShortcutStatus> {
    bindings
        .iter()
        .map(|b| ShortcutStatus {
            action: b.action,
            accelerator: b.accelerator.clone(),
            registered: false,
            error: None,
        })
        .collect()
}

/// Limita la frecuencia de ejecución de cada acción.
#[derive(Debug, Default)]
pub struct Throttle {
    last: Vec<(ShortcutAction, Instant)>,
}

impl Throttle {
    /// `true` si la acción puede ejecutarse ahora (y registra la ejecución).
    pub fn allow(&mut self, action: ShortcutAction, now: Instant) -> bool {
        let min = match action {
            ShortcutAction::VolumeUp | ShortcutAction::VolumeDown => VOLUME_MIN_INTERVAL,
            _ => ACTION_MIN_INTERVAL,
        };
        if let Some((_, prev)) = self.last.iter_mut().find(|(a, _)| *a == action) {
            if now.saturating_duration_since(*prev) < min {
                return false;
            }
            *prev = now;
        } else {
            self.last.push((action, now));
        }
        true
    }
}

static THROTTLE: Mutex<Option<Throttle>> = Mutex::new(None);

fn throttle_allows(action: ShortcutAction) -> bool {
    let Ok(mut guard) = THROTTLE.lock() else {
        return true;
    };
    guard
        .get_or_insert_with(Throttle::default)
        .allow(action, Instant::now())
}

/// Nuevo volumen tras pulsar subir (`delta > 0`) o bajar (`delta < 0`), acotado a `0..=1`.
pub fn stepped_volume(current: f32, delta: f32) -> f32 {
    let next = current + delta;
    // Redondea a múltiplos de 1/100 para que 20 pulsaciones no acumulen error de coma flotante.
    ((next.clamp(0.0, 1.0)) * 100.0).round() / 100.0
}

/// Registra los atajos según `enabled` y `bindings` (dando de baja antes los anteriores) y
/// devuelve el estado de cada combinación.
pub fn apply<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    enabled: bool,
    bindings: &[ShortcutBinding],
) -> Vec<ShortcutStatus> {
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    if !enabled {
        return disabled_statuses(bindings);
    }

    plan_bindings(bindings)
        .into_iter()
        .map(|planned| {
            let action = planned.binding.action;
            let accelerator = planned.binding.accelerator.clone();
            let result = planned.shortcut.and_then(|shortcut| {
                shortcuts
                    .on_shortcut(shortcut, move |app, _shortcut, event| {
                        if event.state() == ShortcutState::Pressed {
                            dispatch(app, action);
                        }
                    })
                    .map_err(|e| format!("No se pudo registrar (¿la usa otra aplicación?): {e}"))
            });
            ShortcutStatus {
                action,
                accelerator,
                registered: result.is_ok(),
                error: result.err(),
            }
        })
        .collect()
}

/// Ejecuta la acción en un hilo propio (el manejador del atajo debe volver enseguida).
fn dispatch<R: tauri::Runtime>(app: &tauri::AppHandle<R>, action: ShortcutAction) {
    if !throttle_allows(action) {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("cx-shortcut-action".into())
        .spawn(move || {
            if let Err(err) = run_action(&app, action) {
                eprintln!("Atajo global {action:?}: {err}");
            }
        });
}

/// Lógica de cada acción: reutiliza las mismas funciones que los comandos `player_*`.
pub fn run_action<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    action: ShortcutAction,
) -> AppResult<()> {
    match action {
        ShortcutAction::Toggle => commands::player_toggle(app.clone(), app.state::<AppState>()),
        ShortcutAction::Next => commands::player_next(app.clone(), app.state::<AppState>()),
        ShortcutAction::Prev => commands::player_prev(app.clone(), app.state::<AppState>()),
        ShortcutAction::Stop => commands::player_stop(app.clone(), app.state::<AppState>()),
        ShortcutAction::VolumeUp => change_volume(app, VOLUME_STEP),
        ShortcutAction::VolumeDown => change_volume(app, -VOLUME_STEP),
        ShortcutAction::ToggleFavorite => toggle_favorite(app),
        ShortcutAction::ToggleMiniPlayer => {
            let state = app.state::<AppState>();
            let always_on_top = state
                .db
                .read(repo_tracks::get_settings)
                .map(|s| s.mini_player_always_on_top)
                .unwrap_or(true);
            let enable = !commands::MINI_MODE.load(std::sync::atomic::Ordering::Acquire);
            // Con `notify = true` el frontend recibe `app://enter-mini-mode` / `exit-mini-mode`.
            let _ = commands::apply_mini_mode_with_notify(app, enable, Some(always_on_top), true);
            Ok(())
        }
    }
}

fn change_volume<R: tauri::Runtime>(app: &tauri::AppHandle<R>, delta: f32) -> AppResult<()> {
    let state = app.state::<AppState>();
    let current = state
        .volume
        .lock()
        .map(|v| *v)
        .map_err(|_| AppError::Internal("Volumen no disponible".to_string()))?;
    let next = stepped_volume(current, delta);
    commands::player_set_volume(app.clone(), state, next)
}

fn toggle_favorite<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> AppResult<()> {
    let state = app.state::<AppState>();
    let track_id = state.current_track_id.lock().ok().and_then(|id| *id);
    let Some(track_id) = track_id else {
        return Ok(());
    };
    let detail = state
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, track_id))?;
    state
        .db
        .write(|conn| repo_tracks::set_track_favorite(conn, track_id, !detail.favorite))?;
    commands::maybe_trigger_auto_backup(&state.db);
    // No existe un evento de pista modificada: se reemite el estado del reproductor para que la
    // interfaz refresque la pista actual.
    let status = state
        .status
        .lock()
        .map(|s| *s)
        .unwrap_or(PlayerStatus::Stopped);
    let evt = PlayerStateEvent {
        status,
        track_id: Some(track_id),
        duration_ms: state.duration_ms.lock().ok().and_then(|d| *d),
        volume: state.volume.lock().map(|v| *v).unwrap_or(1.0),
    };
    let _ = events::emit_player_state(app, &evt);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Settings;

    fn binding(action: ShortcutAction, accel: &str) -> ShortcutBinding {
        ShortcutBinding {
            action,
            accelerator: accel.to_string(),
        }
    }

    #[test]
    fn default_shortcuts_all_parse_and_are_unique() {
        let defaults = Settings::default().global_shortcuts;
        assert_eq!(defaults.len(), 5);
        let planned = plan_bindings(&defaults);
        for p in &planned {
            assert!(
                p.shortcut.is_ok(),
                "{} no se interpreta: {:?}",
                p.binding.accelerator,
                p.shortcut
            );
        }
    }

    #[test]
    fn accelerators_generated_by_the_ui_parse() {
        // Mismos nombres que produce `acceleratorFromKeyEvent` en el frontend.
        let accelerators = [
            "Ctrl+Alt+Space",
            "Ctrl+Alt+Right",
            "Ctrl+Alt+Left",
            "Ctrl+Alt+Up",
            "Ctrl+Alt+Down",
            "Ctrl+Shift+M",
            "Alt+5",
            "Ctrl+F11",
            "Alt+Super+PageUp",
            "Ctrl+Alt+PageDown",
            "Ctrl+Alt+Home",
            "Ctrl+Alt+End",
            "Ctrl+Alt+Insert",
            "Ctrl+Alt+Delete",
            "Ctrl+Alt+Enter",
            "Ctrl+Alt+Tab",
            "Ctrl+Shift+Backspace",
        ];
        for accel in accelerators {
            assert!(
                Shortcut::from_str(accel).is_ok(),
                "el plugin no interpreta {accel}"
            );
        }
    }

    #[test]
    fn invalid_and_duplicate_accelerators_report_errors() {
        let planned = plan_bindings(&[
            binding(ShortcutAction::Toggle, "Ctrl+Alt+Space"),
            binding(ShortcutAction::Next, "Ctrl+Alt+Space"),
            binding(ShortcutAction::Prev, "Ctrl+Alt+NoExiste"),
            binding(ShortcutAction::Stop, ""),
        ]);
        assert!(planned[0].shortcut.is_ok());
        assert!(planned[1]
            .shortcut
            .as_ref()
            .unwrap_err()
            .contains("repetida"));
        assert!(planned[2]
            .shortcut
            .as_ref()
            .unwrap_err()
            .contains("no válida"));
        assert!(planned[3].shortcut.is_err());
    }

    #[test]
    fn binding_serialization_uses_contract_names() {
        let value = serde_json::to_value(binding(ShortcutAction::VolumeUp, "Ctrl+Alt+Up")).unwrap();
        assert_eq!(
            value,
            serde_json::json!({ "action": "volumeUp", "accelerator": "Ctrl+Alt+Up" })
        );
        let back: ShortcutBinding = serde_json::from_value(
            serde_json::json!({ "action": "toggleMiniPlayer", "accelerator": "Ctrl+Shift+M" }),
        )
        .unwrap();
        assert_eq!(back.action, ShortcutAction::ToggleMiniPlayer);

        let status = ShortcutStatus {
            action: ShortcutAction::ToggleFavorite,
            accelerator: "Ctrl+Alt+F".to_string(),
            registered: false,
            error: Some("ocupada".to_string()),
        };
        let json = serde_json::to_value(status).unwrap();
        assert_eq!(json["action"], "toggleFavorite");
        assert_eq!(json["registered"], false);
        assert_eq!(json["error"], "ocupada");
    }

    #[test]
    fn disabled_statuses_report_not_registered_without_error() {
        let defaults = Settings::default().global_shortcuts;
        let statuses = disabled_statuses(&defaults);
        assert_eq!(statuses.len(), defaults.len());
        assert!(statuses.iter().all(|s| !s.registered && s.error.is_none()));
    }

    #[test]
    fn throttle_blocks_rapid_repeats_only() {
        let mut t = Throttle::default();
        let t0 = Instant::now();
        assert!(t.allow(ShortcutAction::Toggle, t0));
        assert!(!t.allow(ShortcutAction::Toggle, t0 + Duration::from_millis(100)));
        // Otra acción no se ve afectada.
        assert!(t.allow(ShortcutAction::Next, t0 + Duration::from_millis(100)));
        assert!(t.allow(ShortcutAction::Toggle, t0 + Duration::from_millis(300)));
        // El volumen admite pulsación mantenida.
        assert!(t.allow(ShortcutAction::VolumeUp, t0));
        assert!(t.allow(ShortcutAction::VolumeUp, t0 + Duration::from_millis(70)));
    }

    #[test]
    fn stepped_volume_is_clamped_and_exact() {
        assert_eq!(stepped_volume(0.5, VOLUME_STEP), 0.55);
        assert_eq!(stepped_volume(0.98, VOLUME_STEP), 1.0);
        assert_eq!(stepped_volume(0.02, -VOLUME_STEP), 0.0);
        let mut v = 0.0_f32;
        for _ in 0..20 {
            v = stepped_volume(v, VOLUME_STEP);
        }
        assert_eq!(v, 1.0);
    }
}
