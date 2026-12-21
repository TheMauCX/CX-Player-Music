use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use tauri::Manager;

pub mod audio;
pub mod commands;
pub mod db;
pub mod downloads;
pub mod error;
pub mod events;
pub mod hooks;
pub mod integrations;
pub mod library;
pub mod online;
pub mod os;
pub mod queue;
pub mod state;

use audio::analyzer::AnalyzerWorker;
use audio::AudioEngine;
use db::Db;
use error::AppError;
use queue::QueueManager;
use state::AppState;

fn process_audio_events<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    events_rx: std::sync::mpsc::Receiver<audio::EngineEvent>,
    analyzer_worker: AnalyzerWorker,
) {
    while let Ok(evt) = events_rx.recv() {
        let state = app.state::<AppState>();
        match evt {
            audio::EngineEvent::TrackEnded => {
                // Si está sonando una pista online (fuera de SQLite), nos detenemos limpio
                // en lugar de saltar a la cola local anterior.
                let current_id = *state.current_track_id.lock().unwrap();
                if current_id.is_none() {
                    analyzer_worker.set_playing(false);
                    let _ = state
                        .audio_engine
                        .lock()
                        .unwrap()
                        .send(audio::AudioCommand::Stop);
                    *state.status.lock().unwrap() = state::PlayerStatus::Stopped;
                    *state.last_position_ms.lock().unwrap() = 0;
                    let evt = state::PlayerStateEvent {
                        status: state::PlayerStatus::Stopped,
                        track_id: None,
                        duration_ms: *state.duration_ms.lock().unwrap(),
                        volume: *state.volume.lock().unwrap(),
                    };
                    let _ = events::emit_player_state(&app, &evt);
                    os::media_controls::sync_player_state(&app, &evt);
                    continue;
                }

                // WP44 (§2.11): registra la escucha según el umbral (cuenta o `skipped`).
                commands::audio_v3::finish_listen(&app, &state);
                if let Some(track_id) = current_id {
                    let duration = state.duration_ms.lock().unwrap().unwrap_or(0);
                    if duration >= 1_200_000 {
                        let _ = state.db.write(|conn| {
                            db::repo_tracks::set_track_resume_pos(conn, track_id, None)
                        });
                    }
                }

                // WP50: `advance_on_ended` gestiona `repeatN` (repite la misma pista y decrementa);
                // `play_track_internal` abre una escucha nueva por cada repetición.
                let next_id = state.queue.lock().unwrap().advance_on_ended();
                let q_state = state.queue.lock().unwrap().state().clone();
                let _ = events::emit_queue_changed(&app, &q_state);
                if let Some(id) = next_id {
                    let _ = commands::play_track_internal(&app, &state, id);
                } else {
                    analyzer_worker.set_playing(false);
                    let _ = state
                        .audio_engine
                        .lock()
                        .unwrap()
                        .send(audio::AudioCommand::Stop);
                    *state.status.lock().unwrap() = state::PlayerStatus::Stopped;
                    let evt = state::PlayerStateEvent {
                        status: state::PlayerStatus::Stopped,
                        track_id: *state.current_track_id.lock().unwrap(),
                        duration_ms: *state.duration_ms.lock().unwrap(),
                        volume: *state.volume.lock().unwrap(),
                    };
                    let _ = events::emit_player_state(&app, &evt);
                    os::media_controls::sync_player_state(&app, &evt);
                    commands::save_session_snapshot(&state);
                }
            }
            audio::EngineEvent::TrackTransitioned { duration_ms } => {
                // WP44 (§2.11): cierra la escucha de la pista que acaba de terminar.
                commands::audio_v3::finish_listen(&app, &state);
                if let Some(track_id) = *state.current_track_id.lock().unwrap() {
                    let duration = state.duration_ms.lock().unwrap().unwrap_or(0);
                    if duration >= 1_200_000 {
                        let _ = state.db.write(|conn| {
                            db::repo_tracks::set_track_resume_pos(conn, track_id, None)
                        });
                    }
                }

                // WP50: `repeatN` repite la pista en gapless (la precarga ya era la misma pista);
                // `begin_listen` reinicia el `ListenTracker`: cada repetición es una escucha nueva.
                let next_id = state.queue.lock().unwrap().advance_on_ended();
                let q_state = state.queue.lock().unwrap().state().clone();
                let _ = events::emit_queue_changed(&app, &q_state);

                *state.current_track_id.lock().unwrap() = next_id;
                *state.duration_ms.lock().unwrap() = duration_ms;
                *state.status.lock().unwrap() = state::PlayerStatus::Playing;
                *state.last_position_ms.lock().unwrap() = 0;
                analyzer_worker.set_playing(true);

                if let Some(nid) = next_id {
                    commands::audio_v3::begin_listen(&state, nid, duration_ms);
                    hooks::on_now_playing(&app, nid);
                    if let Ok(detail) = state
                        .db
                        .read(|conn| db::repo_tracks::get_track_detail(conn, nid))
                    {
                        let settings = state
                            .db
                            .read(db::repo_tracks::get_settings)
                            .unwrap_or_default();
                        let _ = state.audio_engine.lock().unwrap().send(
                            audio::AudioCommand::SetReplayGain {
                                enabled: settings.replaygain_enabled,
                                track_gain_db: detail.replaygain_db.map(|v| v as f32),
                                preamp_db: settings.replaygain_preamp_db,
                            },
                        );
                        // WP44: EQ por pista (`perTrackEq` + `track.eqPresetId`) o el global.
                        commands::audio_v3::apply_eq_for_track(&state, &settings, Some(&detail));

                        if detail.duration_ms.unwrap_or(0) >= 1_200_000
                            && detail.resume_pos_ms.unwrap_or(0) > 5_000
                        {
                            let resume_pos = detail.resume_pos_ms.unwrap() as u64;
                            *state.last_position_ms.lock().unwrap() = resume_pos;
                            let _ =
                                state
                                    .audio_engine
                                    .lock()
                                    .unwrap()
                                    .send(audio::AudioCommand::Seek(
                                        std::time::Duration::from_millis(resume_pos),
                                    ));
                        }
                    }
                }

                commands::refresh_next_preload(&state);

                let evt = state::PlayerStateEvent {
                    status: state::PlayerStatus::Playing,
                    track_id: next_id,
                    duration_ms,
                    volume: *state.volume.lock().unwrap(),
                };
                let _ = events::emit_player_state(&app, &evt);
                os::media_controls::sync_player_state(&app, &evt);
                commands::save_session_snapshot(&state);
                commands::trigger_drive_preread(Arc::clone(&state.db), Arc::clone(&state.queue));
                commands::audio_v3::emit_audio_path_deferred(&app);
            }
            audio::EngineEvent::Position(pos) => {
                *state.last_position_ms.lock().unwrap() = pos.position_ms;
                commands::audio_v3::track_listen_position(&state, pos.position_ms);
                if matches!(
                    *state.status.lock().unwrap(),
                    state::PlayerStatus::Playing | state::PlayerStatus::Paused
                ) {
                    let _ = events::emit_player_position(&app, &pos);
                }

                if let Some(track_id) = *state.current_track_id.lock().unwrap() {
                    if let Some(dur_ms) = *state.duration_ms.lock().unwrap() {
                        if dur_ms >= 1_200_000 {
                            if (pos.position_ms as i64) >= dur_ms - 15_000 {
                                let _ = state.db.write(|conn| {
                                    db::repo_tracks::set_track_resume_pos(conn, track_id, None)
                                });
                            } else if pos.position_ms % 5000 < 300 {
                                let _ = state.db.write(|conn| {
                                    db::repo_tracks::set_track_resume_pos(
                                        conn,
                                        track_id,
                                        Some(pos.position_ms as i64),
                                    )
                                });
                            }
                        }
                    }
                }
            }
            audio::EngineEvent::StateChanged {
                status,
                duration_ms: dur,
                volume: vol,
            } => {
                *state.status.lock().unwrap() = status;
                analyzer_worker.set_playing(status == state::PlayerStatus::Playing);
                if dur.is_some() {
                    *state.duration_ms.lock().unwrap() = dur;
                }
                *state.volume.lock().unwrap() = vol;
                let evt = state::PlayerStateEvent {
                    status,
                    track_id: *state.current_track_id.lock().unwrap(),
                    duration_ms: *state.duration_ms.lock().unwrap(),
                    volume: vol,
                };
                let _ = events::emit_player_state(&app, &evt);
                os::media_controls::sync_player_state(&app, &evt);
                // WP44: la ruta de audio cambia al cargar una pista y al detener la reproducción.
                if matches!(
                    status,
                    state::PlayerStatus::Playing | state::PlayerStatus::Stopped
                ) {
                    commands::audio_v3::emit_audio_path_deferred(&app);
                }
            }
            audio::EngineEvent::Error { code, message } => {
                analyzer_worker.set_playing(false);
                // La pista no llegó a sonar: no se registra ni escucha ni salto.
                commands::audio_v3::discard_listen(&state);
                let err = state::PlayerErrorEvent {
                    track_id: *state.current_track_id.lock().unwrap(),
                    code,
                    message,
                };
                let _ = events::emit_player_error(&app, &err);
                *state.status.lock().unwrap() = state::PlayerStatus::Stopped;
                let evt = state::PlayerStateEvent {
                    status: state::PlayerStatus::Stopped,
                    track_id: *state.current_track_id.lock().unwrap(),
                    duration_ms: *state.duration_ms.lock().unwrap(),
                    volume: *state.volume.lock().unwrap(),
                };
                let _ = events::emit_player_state(&app, &evt);
                os::media_controls::sync_player_state(&app, &evt);
            }
            // WP44: pausa si `pauseOnHeadphoneDisconnect` y avisa del cambio de ruta de audio.
            audio::EngineEvent::DeviceLost { .. } => {
                commands::audio_v3::handle_device_lost(&app, &state);
            }
            audio::EngineEvent::DeviceChanged { .. } => {
                commands::audio_v3::emit_audio_path_deferred(&app);
            }
        }
    }
}

