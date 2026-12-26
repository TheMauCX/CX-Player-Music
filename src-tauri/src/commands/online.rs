//! Comandos Tauri v6 de Explorar Online (`online_search`, `online_get_artist`,
//! `online_get_album`, `online_play_stream`, `online_download_track`).

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::audio::AudioCommand;
use crate::db::repo_tracks;
use crate::error::{AppError, AppResult};
use crate::online::innertube;
use crate::online::resolver::{self, OnlinePlaybackStart};
use crate::state::{
    AppState, DownloadItem, DownloadRequest, OnlineSearchResult, OnlineStreamEngine,
    OnlineStreamPlayResult, OnlineTrack, PlayerStatus,
};

fn ensure_online_enabled(state: &AppState) -> AppResult<crate::state::Settings> {
    let settings = state.db.read(repo_tracks::get_settings)?;
    if !settings.online_enabled {
        return Err(AppError::InvalidInput(
            "Explorar Online está desactivado (modo solo local). Actívalo en Ajustes.".into(),
        ));
    }
    Ok(settings)
}

#[tauri::command]
pub async fn online_search(
    state: tauri::State<'_, AppState>,
    query: String,
    filter: Option<String>,
) -> AppResult<OnlineSearchResult> {
    ensure_online_enabled(&state)?;
    if filter.as_deref() == Some("suggest") {
        return innertube::get_search_suggestions(&query).await;
    }
    if query.trim().is_empty() && filter.as_deref() == Some("explore") {
        return innertube::get_explore_feed().await;
    }
    innertube::search(&query, filter.as_deref()).await
}

#[tauri::command]
pub async fn online_get_artist(
    state: tauri::State<'_, AppState>,
    browse_id: String,
) -> AppResult<OnlineSearchResult> {
    ensure_online_enabled(&state)?;
    innertube::get_artist(&browse_id).await
}

#[tauri::command]
pub async fn online_get_album(
    state: tauri::State<'_, AppState>,
    browse_id: String,
) -> AppResult<Vec<OnlineTrack>> {
    ensure_online_enabled(&state)?;
    innertube::get_album(&browse_id).await
}

