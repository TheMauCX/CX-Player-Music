//! Comandos v3 de letras y visual (WP47, `docs/contracts/ipc.md` §2.6, §2.14 y §3.1):
//! `lyrics_import`, `album_fetch_cover` y `track_get_moodbar`, además del apoyo a
//! `track_get_lyrics { fetchOnline }` (LRCLIB).
//!
//! Red y cálculo pesado van siempre fuera del hilo de control de audio: la red es asíncrona y la
//! moodbar se calcula en el pool de bloqueo (`spawn_blocking`). Ningún comando hace peticiones por
//! su cuenta: solo se ejecutan cuando el frontend los invoca (petición explícita o ajuste activo).

use std::path::Path;
use std::sync::Arc;

use rusqlite::OptionalExtension;
use tauri::Manager;

use crate::commands::maybe_trigger_auto_backup;
use crate::db::{repo_tracks, Db};
use crate::error::{AppError, AppResult};
use crate::library::cover_fetch::{self, CoverEndpoints};
use crate::library::covers::process_cover_image;
use crate::library::lyrics::{self, LRCLIB_GET_URL};
use crate::library::moodbar::{self, MOODBAR_LEN};
use crate::state::{
    AnimatedCoverResult, AppState, LyricsData, LyricsSource, RichLyricsData, TrackDetail,
};

// ---------------------------------------------------------------------------
// Letras
// ---------------------------------------------------------------------------

/// Importa un archivo `.lrc`, `.ttml` o `.srt` como letras de la pista. TTML y SRT se convierten
/// a LRC extendido; el texto plano se deriva del resultado.
#[tauri::command]
pub fn lyrics_import(
    state: tauri::State<'_, AppState>,
    id: i64,
    source_path: String,
) -> AppResult<LyricsData> {
    import_lyrics_for_track(&state.db, id, Path::new(&source_path))
}

/// Núcleo de [`lyrics_import`] (separado para poder probarlo sin `tauri::State`).
pub fn import_lyrics_for_track(db: &Db, id: i64, source: &Path) -> AppResult<LyricsData> {
    let lrc = lyrics::import_lyrics_file(source)?;
    let plain = lyrics::plain_text_from_lrc(&lrc);
    let plain = (!plain.trim().is_empty()).then_some(plain);
    db.write(|conn| repo_tracks::save_track_lyrics(conn, id, Some(&lrc), plain.as_deref()))?;
    maybe_trigger_auto_backup(db);
    Ok(LyricsData {
        track_id: id,
        synced_lrc: Some(lrc),
        plain_text: plain,
        source: LyricsSource::Local,
    })
}

/// Resuelve letras enriquecidas (palabra por palabra si existen) usando caché local/incrustada
/// y, si `fetch_online == Some(true)`, cascada multi-proveedor (Better Lyrics, LyricsPlus,
/// LRCLIB, lrc.red) guardando el resultado en SQLite.
async fn fetch_lyrics_with_optional_provider(
    provider: Option<&str>,
    artist: &str,
    title: &str,
    album: Option<&str>,
    duration_s: Option<u64>,
) -> Option<lyrics::MultiProviderLyrics> {
    let explicit = provider
        .map(str::trim)
        .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("auto"));
    let title_variants = lyrics::normalize_lyrics_title_variants(title);
    for (idx, candidate_title) in title_variants.iter().enumerate() {
        let candidate_album = if idx == 0 { album } else { None };
        let res = match explicit {
            Some(p) => {
                lyrics::fetch_rich_lyrics_from_provider(
                    p,
                    artist,
                    candidate_title,
                    candidate_album,
                    duration_s,
                )
                .await
            }
            None => {
                lyrics::fetch_rich_lyrics_cascade(
                    artist,
                    candidate_title,
                    candidate_album,
                    duration_s,
                )
                .await
            }
        };
        if res.is_some() {
            return res;
        }
        if idx == 0 && album.is_some() {
            let no_album = match explicit {
                Some(p) => {
                    lyrics::fetch_rich_lyrics_from_provider(
                        p,
                        artist,
                        candidate_title,
                        None,
                        duration_s,
                    )
                    .await
                }
                None => {
                    lyrics::fetch_rich_lyrics_cascade(artist, candidate_title, None, duration_s)
                        .await
                }
            };
            if no_album.is_some() {
                return no_album;
            }
        }
    }
    None
}