/// Sirve las miniaturas de portada de la caché mediante el esquema `cxcover://<sha1>.jpg`.
///
/// Solo acepta nombres `<40 hex>.jpg` dentro de `<cache>/covers`, por lo que no hay path traversal.
fn serve_cover<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::{header, Response, StatusCode};

    let respond = |status: StatusCode, body: Vec<u8>| {
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
            .body(body)
            .unwrap_or_else(|_| Response::new(Vec::new()))
    };

    let name = request.uri().path().trim_start_matches('/');
    let is_valid = name.len() == 44
        && name.ends_with(".jpg")
        && name[..40].bytes().all(|b| b.is_ascii_hexdigit());
    if !is_valid {
        return respond(StatusCode::BAD_REQUEST, Vec::new());
    }

    let Ok(cache_dir) = app.path().app_cache_dir() else {
        return respond(StatusCode::INTERNAL_SERVER_ERROR, Vec::new());
    };
    match std::fs::read(cache_dir.join("covers").join(name)) {
        Ok(bytes) => respond(StatusCode::OK, bytes),
        Err(_) => respond(StatusCode::NOT_FOUND, Vec::new()),
    }
}

/// Sirve videoclips y portadas animadas aprobadas mediante `cxvideo://<sha1>.<ext>` con soporte
/// completo asíncrono de `Range` (`206 Partial Content`) tanto para archivos locales como para
/// proxy HTTP directo 720p (`VISIONOS`/`IOS_PRODUCER`) sin bloquear el hilo de WebView2.
async fn serve_video(request: tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    use tauri::http::{header, Response, StatusCode};

    let err_resp = |status: StatusCode| {
        Response::builder()
            .status(status)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::CACHE_CONTROL, "no-store")
            .body(Vec::new())
            .unwrap_or_else(|_| Response::new(Vec::new()))
    };

    let token = request.uri().path().trim_start_matches('/');
    let Some(entry) = library::animated_cover::resolve_registered_video(token) else {
        return err_resp(StatusCode::NOT_FOUND);
    };

    let range_header = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    match entry {
        library::animated_cover::VideoEntry::LocalFile(path) => {
            let Ok(mut file) = std::fs::File::open(&path) else {
                return err_resp(StatusCode::NOT_FOUND);
            };
            let Ok(meta) = file.metadata() else {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR);
            };
            let total_len = meta.len();
            if total_len == 0 {
                return err_resp(StatusCode::NOT_FOUND);
            }

            let content_type = if token.ends_with(".webm") {
                "video/webm"
            } else {
                "video/mp4"
            };

            const MAX_CHUNK: u64 = 2 * 1024 * 1024;
            if let Some(ref range_val) = range_header {
                if let Some(spec) = range_val.strip_prefix("bytes=") {
                    let mut parts = spec.splitn(2, '-');
                    let start = parts
                        .next()
                        .and_then(|s| s.trim().parse::<u64>().ok())
                        .unwrap_or(0);
                    if start >= total_len {
                        return Response::builder()
                            .status(StatusCode::RANGE_NOT_SATISFIABLE)
                            .header(header::CONTENT_RANGE, format!("bytes */{total_len}"))
                            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                            .body(Vec::new())
                            .unwrap_or_else(|_| Response::new(Vec::new()));
                    }
                    let req_end = parts
                        .next()
                        .and_then(|s| s.trim().parse::<u64>().ok())
                        .unwrap_or_else(|| (start + MAX_CHUNK - 1).min(total_len - 1));
                    let end = req_end.min(start + MAX_CHUNK - 1).min(total_len - 1);
                    let len = (end - start + 1) as usize;
                    let mut buf = vec![0u8; len];
                    if file.seek(SeekFrom::Start(start)).is_err()
                        || file.read_exact(&mut buf).is_err()
                    {
                        return err_resp(StatusCode::INTERNAL_SERVER_ERROR);
                    }
                    return Response::builder()
                        .status(StatusCode::PARTIAL_CONTENT)
                        .header(header::CONTENT_TYPE, content_type)
                        .header(header::ACCEPT_RANGES, "bytes")
                        .header(header::CONTENT_LENGTH, len.to_string())
                        .header(
                            header::CONTENT_RANGE,
                            format!("bytes {start}-{end}/{total_len}"),
                        )
                        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                        .body(buf)
                        .unwrap_or_else(|_| Response::new(Vec::new()));
                }
            }

            let len = total_len.min(MAX_CHUNK) as usize;
            let mut buf = vec![0u8; len];
            if file.read_exact(&mut buf).is_err() {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR);
            }
            let status = if (len as u64) < total_len {
                StatusCode::PARTIAL_CONTENT
            } else {
                StatusCode::OK
            };
            let mut builder = Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, content_type)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_LENGTH, len.to_string())
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
            if status == StatusCode::PARTIAL_CONTENT {
                builder = builder.header(
                    header::CONTENT_RANGE,
                    format!("bytes 0-{}/{total_len}", len.saturating_sub(1)),
                );
            }
            builder
                .body(buf)
                .unwrap_or_else(|_| Response::new(Vec::new()))
        }
        library::animated_cover::VideoEntry::RemoteHttp {
            url,
            user_agent,
            content_length,
        } => {
            // Proxy HTTP por rangos de hasta 1 MiB hacia googlevideo (`VISIONOS` H.264 720p).
            const REMOTE_CHUNK: u64 = 1024 * 1024;
            let total_opt = content_length;
            let (start, end) = if let Some(ref range_val) = range_header {
                if let Some(spec) = range_val.strip_prefix("bytes=") {
                    let mut parts = spec.splitn(2, '-');
                    let s = parts
                        .next()
                        .and_then(|v| v.trim().parse::<u64>().ok())
                        .unwrap_or(0);
                    let default_e = s + REMOTE_CHUNK - 1;
                    let req_e = parts
                        .next()
                        .and_then(|v| v.trim().parse::<u64>().ok())
                        .unwrap_or(default_e);
                    let capped = req_e.min(s + REMOTE_CHUNK - 1);
                    let final_e = match total_opt {
                        Some(tot) if tot > 0 => capped.min(tot - 1),
                        _ => capped,
                    };
                    (s, final_e)
                } else {
                    (0, REMOTE_CHUNK - 1)
                }
            } else {
                let final_e = match total_opt {
                    Some(tot) if tot > 0 => (REMOTE_CHUNK - 1).min(tot - 1),
                    _ => REMOTE_CHUNK - 1,
                };
                (0, final_e)
            };

            if let Some(tot) = total_opt {
                if start >= tot {
                    return Response::builder()
                        .status(StatusCode::RANGE_NOT_SATISFIABLE)
                        .header(header::CONTENT_RANGE, format!("bytes */{tot}"))
                        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                        .body(Vec::new())
                        .unwrap_or_else(|_| Response::new(Vec::new()));
                }
            }

            // Usar cabecera estándar HTTP `Range: bytes=start-end` (googlevideo rechaza `?range=`
            // con 403 en bloques posteriores al primer MiB, lo que congelaba el video al hacer seek).
            static PROXY_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
            let client = PROXY_CLIENT.get_or_init(|| {
                reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(15))
                    .build()
                    .unwrap_or_else(|_| reqwest::Client::new())
            });
            let fetched = async {
                let resp = client
                    .get(&url)
                    .header(reqwest::header::USER_AGENT, &user_agent)
                    .header(reqwest::header::RANGE, format!("bytes={start}-{end}"))
                    .send()
                    .await
                    .ok()?;
                let st = resp.status();
                if !st.is_success() && st != reqwest::StatusCode::PARTIAL_CONTENT {
                    return None;
                }
                let parsed_total = resp
                    .headers()
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|cr| cr.rsplit('/').next())
                    .and_then(|tot| tot.trim().parse::<u64>().ok())
                    .filter(|n| *n > 0);
                let bytes = resp.bytes().await.ok()?;
                Some((bytes, parsed_total))
            }
            .await;
            let Some((bytes, parsed_total)) = fetched else {
                return err_resp(StatusCode::BAD_GATEWAY);
            };
            if bytes.is_empty() {
                return err_resp(StatusCode::NOT_FOUND);
            }
            let actual_end = start + (bytes.len() as u64).saturating_sub(1);
            let total_str = total_opt
                .or(parsed_total)
                .map(|t| t.to_string())
                .unwrap_or_else(|| "*".to_string());
            Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, "video/mp4")
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_LENGTH, bytes.len().to_string())
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {start}-{actual_end}/{total_str}"),
                )
                .header(header::CACHE_CONTROL, "private, max-age=180")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(bytes.to_vec())
                .unwrap_or_else(|_| Response::new(Vec::new()))
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Identidad en la barra de tareas antes de crear ventanas (botones y jump list).
    os::taskbar::set_app_user_model_id();
    let builder = tauri::Builder::default()
        .on_window_event(|window, event| {
            // Modo ligero en bandeja: cerrar con `close_to_tray` destruye el WebView (libera los
            // procesos `msedgewebview2.exe`) y la app sigue viva en la bandeja.
            if window.label() == os::light_tray::MAIN_LABEL {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    let app = window.app_handle();
                    let state = app.state::<AppState>();
                    let close_to_tray = state
                        .db
                        .read(db::repo_tracks::get_settings)
                        .map(|s| s.close_to_tray)
                        .unwrap_or(true);
                    let in_mini = commands::MINI_MODE.load(std::sync::atomic::Ordering::Acquire);
                    if os::light_tray::should_release_on_close(close_to_tray, in_mini) {
                        os::light_tray::mark_released(app);
                    } else if close_to_tray {
                        api.prevent_close();
                        if let Some(w) = app.get_webview_window(os::light_tray::MAIN_LABEL) {
                            os::light_tray::hide_main_window(&w);
                        }
                    } else {
                        commands::save_session_snapshot(&state);
                    }
                    return;
                }
            }
            if window.label() != "main" || !matches!(event, tauri::WindowEvent::Resized(_)) {
                return;
            }

            // Descarta eventos `Resized` reentrantes o rezagados autogenerados durante la transición.
            if commands::is_mini_transition_active() {
                return;
            }

            let in_mini_mode = commands::MINI_MODE.load(std::sync::atomic::Ordering::Acquire);
            let app = window.app_handle();

            // Si está en modo mini-player y el usuario maximiza o agranda la ventana nativa,
            // se restaura el tamaño normal guardado y se regresa la UI al modo normal del reproductor.
            if in_mini_mode {
                if window.is_minimized().unwrap_or(false) {
                    return;
                }
                let is_max = window.is_maximized().unwrap_or(false);
                // Se compara en píxeles lógicos: con escalado de pantalla (125 %, 150 %…) el
                // mini-player de 320×96 mide más en píxeles físicos y no debe confundirse con "grande".
                let scale = window.scale_factor().unwrap_or(1.0);
                let logical = window
                    .inner_size()
                    .map(|size| size.to_logical::<f64>(scale))
                    .unwrap_or_default();
                if commands::should_exit_mini_mode(is_max, logical.width, logical.height) {
                    commands::apply_mini_mode_with_notify(app, false, None, true);
                }
                return;
            }

            // Minimizar la ventana principal la convierte en el mini-player solo si está activado.
            if window.is_minimized().unwrap_or(false) {
                let settings = app
                    .state::<AppState>()
                    .db
                    .read(db::repo_tracks::get_settings)
                    .unwrap_or_default();
                if settings.minimize_to_mini_player {
                    commands::apply_mini_mode_with_notify(
                        app,
                        true,
                        Some(settings.mini_player_always_on_top),
                        true,
                    );
                }
                return;
            }

            // En modo normal (no minimizada ni maximizada), guardamos el tamaño lógico actual
            // para restaurarlo exactamente al volver desde el mini-player.
            if !window.is_maximized().unwrap_or(false) {
                let scale = window.scale_factor().unwrap_or(1.0);
                if let Ok(size) = window.inner_size() {
                    let logical = size.to_logical::<f64>(scale);
                    commands::record_normal_window_size(
                        false,
                        false,
                        logical.width,
                        logical.height,
                    );
                }
            }
        })
        .register_uri_scheme_protocol("cxcover", |ctx, request| {
            serve_cover(ctx.app_handle(), request)
        })
        .register_asynchronous_uri_scheme_protocol("cxvideo", |_ctx, request, responder| {
            tauri::async_runtime::spawn(async move {
                responder.respond(serve_video(request).await);
            });
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        .difference(tauri_plugin_window_state::StateFlags::DECORATIONS)
                        .difference(tauri_plugin_window_state::StateFlags::VISIBLE),
                )
                .build(),
        )
        // WP48: atajos globales (se registran solo desde Rust según `Settings`).
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            // Tareas del clic derecho en la barra de tareas: actuar sin mostrar la ventana.
            if let Some(action) = os::taskbar::media_action_from_args(&argv) {
                os::taskbar::run_action(app, action);
                return;
            }
            os::light_tray::show_main_window(app);
            os::handle_cli_args(app, &argv, &cwd);
        }))
        .setup(|app| {
            let app_handle = app.handle().clone();
            let cli_args: Vec<String> = std::env::args().collect();
            let cli_cwd = std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let has_cli_audio = os::has_cli_audio_files(&cli_args, &cli_cwd);

            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("cx_player_data"));
            let _ = std::fs::create_dir_all(&data_dir);
            let db_path = data_dir.join("cx_player.db");
            let db = Arc::new(Db::open(db_path)?);

            let cache_dir = app
                .path()
                .app_cache_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("cx_player_cache"))
                .join("covers");
            let _ = std::fs::create_dir_all(&cache_dir);

            // Completa la fecha de creación de pistas indexadas antes del esquema v4.
            {
                let db = Arc::clone(&db);
                std::thread::spawn(move || {
                    let _ = library::scanner::backfill_track_ctime(&db);
                });
            }

            // Restaura (una sola vez) las portadas propias de cada pista desde sus archivos.
            {
                let db = Arc::clone(&db);
                let cache_dir = cache_dir.clone();
                std::thread::spawn(move || {
                    library::covers::repair_track_covers_once(&db, &cache_dir)
                });
            }

            let (audio_engine, engine_channels) = AudioEngine::spawn_default()?;
            let audio_engine = Arc::new(Mutex::new(audio_engine));

            let (queue_manager, initial_pos, initial_vol) =
                match queue::SessionSnapshot::load_from_db(&db)? {
                    Some(snapshot) if has_cli_audio => {
                        // Al abrir un archivo desde el SO, no restauramos la pista/cola anterior
                        // para evitar el estado fantasma y empezar directo con el archivo abierto.
                        (QueueManager::new(), 0, snapshot.volume)
                    }
                    Some(snapshot) => {
                        let qm = QueueManager::from_state(snapshot.queue);
                        (qm, snapshot.position_ms, snapshot.volume)
                    }
                    None => (QueueManager::new(), 0, 1.0),
                };

            let queue = Arc::new(Mutex::new(queue_manager));
            let tools_dir = data_dir.join("tools");
            let default_downloads_dir = app
                .path()
                .audio_dir()
                .unwrap_or_else(|_| data_dir.clone())
                .join("CX Descargas");
            let state = AppState::new(
                Arc::clone(&db),
                Arc::clone(&audio_engine),
                Arc::clone(&queue),
                cache_dir,
            )
            .with_download_dirs(tools_dir, default_downloads_dir);
            state
                .download_manager
                .set_emitter(Arc::new(downloads::TauriDownloadEmitter::new(
                    app_handle.clone(),
                )));
            *state.last_position_ms.lock().unwrap() = initial_pos;
            *state.volume.lock().unwrap() = initial_vol;
            if let Some(curr_id) = queue.lock().unwrap().current_track_id() {
                *state.current_track_id.lock().unwrap() = Some(curr_id);
                if let Ok(track) = db.read(|conn| db::repo_tracks::get_track_detail(conn, curr_id))
                {
                    *state.duration_ms.lock().unwrap() = track.duration_ms;
                }
            }
            let _ = audio_engine
                .lock()
                .unwrap()
                .send(audio::AudioCommand::SetVolume(initial_vol));

            let viz_enabled = Arc::clone(&state.viz_enabled);
            // La copia de muestras hacia el analizador arranca apagada, igual que `viz_enabled`.
            audio_engine.lock().unwrap().set_tap_enabled(false);
            let is_playing = Arc::new(AtomicBool::new(false));
            let viz_app = app_handle.clone();
            let analyzer_worker = AnalyzerWorker::spawn(
                engine_channels.taps,
                viz_enabled,
                is_playing,
                move |bands| {
                    let _ = events::emit_viz_bands(&viz_app, bands);
                },
            )?;

            app.manage(state);

            // WP44: aplica el EQ, el DSP (incluye mono) y el seguimiento de dispositivo guardados
            // y arranca la vigilancia de carpetas si `watchFolders` está activo.
            commands::audio_v3::apply_persisted_audio_settings(&app.state::<AppState>());
            commands::library_v3::restart_watcher_async(&app_handle);

            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_decorations(false);
                let is_min = window.is_minimized().unwrap_or(false);
                let is_max = window.is_maximized().unwrap_or(false);
                let scale = window.scale_factor().unwrap_or(1.0);
                if let Ok(size) = window.inner_size() {
                    let logical = size.to_logical::<f64>(scale);
                    commands::record_normal_window_size(
                        is_min,
                        is_max,
                        logical.width,
                        logical.height,
                    );
                }
            }

            // WP48: hilos de scrobbling y Discord; los atajos se aplican según `Settings`.
            integrations::init(&app_handle);
            // WP49: servidor Subsonic (apagado por defecto; se aplica `Settings` en otro hilo).
            integrations::subsonic::init(&app_handle);

            os::init_os_integrations(app)?;

            let thread_app = app_handle.clone();
            std::thread::Builder::new()
                .name("cx-audio-events".into())
                .spawn(move || {
                    process_audio_events(thread_app, engine_channels.events, analyzer_worker);
                })
                .map_err(|e| AppError::Internal(format!("Failed to spawn events thread: {e}")))?;

            // Si la app se abrió con archivos/carpetas desde el SO (doble clic / "Abrir con"),
            // reproducimos inmediatamente en Rust antes de que termine de montar WebView2.
            let mut initial_cli_files = Vec::new();
            if cli_args.len() > 1 {
                if let Some(action) = os::taskbar::media_action_from_args(&cli_args) {
                    os::taskbar::run_action(&app_handle, action);
                } else if os::handle_cli_args(&app_handle, &cli_args, &cli_cwd) {
                    initial_cli_files = cli_args[1..].to_vec();
                }
            }

            // Resincroniza `player://state`, `player://position` y `queue://changed` mientras la
            // UI termina de registrar listeners para evitar estados fantasma al arrancar.
            os::light_tray::schedule_resync(&app_handle, initial_cli_files);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::library_add_root,
            commands::library_remove_root,
            commands::library_list_roots,
            commands::library_rescan,
            commands::library_list_albums,
            commands::library_list_artists,
            commands::library_list_folders,
            commands::tracks_query,
            commands::track_get,
            commands::track_update,
            commands::track_batch_update,
            commands::track_set_cover,
            commands::track_set_links,
            commands::track_set_favorite,
            commands::track_get_lyrics,
            commands::track_save_lyrics,
            commands::track_get_waveform,
            commands::player_play_tracks,
            commands::player_toggle,
            commands::player_next,
            commands::player_prev,
            commands::player_stop,
            commands::player_seek,
            commands::player_set_volume,
            commands::player_set_ab_loop,
            commands::player_set_sleep_timer,
            commands::player_list_devices,
            commands::player_set_device,
            commands::viz_set_enabled,
            commands::queue_get,
            commands::queue_add,
            commands::queue_remove,
            commands::queue_move,
            commands::queue_set_repeat,
            commands::queue_set_shuffle,
            commands::playlist_list,
            commands::playlist_create,
            commands::playlist_create_smart,
            commands::playlist_update_smart,
            commands::playlist_set_folder,
            commands::playlist_rename,
            commands::playlist_delete,
            commands::playlist_add_tracks,
            commands::playlist_remove_tracks,
            commands::playlist_move_track,
            commands::playlist_export_m3u8,
            commands::playlist_import_m3u8,
            commands::backup_export_json,
            commands::backup_import_json,
            commands::window_set_mini_mode,
            commands::library_export_pack,
            commands::library_import_pack,
            commands::album_set_cover,
            commands::artist_set_cover,
            commands::settings_get,
            commands::settings_set,
            commands::app_check_update,
            commands::app_install_update,
            commands::catalog_check,
            commands::catalog_sync,
            // v3 (Fase 7, WP44): biblioteca
            commands::library_v3::track_set_rating,
            commands::library_v3::library_list_genres,
            commands::library_v3::library_list_years,
            commands::library_v3::library_find_duplicates,
            commands::library_v3::library_purge_missing,
            commands::library_v3::library_remove_tracks,
            commands::library_v3::library_analyze_loudness,
            commands::library_v3::library_cancel_loudness,
            commands::library_v3::library_counts,
            commands::library_v3::tracks_query_ids,
            commands::library_v3::history_query,
            commands::library_v3::history_delete,
            commands::library_v3::stats_top_tracks,
            commands::library_v3::stats_top_artists,
            commands::library_v3::stats_summary,
            commands::library_v3::stats_daily_activity,
            commands::library_v3::library_storage_summary,
            // v3 (Fase 7, WP44): audio
            commands::audio_v3::eq_list_presets,
            commands::audio_v3::eq_save_preset,
            commands::audio_v3::eq_delete_preset,
            commands::audio_v3::eq_import_autoeq,
            commands::audio_v3::player_set_eq,
            commands::audio_v3::track_set_eq_preset,
            commands::audio_v3::player_set_dsp,
            commands::audio_v3::player_get_audio_path,
            // v3 (Fase 7, WP48): integraciones
            commands::integrations::shortcuts_status,
            commands::integrations::scrobble_begin_auth,
            commands::integrations::scrobble_connect,
            commands::integrations::scrobble_disconnect,
            commands::integrations::scrobble_status,
            // v3 (Fase 7, WP50): descubrimiento, repetir N y marcadores
            commands::discovery::wrapped_get,
            commands::discovery::discovery_on_this_day,
            commands::discovery::discovery_similar,
            commands::discovery::queue_set_repeat_n,
            commands::discovery::bookmark_list,
            commands::discovery::bookmark_add,
            commands::discovery::bookmark_remove,
            commands::lyrics_visual::lyrics_import,
            commands::lyrics_visual::album_fetch_cover,
            commands::metadata::track_metadata_search,
            commands::metadata::track_metadata_apply,
            commands::metadata::tracks_metadata_autofill,
            commands::lyrics_visual::track_get_moodbar,
            // v3 (Fase 7, WP49): servidor Subsonic
            commands::subsonic::subsonic_server_set,
            commands::subsonic::subsonic_server_status,
            // v4 (Fase 8, WP53): descargas con yt-dlp
            commands::downloads::download_tools_status,
            commands::downloads::download_tools_install,
            commands::downloads::download_probe,
            commands::downloads::download_start,
            commands::downloads::download_cancel,
            commands::downloads::download_retry,
            commands::downloads::download_list,
            commands::downloads::download_clear_history,
            // v6 (Híbrido Mochy): letras enriquecidas, portadas animadas y Explorar Online
            commands::lyrics_visual::lyrics_fetch_rich,
            commands::lyrics_visual::artwork_get_animated,
            commands::online::online_search,
            commands::online::online_get_artist,
            commands::online::online_get_album,
            commands::online::online_play_stream,
            commands::online::online_download_track,
            commands::track_delete_file,
        ]);

    match builder.build(tauri::generate_context!()) {
        Ok(app) => {
            app.run(|app_handle, event| {
                // Con la ventana liberada en la bandeja, cerrar la última ventana no termina la app;
                // "Salir" (`app.exit(0)`) trae `code: Some(_)` y sí cierra.
                if let tauri::RunEvent::ExitRequested {
                    code: None, api, ..
                } = &event
                {
                    if os::light_tray::is_released() {
                        api.prevent_exit();
                        return;
                    }
                }
                if matches!(
                    event,
                    tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
                ) {
                    if let Some(state) = app_handle.try_state::<AppState>() {
                        state.download_manager.shutdown();
                    }
                }
            });
        }
        Err(e) => {
            eprintln!("error while building tauri application: {e}");
        }
    }
}