#[tauri::command]
pub async fn online_play_stream(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    track: OnlineTrack,
    engine_override: Option<OnlineStreamEngine>,
) -> AppResult<OnlineStreamPlayResult> {
    let settings = ensure_online_enabled(&state)?;
    let engine = engine_override.unwrap_or(settings.online_stream_engine);

    let tools_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| state.cache_dir.clone())
        .join("tools");

    let started = resolver::start_online_playback(
        &state.cache_dir,
        &tools_dir,
        &track.video_id,
        &track.url,
        engine,
    )
    .await?;

    // Publica los metadatos en memoria ANTES de iniciar el motor de audio para que el evento
    // `player://state` (y Windows SMTC) nunca encuentren metadatos vacíos o de la pista anterior.
    resolver::set_active_online_metadata(resolver::ActiveOnlineMetadata {
        video_id: track.video_id.clone(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_ms: track.duration_ms,
        thumbnail_url: track.thumbnail_url.clone(),
    });

    let (used_engine, final_duration_ms) = match started {
        OnlinePlaybackStart::FullFile {
            path,
            engine: eng,
            duration_ms,
        } => {
            let decoded_dur = match crate::audio::decode_file(&path) {
                Ok(s) => rodio::Source::total_duration(&s)
                    .and_then(|d| i64::try_from(d.as_millis()).ok()),
                Err(err) => {
                    let _ = std::fs::remove_file(&path);
                    return Err(AppError::Audio(format!(
                        "No se pudo decodificar el audio online: {err}"
                    )));
                }
            };
            let dur = duration_ms.or(decoded_dur).or(track.duration_ms);
            if let Ok(mut cur) = state.current_track_id.lock() {
                *cur = None;
            }
            if let Ok(mut d) = state.duration_ms.lock() {
                *d = dur;
            }
            let audio = state
                .audio_engine
                .lock()
                .map_err(|_| AppError::Audio("Motor de audio bloqueado".into()))?;
            let _ = audio.send(AudioCommand::SetNext(None));
            audio.send(AudioCommand::Play(path))?;
            (eng, dur)
        }
        OnlinePlaybackStart::BlockedStream {
            generation,
            buffer,
            ext,
            duration_ms,
            target_path,
            url,
            user_agent,
        } => {
            let dur = duration_ms.or(track.duration_ms);
            if let Ok(mut cur) = state.current_track_id.lock() {
                *cur = None;
            }
            if let Ok(mut d) = state.duration_ms.lock() {
                *d = dur;
            }
            {
                let audio = state
                    .audio_engine
                    .lock()
                    .map_err(|_| AppError::Audio("Motor de audio bloqueado".into()))?;
                let _ = audio.send(AudioCommand::SetNext(None));
                audio.send(AudioCommand::PlayStream {
                    buffer: Arc::clone(&buffer),
                    ext_hint: Some(ext),
                    duration_ms: dur.and_then(|ms| u64::try_from(ms).ok()),
                })?;
            }
            // 4 workers paralelos descargando bloques de 256 KiB con seek inmediato (sin yt-dlp).
            tokio::spawn(async move {
                resolver::run_blocked_stream_workers(
                    generation,
                    url,
                    user_agent,
                    target_path,
                    buffer,
                )
                .await;
            });
            (OnlineStreamEngine::Innertube, dur)
        }
        OnlinePlaybackStart::InstantStream {
            generation,
            buffer,
            ext,
            duration_ms,
            target_path,
            prefix_bytes,
            itag,
        } => {
            let dur = duration_ms.or(track.duration_ms);
            if let Ok(mut cur) = state.current_track_id.lock() {
                *cur = None;
            }
            if let Ok(mut d) = state.duration_ms.lock() {
                *d = dur;
            }
            {
                let audio = state
                    .audio_engine
                    .lock()
                    .map_err(|_| AppError::Audio("Motor de audio bloqueado".into()))?;
                let _ = audio.send(AudioCommand::SetNext(None));
                audio.send(AudioCommand::PlayStream {
                    buffer: Arc::clone(&buffer),
                    ext_hint: Some(ext),
                    duration_ms: dur.and_then(|ms| u64::try_from(ms).ok()),
                })?;
            }

            // Completado transparente en segundo plano con el mismo `itag`: al terminar (~10 s)
            // empalma los bytes faltantes en `StreamBuffer` sin cortes ni reinicios.
            let app_bg = app.clone();
            let video_url = track.url.clone();
            tokio::spawn(async move {
                let job = resolver::InstantStreamJob {
                    generation,
                    tools_dir,
                    video_url,
                    target_path,
                    prefix_bytes,
                    itag,
                    buffer,
                };
                resolver::complete_instant_stream_bg(job, move |full_path, seek_override_ms| {
                    let st = app_bg.state::<AppState>();
                    if st.current_track_id.lock().ok().and_then(|g| *g).is_some() {
                        return;
                    }
                    // Nunca autorreproducir si el usuario pausó o detuvo mientras terminaba de bajar.
                    let cur_status = st.status.lock().ok().map(|g| *g);
                    if matches!(
                        cur_status,
                        Some(PlayerStatus::Paused | PlayerStatus::Stopped)
                    ) {
                        return;
                    }
                    let resume_ms = seek_override_ms.unwrap_or_else(|| {
                        st.last_position_ms.lock().ok().map(|g| *g).unwrap_or(0)
                    });
                    if seek_override_ms.is_some() {
                        if let Ok(mut pos) = st.last_position_ms.lock() {
                            *pos = resume_ms;
                        }
                    }
                    if let Ok(audio) = st.audio_engine.lock() {
                        let _ = audio.send(AudioCommand::SetNext(None));
                        if resume_ms > 500 {
                            let _ = audio.send(AudioCommand::PlayAt(
                                full_path,
                                Duration::from_millis(resume_ms),
                            ));
                        } else {
                            let _ = audio.send(AudioCommand::Play(full_path));
                        }
                    };
                })
                .await;
            });

            (OnlineStreamEngine::Innertube, dur)
        }
    };

    resolver::set_active_online_metadata(resolver::ActiveOnlineMetadata {
        video_id: track.video_id.clone(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_ms: final_duration_ms,
        thumbnail_url: track.thumbnail_url.clone(),
    });

    if let Ok(mut st) = state.status.lock() {
        *st = PlayerStatus::Playing;
    }
    if let Ok(mut pos) = state.last_position_ms.lock() {
        *pos = 0;
    }
    let evt = crate::state::PlayerStateEvent {
        status: PlayerStatus::Playing,
        track_id: None,
        duration_ms: final_duration_ms,
        volume: state.volume.lock().map(|g| *g).unwrap_or(1.0),
    };
    crate::os::media_controls::sync_player_state(&app, &evt);
    let _ = crate::events::emit_player_state(&app, &evt);

    Ok(OnlineStreamPlayResult {
        video_id: track.video_id,
        title: track.title,
        artist: track.artist,
        album: track.album,
        duration_ms: final_duration_ms,
        thumbnail_url: track.thumbnail_url,
        engine: used_engine,
    })
}

#[tauri::command]
pub fn online_download_track(
    state: tauri::State<'_, AppState>,
    track: OnlineTrack,
    dest_dir: Option<String>,
) -> AppResult<Vec<DownloadItem>> {
    ensure_online_enabled(&state)?;
    let request = DownloadRequest {
        urls: vec![track.url],
        dest_dir,
        playlist_id: None,
    };
    state.download_manager.start_downloads(request)
}