#[tauri::command]
pub async fn lyrics_fetch_rich(
    state: tauri::State<'_, AppState>,
    id: i64,
    fetch_online: Option<bool>,
    provider: Option<String>,
) -> AppResult<RichLyricsData> {
    let explicit_provider = provider
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("auto"));

    // Pistas online en streaming (`id < 0`): resuelven letras en memoria sin tocar SQLite.
    if id < 0 {
        let empty = RichLyricsData {
            track_id: id,
            provider: "none".to_string(),
            word_synced: false,
            lines: Vec::new(),
            plain_text: None,
        };
        let Some(meta) = crate::online::resolver::active_online_metadata() else {
            return Ok(empty);
        };
        if explicit_provider.is_none() {
            if let Some(cached) = crate::online::resolver::get_cached_online_lyrics(&meta.video_id)
            {
                return Ok(cached);
            }
        }
        if fetch_online != Some(true) && explicit_provider.is_none() {
            return Ok(empty);
        }
        let duration_s = meta
            .duration_ms
            .filter(|ms| *ms > 0)
            .map(|ms| (ms as u64).div_ceil(1_000));
        let clean_album = meta.album.as_deref().filter(|a| {
            let l = a.to_ascii_lowercase();
            !l.contains("visualizaciones")
                && !l.contains("reproducciones")
                && !l.contains("views")
                && !l.contains("vistas")
        });
        let Some(found) = fetch_lyrics_with_optional_provider(
            explicit_provider,
            &meta.artist,
            &meta.title,
            clean_album,
            duration_s,
        )
        .await
        else {
            return Ok(empty);
        };
        let rich = lyrics::rich_lyrics_from_extended_lrc(
            id,
            &found.provider,
            found.synced_lrc.as_deref(),
            found.plain_text.as_deref(),
        );
        crate::online::resolver::put_cached_online_lyrics(meta.video_id, rich.clone());
        return Ok(rich);
    }

    let (detail, cached_lrc, cached_txt) = state.db.read(|conn| {
        let detail = repo_tracks::get_track_detail(conn, id)?;
        let (lrc, txt) = repo_tracks::get_track_lyrics_db(conn, id)?;
        Ok((detail, lrc, txt))
    })?;

    let local = lyrics::resolve_track_lyrics(id, Path::new(&detail.path), cached_lrc, cached_txt);
    let local_provider = match local.source {
        LyricsSource::Local => "local",
        LyricsSource::Embedded => "embedded",
        LyricsSource::Lrclib => "lrclib",
        LyricsSource::None => "none",
    };
    let local_rich = lyrics::rich_lyrics_from_extended_lrc(
        id,
        local_provider,
        local.synced_lrc.as_deref(),
        local.plain_text.as_deref(),
    );

    if explicit_provider.is_none() && (local_rich.word_synced || fetch_online != Some(true)) {
        return Ok(local_rich);
    }

    let artist = detail
        .artist
        .as_deref()
        .or(detail.album_artist.as_deref())
        .unwrap_or_default();
    let title = detail.title.as_deref().unwrap_or_default();
    let duration_s = detail
        .duration_ms
        .filter(|ms| *ms > 0)
        .map(|ms| (ms as u64).div_ceil(1_000));

    let Some(found) = fetch_lyrics_with_optional_provider(
        explicit_provider,
        artist,
        title,
        detail.album.as_deref(),
        duration_s,
    )
    .await
    else {
        return Ok(local_rich);
    };

    state.db.write(|conn| {
        repo_tracks::save_track_lyrics(
            conn,
            id,
            found.synced_lrc.as_deref(),
            found.plain_text.as_deref(),
        )
    })?;
    maybe_trigger_auto_backup(&state.db);

    Ok(lyrics::rich_lyrics_from_extended_lrc(
        id,
        &found.provider,
        found.synced_lrc.as_deref(),
        found.plain_text.as_deref(),
    ))
}

/// Resuelve portada animada local (`cover.mp4`/`cover.webm`) o en caché LRU online (v6).
#[tauri::command]
pub async fn artwork_get_animated(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: i64,
    fetch_online: Option<bool>,
) -> AppResult<AnimatedCoverResult> {
    let settings = state.db.read(repo_tracks::get_settings)?;
    let tools_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| state.cache_dir.clone())
        .join("tools");

    // Pistas online en streaming (`id < 0`): resuelve el videoclip del `video_id` activo.
    if id < 0 {
        if fetch_online != Some(true) || !settings.online_enabled {
            return Ok(AnimatedCoverResult {
                track_id: id,
                source: "none".into(),
                video_path: None,
                mime: None,
            });
        }
        if let Some(meta) = crate::online::resolver::active_online_metadata() {
            // 1. Streaming instantáneo 720p H.264 vía VISIONOS + proxy Range (<0.5 s, sin esperar descarga).
            if let Some(vstream) =
                crate::online::innertube::resolve_video_stream_720p(&meta.video_id).await
            {
                return Ok(AnimatedCoverResult {
                    track_id: id,
                    source: "online".into(),
                    video_path: Some(crate::library::animated_cover::register_remote_video(
                        vstream.url,
                        vstream.user_agent,
                        vstream.content_length,
                    )),
                    mime: Some("video/mp4".into()),
                });
            }
            // 2. Respaldo en caché LRU vía yt-dlp si el video no ofreció H.264 directo.
            if let Some(path) = crate::online::resolver::download_video_clip_via_ytdlp(
                &state.cache_dir,
                &tools_dir,
                &meta.video_id,
            )
            .await
            {
                return Ok(AnimatedCoverResult {
                    track_id: id,
                    source: "online".into(),
                    video_path: Some(crate::library::animated_cover::register_video_file(&path)),
                    mime: Some("video/mp4".into()),
                });
            }
        }
        return Ok(AnimatedCoverResult {
            track_id: id,
            source: "none".into(),
            video_path: None,
            mime: None,
        });
    }

    let detail = state
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, id))?;

    if !settings.animated_covers && fetch_online != Some(true) {
        return Ok(AnimatedCoverResult {
            track_id: id,
            source: "none".into(),
            video_path: None,
            mime: None,
        });
    }

    let allow_online = fetch_online.unwrap_or(false) && settings.online_enabled;
    let artist = detail.artist.as_deref().or(detail.album_artist.as_deref());
    let album_or_title = detail.album.as_deref().or(detail.title.as_deref());

    // Cuando el usuario solicita explícitamente el modo Videoclip (`fetch_online == Some(true)`),
    // priorizamos el videoclip hermano local (`<pista>.mp4`) y luego el videoclip 720p de YouTube
    // emparejado por duración antes de caer en bucles cortos de portada animada de álbum.
    if fetch_online == Some(true) {
        if let Some((sidecar, mime)) =
            crate::library::animated_cover::find_local_sidecar_video(Path::new(&detail.path))
        {
            return Ok(AnimatedCoverResult {
                track_id: id,
                source: "local".into(),
                video_path: Some(crate::library::animated_cover::register_video_file(
                    &sidecar,
                )),
                mime: Some(mime.into()),
            });
        }

        if allow_online {
            let title = detail.title.as_deref().unwrap_or_default().trim();
            let artist_q = artist.unwrap_or_default().trim();
            let query = format!("{artist_q} {title}").trim().to_string();
            if !query.is_empty() {
                if let Ok(search_res) = crate::online::innertube::search(&query, Some("all")).await
                {
                    let mut candidates = search_res.songs;
                    if let Some(target_ms) = detail.duration_ms.filter(|d| *d > 0) {
                        candidates.sort_by_key(|c| {
                            c.duration_ms
                                .map(|d| (d - target_ms).abs())
                                .unwrap_or(i64::MAX / 2)
                        });
                    }
                    for cand in candidates.iter().take(3) {
                        if let Some(vstream) =
                            crate::online::innertube::resolve_video_stream_720p(&cand.video_id)
                                .await
                        {
                            return Ok(AnimatedCoverResult {
                                track_id: id,
                                source: "online".into(),
                                video_path: Some(
                                    crate::library::animated_cover::register_remote_video(
                                        vstream.url,
                                        vstream.user_agent,
                                        vstream.content_length,
                                    ),
                                ),
                                mime: Some("video/mp4".into()),
                            });
                        }
                    }
                    if let Some(first) = candidates.first() {
                        if let Some(path) = crate::online::resolver::download_video_clip_via_ytdlp(
                            &state.cache_dir,
                            &tools_dir,
                            &first.video_id,
                        )
                        .await
                        {
                            return Ok(AnimatedCoverResult {
                                track_id: id,
                                source: "online".into(),
                                video_path: Some(
                                    crate::library::animated_cover::register_video_file(&path),
                                ),
                                mime: Some("video/mp4".into()),
                            });
                        }
                    }
                }
            }
        }
    }

    let mut resolved = crate::library::animated_cover::resolve_animated_cover(
        id,
        Path::new(&detail.path),
        &state.cache_dir,
        artist,
        album_or_title,
        false,
    )
    .await?;

    if let Some(ref p) = resolved.video_path {
        resolved.video_path = Some(crate::library::animated_cover::register_video_file(
            Path::new(p),
        ));
    }

    Ok(resolved)
}

/// Consulta LRCLIB para `detail` y, si hay resultado, lo guarda en la pista con
/// `source: 'lrclib'`. `Ok(None)` si LRCLIB no tiene letras; `NETWORK_ERROR` si falla la red.
pub async fn fetch_and_store_lrclib(
    db: &Db,
    detail: &TrackDetail,
    endpoint: &str,
) -> AppResult<Option<LyricsData>> {
    let artist = detail
        .artist
        .as_deref()
        .or(detail.album_artist.as_deref())
        .unwrap_or_default();
    let title = detail.title.as_deref().unwrap_or_default();
    let duration_s = detail
        .duration_ms
        .filter(|ms| *ms > 0)
        .map(|ms| (ms as u64).div_ceil(1_000));

    let Some(found) =
        lyrics::fetch_lrclib(endpoint, artist, title, detail.album.as_deref(), duration_s).await?
    else {
        return Ok(None);
    };
    db.write(|conn| {
        repo_tracks::save_track_lyrics(
            conn,
            detail.id,
            found.synced_lrc.as_deref(),
            found.plain_text.as_deref(),
        )
    })?;
    maybe_trigger_auto_backup(db);
    Ok(Some(LyricsData {
        track_id: detail.id,
        synced_lrc: found.synced_lrc,
        plain_text: found.plain_text,
        source: LyricsSource::Lrclib,
    }))
}

/// Punto de entrada usado por `track_get_lyrics`: endpoint oficial de LRCLIB.
pub async fn fetch_lrclib_for_track(
    db: &Db,
    detail: &TrackDetail,
) -> AppResult<Option<LyricsData>> {
    fetch_and_store_lrclib(db, detail, LRCLIB_GET_URL).await
}

// ---------------------------------------------------------------------------
// Portadas
// ---------------------------------------------------------------------------

/// Busca la portada del álbum en MusicBrainz + Cover Art Archive y la aplica como portada propia
/// del álbum (misma ruta que `album_set_cover`). `true` si encontró y aplicó una portada.
#[tauri::command]
pub async fn album_fetch_cover(
    state: tauri::State<'_, AppState>,
    album: String,
    artist: Option<String>,
) -> AppResult<bool> {
    let db = Arc::clone(&state.db);
    let cache_dir = state.cache_dir.clone();
    fetch_and_apply_album_cover(
        db,
        cache_dir,
        &CoverEndpoints::default(),
        &album,
        artist.as_deref(),
    )
    .await
}

/// Núcleo de [`album_fetch_cover`] con endpoints sustituibles (tests).
pub async fn fetch_and_apply_album_cover(
    db: Arc<Db>,
    cache_dir: std::path::PathBuf,
    endpoints: &CoverEndpoints,
    album: &str,
    artist: Option<&str>,
) -> AppResult<bool> {
    let Some(bytes) = cover_fetch::fetch_front_cover(endpoints, album, artist).await? else {
        return Ok(false);
    };
    let album = album.trim().to_string();
    let db_apply = Arc::clone(&db);
    tauri::async_runtime::spawn_blocking(move || -> AppResult<()> {
        let processed = process_cover_image(&bytes, &cache_dir)?;
        db_apply.write(|conn| {
            let artwork_id = repo_tracks::upsert_artwork(
                conn,
                &processed.hash,
                &processed.cache_path,
                processed.dominant_color.as_deref(),
            )?;
            repo_tracks::set_album_cover(conn, &album, artwork_id)
        })
    })
    .await
    .map_err(|e| AppError::Internal(format!("Error aplicando la portada: {e}")))??;
    maybe_trigger_auto_backup(&db);
    Ok(true)
}

// ---------------------------------------------------------------------------
// Moodbar
// ---------------------------------------------------------------------------

/// Devuelve la moodbar de la pista (3 × 200, segmento-mayor). La primera vez se calcula en un
/// hilo de trabajo y se cachea en `track.moodbar`.
#[tauri::command]
pub async fn track_get_moodbar(state: tauri::State<'_, AppState>, id: i64) -> AppResult<Vec<f32>> {
    let db = Arc::clone(&state.db);
    moodbar_for_track(db, id).await
}

/// Núcleo de [`track_get_moodbar`].
pub async fn moodbar_for_track(db: Arc<Db>, id: i64) -> AppResult<Vec<f32>> {
    let (path, cached) = db.read(|conn| read_moodbar_row(conn, id))?;
    if let Some(values) = cached.as_deref().and_then(moodbar::decode_moodbar) {
        return Ok(values);
    }

    let db_worker = Arc::clone(&db);
    tauri::async_runtime::spawn_blocking(move || -> AppResult<Vec<f32>> {
        let values = moodbar::compute_moodbar(Path::new(&path))?;
        debug_assert_eq!(values.len(), MOODBAR_LEN);
        let blob = moodbar::encode_moodbar(&values);
        db_worker.write(|conn| write_moodbar(conn, id, &blob))?;
        // Se devuelve lo cacheado (cuantizado) para que la primera y las siguientes lecturas
        // coincidan exactamente.
        Ok(moodbar::decode_moodbar(&blob).unwrap_or(values))
    })
    .await
    .map_err(|e| AppError::Internal(format!("Error calculando la moodbar: {e}")))?
}

fn read_moodbar_row(conn: &rusqlite::Connection, id: i64) -> AppResult<(String, Option<Vec<u8>>)> {
    conn.query_row(
        "SELECT path, moodbar FROM track WHERE id = ?1;",
        [id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<Vec<u8>>>(1)?)),
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("Track with id {id} not found")))
}

fn write_moodbar(conn: &rusqlite::Connection, id: i64, blob: &[u8]) -> AppResult<()> {
    let rows = conn.execute(
        "UPDATE track SET moodbar = ?1 WHERE id = ?2;",
        rusqlite::params![blob, id],
    )?;
    if rows == 0 {
        return Err(AppError::NotFound(format!("Track with id {id} not found")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Duration;

    use crate::db::repo_tracks::TrackUpsert;
    use crate::db::Db;
    use crate::state::RootKind;

    /// Inserta una pista de prueba (sin archivo de audio real) y devuelve su id.
    fn insert_sample_track(db: &Db) -> i64 {
        let root = db
            .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
            .expect("root");
        let upsert = TrackUpsert {
            root_id: root.id,
            path: "C:/Music/song.mp3".to_string(),
            size: 1_000,
            mtime: 1_700_000_000,
            ctime: None,
            title: Some("Título".to_string()),
            artist: Some("Artista".to_string()),
            album: Some("Kind of Blue".to_string()),
            album_artist: None,
            track_no: Some(1),
            disc_no: Some(1),
            year: Some(2024),
            genre: None,
            duration_ms: Some(545_400),
            sample_rate: Some(44_100),
            bitrate: Some(320),
            codec: Some("mp3".to_string()),
            artwork_id: None,
            replaygain_db: None,
            waveform: None,
        };
        db.write(|conn| repo_tracks::upsert_track(conn, &upsert))
            .expect("track")
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cx_wp47_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// Servidor local de una sola ruta que registra las peticiones recibidas.
    fn serve(status: u16, body: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let log_srv = Arc::clone(&log);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                loop {
                    let mut header = String::new();
                    match reader.read_line(&mut header) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if header == "\r\n" || header == "\n" => break,
                        Ok(_) => {}
                    }
                }
                log_srv
                    .lock()
                    .unwrap()
                    .push(line.split_whitespace().nth(1).unwrap_or("/").to_string());
                let reason = if status == 200 { "OK" } else { "Error" };
                let head = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{port}"), log)
    }

    #[test]
    fn test_lrclib_client_against_local_server() {
        let body = r#"{"id":1,"instrumental":false,"plainLyrics":"Hola\nMundo","syncedLyrics":"[00:01.00]Hola\n[00:02.00]Mundo"}"#;
        let (base, log) = serve(200, body);
        let found = tauri::async_runtime::block_on(lyrics::fetch_lrclib(
            &format!("{base}/api/get"),
            "Miles Davis",
            "So What",
            Some("Kind of Blue"),
            Some(546),
        ))
        .expect("fetch")
        .expect("lyrics");
        assert_eq!(found.plain_text.as_deref(), Some("Hola\nMundo"));
        assert!(found
            .synced_lrc
            .as_deref()
            .unwrap()
            .starts_with("[00:01.00]"));

        let path = log.lock().unwrap()[0].clone();
        assert!(path.starts_with("/api/get?"));
        assert!(path.contains("artist_name=Miles+Davis"));
        assert!(path.contains("track_name=So+What"));
        assert!(path.contains("album_name=Kind+of+Blue"));
        assert!(path.contains("duration=546"));
    }

    #[test]
    fn test_lrclib_404_is_none_and_500_is_network_error_and_bad_json_too() {
        let (base_404, _) = serve(404, r#"{"statusCode":404}"#);
        let none = tauri::async_runtime::block_on(lyrics::fetch_lrclib(
            &format!("{base_404}/api/get"),
            "A",
            "B",
            None,
            None,
        ))
        .expect("404");
        assert!(none.is_none());

        let (base_500, _) = serve(500, "boom");
        let err = tauri::async_runtime::block_on(lyrics::fetch_lrclib(
            &format!("{base_500}/api/get"),
            "A",
            "B",
            None,
            None,
        ))
        .expect_err("500");
        assert_eq!(err.code().as_str(), "NETWORK_ERROR");

        let (base_bad, _) = serve(200, "no es json");
        let err = tauri::async_runtime::block_on(lyrics::fetch_lrclib(
            &format!("{base_bad}/api/get"),
            "A",
            "B",
            None,
            None,
        ))
        .expect_err("bad json");
        assert_eq!(err.code().as_str(), "NETWORK_ERROR");

        let (base_inst, _) = serve(
            200,
            r#"{"instrumental":true,"plainLyrics":null,"syncedLyrics":null}"#,
        );
        let inst = tauri::async_runtime::block_on(lyrics::fetch_lrclib(
            &format!("{base_inst}/api/get"),
            "A",
            "B",
            None,
            None,
        ))
        .expect("instrumental");
        assert!(inst.is_none());
    }

    #[test]
    fn test_lrclib_refuses_plain_http_to_remote_and_skips_without_artist_or_title() {
        let err = tauri::async_runtime::block_on(lyrics::fetch_lrclib(
            "http://example.com/api/get",
            "A",
            "B",
            None,
            None,
        ))
        .expect_err("http remoto");
        assert_eq!(err.code().as_str(), "NETWORK_ERROR");

        // Sin artista o título no se hace ninguna petición (la URL ni siquiera es alcanzable).
        let none = tauri::async_runtime::block_on(lyrics::fetch_lrclib(
            "http://127.0.0.1:1/api/get",
            "",
            "B",
            None,
            None,
        ))
        .expect("sin artista");
        assert!(none.is_none());
    }

    #[test]
    fn test_fetch_and_store_lrclib_saves_with_lrclib_source() {
        let (base, _) = serve(
            200,
            r#"{"instrumental":false,"plainLyrics":"Uno","syncedLyrics":"[00:01.00]Uno"}"#,
        );
        let db = Db::open_in_memory().expect("db");
        let track_id = insert_sample_track(&db);
        let detail: TrackDetail = db
            .read(|conn| repo_tracks::get_track_detail(conn, track_id))
            .expect("detail");

        let data = tauri::async_runtime::block_on(fetch_and_store_lrclib(
            &db,
            &detail,
            &format!("{base}/api/get"),
        ))
        .expect("fetch")
        .expect("lyrics");
        assert_eq!(data.source, LyricsSource::Lrclib);

        let (lrc, txt) = db
            .read(|conn| repo_tracks::get_track_lyrics_db(conn, track_id))
            .expect("stored");
        assert_eq!(lrc.as_deref(), Some("[00:01.00]Uno"));
        assert_eq!(txt.as_deref(), Some("Uno"));
    }

    #[test]
    fn test_import_lyrics_for_track_converts_ttml_and_srt_and_rejects_bad_input() {
        let db = Db::open_in_memory().expect("db");
        let track_id = insert_sample_track(&db);
        let dir = temp_dir("import");

        let ttml = dir.join("song.ttml");
        std::fs::write(
            &ttml,
            r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
<p begin="00:00:01.000" end="00:00:03.000"><span begin="00:00:01.000" end="00:00:01.500">Hello</span> <span begin="00:00:01.500" end="00:00:02.000">world</span></p>
</div></body></tt>"#,
        )
        .unwrap();
        let data = import_lyrics_for_track(&db, track_id, &ttml).expect("ttml");
        assert_eq!(data.source, LyricsSource::Local);
        assert_eq!(
            data.synced_lrc.as_deref(),
            Some("[00:01.00]<00:01.00>Hello <00:01.50>world\n")
        );
        assert_eq!(data.plain_text.as_deref(), Some("Hello world"));

        let srt = dir.join("song.srt");
        std::fs::write(&srt, "1\n00:00:05,000 --> 00:00:07,000\nLínea uno\n").unwrap();
        let data = import_lyrics_for_track(&db, track_id, &srt).expect("srt");
        assert_eq!(data.synced_lrc.as_deref(), Some("[00:05.00]Línea uno\n"));

        let bad = dir.join("song.pdf");
        std::fs::write(&bad, "x").unwrap();
        let err = import_lyrics_for_track(&db, track_id, &bad).expect_err("extensión");
        assert_eq!(err.code().as_str(), "INVALID_INPUT");

        let empty = dir.join("empty.lrc");
        std::fs::write(&empty, "sin tiempos").unwrap();
        let err = import_lyrics_for_track(&db, track_id, &empty).expect_err("sin tiempos");
        assert_eq!(err.code().as_str(), "INVALID_INPUT");

        let err = import_lyrics_for_track(&db, 9_999, &srt).expect_err("pista inexistente");
        assert_eq!(err.code().as_str(), "NOT_FOUND");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_moodbar_for_track_computes_caches_and_reuses_blob() {
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let dir = temp_dir("moodbar");
        let wav = dir.join("tone.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 22_050,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&wav, spec).expect("wav");
        for i in 0..22_050 {
            let s = (2.0 * std::f64::consts::PI * 200.0 * f64::from(i) / 22_050.0).sin();
            writer.write_sample((s * 20_000.0) as i16).expect("sample");
        }
        writer.finalize().expect("finalize");

        let track_id = insert_sample_track(&db);
        db.write(|conn| {
            conn.execute(
                "UPDATE track SET path = ?1 WHERE id = ?2;",
                rusqlite::params![wav.to_string_lossy().to_string(), track_id],
            )?;
            Ok(())
        })
        .expect("path");

        let first = tauri::async_runtime::block_on(moodbar_for_track(Arc::clone(&db), track_id))
            .expect("moodbar");
        assert_eq!(first.len(), 600);
        assert!(first.iter().all(|v| (0.0..=1.0).contains(v)));

        let blob: Option<Vec<u8>> = db
            .read(|conn| Ok(read_moodbar_row(conn, track_id)?.1))
            .expect("blob");
        assert_eq!(blob.as_ref().map(Vec::len), Some(600));

        // Borra el audio: la segunda lectura sale de la caché.
        std::fs::remove_file(&wav).expect("remove");
        let second = tauri::async_runtime::block_on(moodbar_for_track(Arc::clone(&db), track_id))
            .expect("cached");
        assert_eq!(first, second);

        let err = tauri::async_runtime::block_on(moodbar_for_track(Arc::clone(&db), 9_999))
            .expect_err("missing");
        assert_eq!(err.code().as_str(), "NOT_FOUND");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_fetch_and_apply_album_cover_sets_album_cover_from_local_servers() {
        // PNG 2x2 válido generado con `image`.
        let mut png = Vec::new();
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 40, 120]));
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png");

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let mbid = "33333333-3333-3333-3333-333333333333";
        let search = format!(r#"{{"releases":[{{"id":"{mbid}"}}]}}"#);
        let routes: HashMap<String, Vec<u8>> = HashMap::from([
            ("/ws/2/release/".to_string(), search.into_bytes()),
            (format!("/caa/release/{mbid}/front-500"), png),
        ]);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                loop {
                    let mut header = String::new();
                    match reader.read_line(&mut header) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if header == "\r\n" || header == "\n" => break,
                        Ok(_) => {}
                    }
                }
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let body = routes
                    .iter()
                    .find(|(prefix, _)| path.starts_with(prefix.as_str()))
                    .map(|(_, b)| b.clone());
                let (status, body) = match body {
                    Some(b) => ("200 OK", b),
                    None => ("404 Not Found", Vec::new()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });

        let db = Arc::new(Db::open_in_memory().expect("db"));
        let cache = temp_dir("cover_cache");
        let endpoints = CoverEndpoints {
            musicbrainz: format!("http://127.0.0.1:{port}/ws/2"),
            cover_art: format!("http://127.0.0.1:{port}/caa"),
            musicbrainz_min_interval: Duration::ZERO,
        };
        let applied = tauri::async_runtime::block_on(fetch_and_apply_album_cover(
            Arc::clone(&db),
            cache.clone(),
            &endpoints,
            "Álbum de prueba",
            Some("Artista"),
        ))
        .expect("apply");
        assert!(applied);

        let stored: Option<i64> = db
            .read(|conn| {
                conn.query_row(
                    "SELECT artwork_id FROM album_cover WHERE album = ?1;",
                    ["Álbum de prueba"],
                    |r| r.get(0),
                )
                .optional()
                .map_err(Into::into)
            })
            .expect("query");
        assert!(stored.is_some());

        // Sin coincidencias: no aplica nada.
        let unreachable = CoverEndpoints {
            musicbrainz: format!("http://127.0.0.1:{port}/ws/2"),
            cover_art: format!("http://127.0.0.1:{port}/nada"),
            musicbrainz_min_interval: Duration::ZERO,
        };
        let applied = tauri::async_runtime::block_on(fetch_and_apply_album_cover(
            Arc::clone(&db),
            cache.clone(),
            &unreachable,
            "Otro",
            None,
        ))
        .expect("none");
        assert!(!applied);
        let _ = std::fs::remove_dir_all(&cache);
    }
}
