//! Arranque instantáneo (~0.7 s) para Explorar Online + completado transparente en segundo plano.
//!
//! Estrategia verificada contra YouTube real:
//! 1. Si `<cache_dir>/online_stream/<id>.m4a` ya existe en la caché LRU (150 MB), reproduce al
//!    instante (<50 ms) con `SymphoniaSource` y seek completo.
//! 2. Si no está en caché y el motor es `innertube` (por defecto):
//!    - Consulta `/player` con `ANDROID` (186 ms) / `IOS` (190 ms) para obtener `(url, itag=140,
//!      contentLength, durationMs)`.
//!    - Descarga el **primer 1 MiB** (`&range=0-1048575`, ≈ 65 s de audio con `ftyp+moov+sidx` al
//!      inicio) en ~500–700 ms y lo entrega inmediatamente a `StreamBuffer` → **la música arranca
//!      en menos de 1 segundo**.
//!    - En paralelo, una tarea `tokio` (protegida por un contador de generación atómico) descarga el
//!      `.m4a` completo con `yt-dlp + qjs.exe` usando el **mismo `itag`**. Al terminar (~10 s, con
//!      ~55 s de buffer aún libres):
//!      - Si el prefijo de bytes coincide: añade la cola `&full[prefix.len()..]` a `StreamBuffer`
//!        (`finish(true)`) → **cero cortes, cero pausa, cero empalme audible**.
//!      - Si el prefijo difiere: avisa al caller para relevar al archivo completo en la posición actual.
//!      - Además registra la ruta final para que si el usuario hace **seek**, promueva limpiamente a
//!        `AudioCommand::Play(full_path)` + `Seek(pos)`.
//! 3. Si InnerTube falla o el usuario eligió `ytdlp`, cae limpiamente en `yt-dlp` directo.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use tokio::process::Command;

use crate::audio::StreamBuffer;
use crate::error::{AppError, AppResult};
use crate::state::OnlineStreamEngine;

use super::innertube;

/// Primer bloque entregado por InnerTube `ANDROID`/`IOS` antes del corte HTTP 403 (1 MiB exacto).
const PREVIEW_MAX_BYTES: u64 = 1_048_576;
/// Cuota máxima de la caché efímera de streams online (150 MB).
const MAX_ONLINE_CACHE_BYTES: u64 = 150 * 1024 * 1024;
const MAX_SINGLE_TRACK_BYTES: u64 = 48 * 1024 * 1024;

static STREAM_GEN: AtomicU64 = AtomicU64::new(0);

struct ActiveOnlinePlayback {
    generation: u64,
    buffer: Option<Arc<StreamBuffer>>,
    completed_path: Option<PathBuf>,
    promoted_to_file: bool,
    pending_seek_ms: Option<u64>,
}

/// Acción devuelta por [`handle_online_seek`] al intentar adelantar/retroceder una pista online.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnlineSeekAction {
    /// El archivo completo ya está en disco y listo para promover con `Play(path)` + `Seek`.
    PromoteAndSeek(PathBuf),
    /// El archivo completo ya está promovido: ejecutar `Seek` normal en `AudioEngine`.
    NormalSeek,
    /// La descarga en segundo plano aún no terminó: el salto se aplicará automáticamente al concluir.
    Deferred,
}

/// Metadatos en memoria de la pista online activa (para letras enriquecidas y SMTC sin tocar SQLite).
#[derive(Debug, Clone)]
pub struct ActiveOnlineMetadata {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub thumbnail_url: Option<String>,
}

fn active_metadata_state() -> &'static Mutex<Option<ActiveOnlineMetadata>> {
    static META: OnceLock<Mutex<Option<ActiveOnlineMetadata>>> = OnceLock::new();
    META.get_or_init(|| Mutex::new(None))
}

fn online_lyrics_cache(
) -> &'static Mutex<std::collections::HashMap<String, crate::state::RichLyricsData>> {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, crate::state::RichLyricsData>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

pub fn set_active_online_metadata(meta: ActiveOnlineMetadata) {
    if let Ok(mut guard) = active_metadata_state().lock() {
        *guard = Some(meta);
    }
}

pub fn active_online_metadata() -> Option<ActiveOnlineMetadata> {
    active_metadata_state().lock().ok().and_then(|g| g.clone())
}

pub fn get_cached_online_lyrics(video_id: &str) -> Option<crate::state::RichLyricsData> {
    online_lyrics_cache()
        .lock()
        .ok()
        .and_then(|g| g.get(video_id).cloned())
}

pub fn put_cached_online_lyrics(video_id: String, data: crate::state::RichLyricsData) {
    if let Ok(mut guard) = online_lyrics_cache().lock() {
        if guard.len() >= 32 {
            guard.clear();
        }
        guard.insert(video_id, data);
    }
}

fn active_state() -> &'static Mutex<Option<ActiveOnlinePlayback>> {
    static STATE: OnceLock<Mutex<Option<ActiveOnlinePlayback>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(None))
}

/// `true` si la reproducción actual pertenece a una sesión de Explorar Online.
pub fn has_active_online_stream() -> bool {
    active_state().lock().ok().is_some_and(|g| g.is_some())
}

/// Devuelve la ruta del último archivo online completo en disco (para reanudar tras `Stopped`).
pub fn last_completed_online_file() -> Option<PathBuf> {
    let guard = active_state().lock().ok()?;
    let path = guard.as_ref()?.completed_path.clone()?;
    path.is_file().then_some(path)
}

/// Cancela cualquier stream online o descarga de completado en segundo plano.
pub fn cancel_active_online_stream() {
    STREAM_GEN.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut guard) = active_state().lock() {
        if let Some(prev) = guard.take() {
            if let Some(buf) = prev.buffer {
                buf.cancel();
            }
        }
    }
    if let Ok(mut meta) = active_metadata_state().lock() {
        *meta = None;
    }
}

/// Decide cómo manejar un `player_seek` durante una sesión online sin congelar el `StreamPcmSource`.
pub fn handle_online_seek(position_ms: u64) -> OnlineSeekAction {
    let Ok(mut guard) = active_state().lock() else {
        return OnlineSeekAction::NormalSeek;
    };
    let Some(active) = guard.as_mut() else {
        return OnlineSeekAction::NormalSeek;
    };
    if active.promoted_to_file {
        return OnlineSeekAction::NormalSeek;
    }
    if let Some(path) = active.completed_path.clone().filter(|p| p.is_file()) {
        active.promoted_to_file = true;
        active.pending_seek_ms = None;
        if let Some(buf) = active.buffer.take() {
            buf.cancel();
        }
        return OnlineSeekAction::PromoteAndSeek(path);
    }
    active.pending_seek_ms = Some(position_ms);
    OnlineSeekAction::Deferred
}

/// `true` si la generación dada sigue siendo la reproducción online activa.
pub fn is_generation_active(generation: u64) -> bool {
    STREAM_GEN.load(Ordering::Acquire) == generation
}

fn sanitize_video_id(video_id: &str) -> String {
    video_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(32)
        .collect()
}

fn resolve_ytdlp_executable(tools_dir: &Path) -> Option<String> {
    #[cfg(target_os = "windows")]
    let local = tools_dir.join("yt-dlp.exe");
    #[cfg(not(target_os = "windows"))]
    let local = tools_dir.join("yt-dlp");

    if local.is_file() {
        return Some(local.to_string_lossy().to_string());
    }
    None
}

fn resolve_js_runtime_arg(tools_dir: &Path) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        for name in ["qjs.exe", "qjs-windows-x86_64.exe"] {
            let p = tools_dir.join(name);
            if p.is_file() {
                return Some(format!("quickjs:{}", p.to_string_lossy()));
            }
        }
        let deno = tools_dir.join("deno.exe");
        if deno.is_file() {
            return Some(format!("deno:{}", deno.to_string_lossy()));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let qjs = tools_dir.join("qjs");
        if qjs.is_file() {
            return Some(format!("quickjs:{}", qjs.to_string_lossy()));
        }
    }
    None
}

/// Poda LRU del directorio temporal de streams online para mantenerlo por debajo de `max_bytes`.
fn prune_online_cache(dir: &Path, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Ok(meta) = fs::metadata(&path) {
            let len = meta.len();
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total = total.saturating_add(len);
            files.push((path, len, mtime));
        }
    }
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, t)| *t);
    for (path, len, _) in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Descarga el `.m4a` completo con `yt-dlp + qjs.exe`, priorizando `preferred_itag` cuando existe.
async fn download_via_ytdlp(
    tools_dir: &Path,
    video_url: &str,
    target_path: &Path,
    preferred_itag: Option<u32>,
) -> AppResult<PathBuf> {
    let exe = resolve_ytdlp_executable(tools_dir).unwrap_or_else(|| "yt-dlp".to_string());
    let tmp_path = target_path.with_extension("part.m4a");
    let _ = fs::remove_file(&tmp_path);

    let format_expr = match preferred_itag {
        Some(itag) => format!(
            "{itag}/140/bestaudio[ext=m4a][acodec^=mp4a]/bestaudio[acodec^=mp4a]/bestaudio[ext=mp3]"
        ),
        None => "140/bestaudio[ext=m4a][acodec^=mp4a]/bestaudio[acodec^=mp4a]/bestaudio[ext=mp3]"
            .to_string(),
    };

    let mut cmd = Command::new(&exe);
    cmd.args([
        "--no-playlist",
        "--no-warnings",
        "--no-part",
        "--no-mtime",
        "--concurrent-fragments",
        "4",
    ]);
    if let Some(js_rt) = resolve_js_runtime_arg(tools_dir) {
        cmd.args(["--js-runtimes", &js_rt]);
    }
    cmd.args([
        "-f",
        &format_expr,
        "-o",
        &tmp_path.to_string_lossy(),
        "--",
        video_url,
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = tokio::time::timeout(Duration::from_secs(40), cmd.output())
        .await
        .map_err(|_| {
            let _ = fs::remove_file(&tmp_path);
            AppError::Network("Tiempo de espera agotado descargando audio con yt-dlp".into())
        })?
        .map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            AppError::Network(format!(
                "No se pudo ejecutar yt-dlp ({exe}): {e}. Instala herramientas en Descargas."
            ))
        })?;

    if !output.status.success() || !tmp_path.is_file() {
        let _ = fs::remove_file(&tmp_path);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("sin archivo de salida");
        return Err(AppError::Network(format!("yt-dlp falló: {detail}")));
    }

    if crate::audio::decode_file(&tmp_path).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::Audio(
            "El audio descargado por yt-dlp no es decodificable por el motor de audio.".into(),
        ));
    }

    fs::rename(&tmp_path, target_path)
        .map_err(|e| AppError::Io(format!("No se pudo guardar caché temporal de stream: {e}")))?;
    Ok(target_path.to_path_buf())
}

/// Descarga el primer 1 MiB (≈65 s de audio) desde InnerTube `ANDROID`/`IOS` usando `?range=`.
async fn fetch_innertube_preview_1mb(
    stream: &innertube::ResolvedOnlineStream,
) -> AppResult<(Vec<u8>, bool)> {
    let client = reqwest::Client::builder()
        .http1_only()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(12))
        .user_agent(&stream.user_agent)
        .build()
        .map_err(|e| AppError::Network(format!("Error creando cliente HTTP: {e}")))?;

    let target_len = stream
        .content_length
        .map(|len| len.min(PREVIEW_MAX_BYTES))
        .unwrap_or(PREVIEW_MAX_BYTES);
    let end = target_len.saturating_sub(1);
    let sep = if stream.url.contains('?') { '&' } else { '?' };
    let ranged_url = format!("{}{sep}range=0-{end}", stream.url);

    let resp =
        client.get(&ranged_url).send().await.map_err(|e| {
            AppError::Network(format!("Error conectando con InnerTube stream: {e}"))
        })?;

    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "InnerTube preview respondió HTTP {}",
            resp.status()
        )));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::Network(format!("Error leyendo preview InnerTube: {e}")))?;

    if bytes.is_empty() || bytes.len() as u64 > MAX_SINGLE_TRACK_BYTES {
        return Err(AppError::Network(
            "Preview de InnerTube vacío o inválido".into(),
        ));
    }

    let is_complete = stream
        .content_length
        .is_some_and(|total| bytes.len() as u64 >= total);
    Ok((bytes.to_vec(), is_complete))
}

/// Resultado de preparar la reproducción online.
pub enum OnlinePlaybackStart {
    /// Archivo ya cacheado (o descargado vía `yt-dlp`) listo para `AudioCommand::Play(path)`.
    FullFile {
        path: PathBuf,
        engine: OnlineStreamEngine,
        duration_ms: Option<i64>,
    },
    /// Arranque instantáneo por bloques paralelos *seek-aware* (~300 ms, estilo `ytm-rs`):
    /// primer bloque de 64 KiB listo y 4 workers en paralelo descargando 256 KiB con seek inmediato.
    BlockedStream {
        generation: u64,
        buffer: Arc<StreamBuffer>,
        ext: String,
        duration_ms: Option<i64>,
        target_path: PathBuf,
        url: String,
        user_agent: String,
    },
    /// Arranque instantáneo de respaldo (~0.7 s): primer 1 MiB en `buffer` + completado `yt-dlp`.
    InstantStream {
        generation: u64,
        buffer: Arc<StreamBuffer>,
        ext: String,
        duration_ms: Option<i64>,
        target_path: PathBuf,
        prefix_bytes: Vec<u8>,
        itag: Option<u32>,
    },
}

/// Prepara la reproducción online: caché LRU (<50 ms) → arranque instantáneo InnerTube (~0.7 s)
/// → respaldo completo con `yt-dlp`.
pub async fn start_online_playback(
    cache_dir: &Path,
    tools_dir: &Path,
    video_id: &str,
    video_url: &str,
    engine: OnlineStreamEngine,
) -> AppResult<OnlinePlaybackStart> {
    let safe_id = sanitize_video_id(video_id);
    if safe_id.is_empty() {
        return Err(AppError::InvalidInput("videoId inválido".into()));
    }

    cancel_active_online_stream();
    let generation = STREAM_GEN.load(Ordering::Acquire);

    let stream_dir = cache_dir.join("online_stream");
    fs::create_dir_all(&stream_dir)
        .map_err(|e| AppError::Io(format!("No se pudo crear caché online_stream: {e}")))?;

    let target = stream_dir.join(format!("{safe_id}.m4a"));
    if target.is_file() && fs::metadata(&target).is_ok_and(|m| m.len() > 1024) {
        if crate::audio::decode_file(&target).is_ok() {
            if let Ok(mut guard) = active_state().lock() {
                *guard = Some(ActiveOnlinePlayback {
                    generation,
                    buffer: None,
                    completed_path: Some(target.clone()),
                    promoted_to_file: true,
                    pending_seek_ms: None,
                });
            }
            return Ok(OnlinePlaybackStart::FullFile {
                path: target,
                engine,
                duration_ms: None,
            });
        }
        // Caché corrupta o en formato incompatible: la borramos y regeneramos limpio.
        let _ = fs::remove_file(&target);
    }

    // 1. Si el motor es InnerTube (defecto), probamos cada perfil candidato (`VISIONOS` → `IOS_PRODUCER` → `ANDROID` → `IOS`).
    if engine == OnlineStreamEngine::Innertube {
        if let Ok(candidates) = innertube::resolve_stream_candidates(video_id).await {
            for resolved in candidates {
                if resolved.supports_full_ranges {
                    let initial_end = resolved
                        .content_length
                        .map(|n| crate::online::stream_buffer::FIRST_BLOCK_BYTES.min(n))
                        .unwrap_or(crate::online::stream_buffer::FIRST_BLOCK_BYTES)
                        .saturating_sub(1);
                    if let Ok((first_blk, range_total)) = fetch_http_range_with_total(
                        &resolved.url,
                        &resolved.user_agent,
                        0,
                        initial_end,
                    )
                    .await
                    {
                        if !is_generation_active(generation) {
                            return Err(AppError::InvalidInput("Reproducción cancelada".into()));
                        }
                        // Validar que es un contenedor MP4 real (`ftyp`) y no una respuesta de error HTML.
                        let looks_mp4 = first_blk.len() >= 12 && &first_blk[4..8] == b"ftyp";
                        let total = resolved
                            .content_length
                            .or(range_total)
                            .filter(|&n| n > 0 && n <= MAX_SINGLE_TRACK_BYTES);
                        if looks_mp4 {
                            if let Some(total) = total {
                                if first_blk.len() as u64 >= total {
                                    let tmp = target.with_extension("part.m4a");
                                    if fs::write(&tmp, &first_blk).is_ok()
                                        && crate::audio::decode_file(&tmp).is_ok()
                                        && fs::rename(&tmp, &target).is_ok()
                                    {
                                        prune_online_cache(&stream_dir, MAX_ONLINE_CACHE_BYTES);
                                        if let Ok(mut guard) = active_state().lock() {
                                            *guard = Some(ActiveOnlinePlayback {
                                                generation,
                                                buffer: None,
                                                completed_path: Some(target.clone()),
                                                promoted_to_file: true,
                                                pending_seek_ms: None,
                                            });
                                        }
                                        return Ok(OnlinePlaybackStart::FullFile {
                                            path: target,
                                            engine: OnlineStreamEngine::Innertube,
                                            duration_ms: resolved.duration_ms,
                                        });
                                    }
                                    let _ = fs::remove_file(&tmp);
                                }

                                let buffer = StreamBuffer::new_blocked(total);
                                buffer.put_block(0, first_blk);

                                if let Ok(mut guard) = active_state().lock() {
                                    *guard = Some(ActiveOnlinePlayback {
                                        generation,
                                        buffer: Some(Arc::clone(&buffer)),
                                        completed_path: None,
                                        // `StreamPcmSource::try_seek` soporta seek inmediato en modo bloques!
                                        promoted_to_file: true,
                                        pending_seek_ms: None,
                                    });
                                }

                                return Ok(OnlinePlaybackStart::BlockedStream {
                                    generation,
                                    buffer,
                                    ext: resolved.ext,
                                    duration_ms: resolved.duration_ms,
                                    target_path: target,
                                    url: resolved.url,
                                    user_agent: resolved.user_agent,
                                });
                            }
                        }
                    }
                    // Si este perfil de rango completo falló en bloque 0, probamos el siguiente perfil.
                    continue;
                }

                // Respaldo 1 MiB si el cliente no soporta rangos completos (`ANDROID` / `IOS`).
                if let Ok((preview, is_complete)) = fetch_innertube_preview_1mb(&resolved).await {
                    if !is_generation_active(generation) {
                        return Err(AppError::InvalidInput("Reproducción cancelada".into()));
                    }
                    if preview.len() < 12 || &preview[4..8] != b"ftyp" {
                        continue;
                    }

                    // Si la canción entera cabe en <= 1 MiB, la guardamos y reproducimos directo!
                    if is_complete {
                        let tmp = target.with_extension("part.m4a");
                        if fs::write(&tmp, &preview).is_ok()
                            && crate::audio::decode_file(&tmp).is_ok()
                            && fs::rename(&tmp, &target).is_ok()
                        {
                            prune_online_cache(&stream_dir, MAX_ONLINE_CACHE_BYTES);
                            if let Ok(mut guard) = active_state().lock() {
                                *guard = Some(ActiveOnlinePlayback {
                                    generation,
                                    buffer: None,
                                    completed_path: Some(target.clone()),
                                    promoted_to_file: true,
                                    pending_seek_ms: None,
                                });
                            }
                            return Ok(OnlinePlaybackStart::FullFile {
                                path: target,
                                engine: OnlineStreamEngine::Innertube,
                                duration_ms: resolved.duration_ms,
                            });
                        }
                        let _ = fs::remove_file(&tmp);
                    }

                    let buffer = StreamBuffer::new();
                    if let Some(total) = resolved.content_length {
                        buffer.set_total_len(total);
                    }
                    buffer.push(&preview);

                    if let Ok(mut guard) = active_state().lock() {
                        *guard = Some(ActiveOnlinePlayback {
                            generation,
                            buffer: Some(Arc::clone(&buffer)),
                            completed_path: None,
                            promoted_to_file: false,
                            pending_seek_ms: None,
                        });
                    }

                    return Ok(OnlinePlaybackStart::InstantStream {
                        generation,
                        buffer,
                        ext: resolved.ext,
                        duration_ms: resolved.duration_ms,
                        target_path: target,
                        prefix_bytes: preview,
                        itag: resolved.itag,
                    });
                }
            }
        }
    }

    // 2. Respaldo directo con `yt-dlp` completo si el motor elegido es `ytdlp` o InnerTube falló.
    let path = download_via_ytdlp(tools_dir, video_url, &target, None).await?;
    prune_online_cache(&stream_dir, MAX_ONLINE_CACHE_BYTES);
    if let Ok(mut guard) = active_state().lock() {
        *guard = Some(ActiveOnlinePlayback {
            generation,
            buffer: None,
            completed_path: Some(path.clone()),
            promoted_to_file: true,
            pending_seek_ms: None,
        });
    }
    Ok(OnlinePlaybackStart::FullFile {
        path,
        engine: OnlineStreamEngine::Ytdlp,
        duration_ms: None,
    })
}

/// Datos necesarios para completar en segundo plano un stream instantáneo con `yt-dlp`.
pub struct InstantStreamJob {
    pub generation: u64,
    pub tools_dir: PathBuf,
    pub video_url: String,
    pub target_path: PathBuf,
    pub prefix_bytes: Vec<u8>,
    pub itag: Option<u32>,
    pub buffer: Arc<StreamBuffer>,
}

/// Descarga en segundo plano el archivo completo `.m4a` y empalma la cola sin cortes en `buffer`
/// (o invoca `on_promote(full_path, seek_ms)` si hubo un seek pendiente o los primeros bytes difieren).
pub async fn complete_instant_stream_bg<F>(job: InstantStreamJob, on_promote: F)
where
    F: FnOnce(PathBuf, Option<u64>) + Send + 'static,
{
    let InstantStreamJob {
        generation,
        tools_dir,
        video_url,
        target_path,
        prefix_bytes,
        itag,
        buffer,
    } = job;
    let result = download_via_ytdlp(&tools_dir, &video_url, &target_path, itag).await;
    if !is_generation_active(generation) || buffer.is_cancelled() {
        buffer.finish(false);
        return;
    }

    match result {
        Ok(full_path) => {
            if let Some(dir) = full_path.parent() {
                prune_online_cache(dir, MAX_ONLINE_CACHE_BYTES);
            }
            let pending_seek_ms = {
                if let Ok(mut guard) = active_state().lock() {
                    if let Some(active) = guard.as_mut() {
                        if active.generation == generation {
                            active.completed_path = Some(full_path.clone());
                            let seek = active.pending_seek_ms.take();
                            if seek.is_some() {
                                active.promoted_to_file = true;
                                active.buffer = None;
                            }
                            seek
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            // Si el usuario pidió adelantar mientras se completaba la descarga, promovemos ahora.
            if let Some(target_ms) = pending_seek_ms {
                buffer.cancel();
                if is_generation_active(generation) {
                    on_promote(full_path, Some(target_ms));
                }
                return;
            }

            match fs::read(&full_path) {
                Ok(full_bytes)
                    if full_bytes.len() >= prefix_bytes.len()
                        && full_bytes[..prefix_bytes.len()] == prefix_bytes[..] =>
                {
                    let tail = &full_bytes[prefix_bytes.len()..];
                    if !tail.is_empty() {
                        buffer.push(tail);
                    }
                    buffer.finish(true);
                }
                Ok(_) => {
                    // Distinto itag/codificación: relevamos al archivo completo en la posición actual.
                    if let Ok(mut guard) = active_state().lock() {
                        if let Some(active) = guard.as_mut() {
                            if active.generation == generation {
                                active.promoted_to_file = true;
                                active.buffer = None;
                            }
                        }
                    }
                    buffer.finish(false);
                    if is_generation_active(generation) {
                        on_promote(full_path, None);
                    }
                }
                Err(_) => {
                    buffer.finish(false);
                }
            }
        }
        Err(err) => {
            eprintln!("[online] yt-dlp background completion failed: {err}");
            if let Ok(mut guard) = active_state().lock() {
                if let Some(active) = guard.as_mut() {
                    if active.generation == generation {
                        active.pending_seek_ms = None;
                    }
                }
            }
            buffer.finish(false);
        }
    }
}

fn parse_content_range_total(header_val: &str) -> Option<u64> {
    let (_, total_str) = header_val.rsplit_once('/')?;
    total_str.trim().parse::<u64>().ok().filter(|&n| n > 0)
}

async fn fetch_http_range_with_total(
    url: &str,
    user_agent: &str,
    start: u64,
    end: u64,
) -> AppResult<(Vec<u8>, Option<u64>)> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .user_agent(user_agent)
        .build()
        .map_err(|e| AppError::Network(format!("Error creando cliente HTTP: {e}")))?;
    let resp = client
        .get(url)
        .header("Range", format!("bytes={start}-{end}"))
        .send()
        .await
        .map_err(|e| AppError::Network(format!("Error descargando bloque HTTP: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "Bloque HTTP respondió {}",
            resp.status()
        )));
    }
    let total = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_range_total);
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::Network(format!("Error leyendo bloque HTTP: {e}")))?;
    if bytes.is_empty() {
        return Err(AppError::Network("Bloque HTTP vacío".into()));
    }
    Ok((bytes.to_vec(), total))
}

#[cfg(test)]
async fn fetch_http_range(url: &str, user_agent: &str, start: u64, end: u64) -> AppResult<Vec<u8>> {
    fetch_http_range_with_total(url, user_agent, start, end)
        .await
        .map(|(b, _)| b)
}

/// 4 workers HTTP paralelos que descargan bloques de 256 KiB priorizando la posición actual / seek.
/// Al completar todos los bloques, guarda el `.m4a` en caché LRU sin invocar a `yt-dlp`.
pub async fn run_blocked_stream_workers(
    generation: u64,
    url: String,
    user_agent: String,
    target_path: PathBuf,
    buffer: Arc<StreamBuffer>,
) {
    let Ok(client) = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(15))
        .user_agent(&user_agent)
        .build()
    else {
        buffer.finish(false);
        return;
    };

    // 2 workers reducen throttling / 403 en pistas con menor tráfico del CDN de YouTube.
    let mut handles = Vec::with_capacity(2);
    for _ in 0..2 {
        let client_w = client.clone();
        let url_w = url.clone();
        let buf_w = Arc::clone(&buffer);
        handles.push(tokio::spawn(async move {
            while is_generation_active(generation) && !buf_w.is_cancelled() {
                let Some((idx, start, end)) = buf_w.claim_next_block() else {
                    break;
                };
                let range_hdr = format!("bytes={start}-{end}");
                let mut ok_bytes: Option<Vec<u8>> = None;
                for attempt in 0..5u32 {
                    if !is_generation_active(generation) || buf_w.is_cancelled() {
                        break;
                    }
                    match client_w
                        .get(&url_w)
                        .header("Range", &range_hdr)
                        .send()
                        .await
                    {
                        Ok(r) if r.status() == reqwest::StatusCode::PARTIAL_CONTENT => {
                            if let Ok(b) = r.bytes().await {
                                if !b.is_empty() {
                                    ok_bytes = Some(b.to_vec());
                                    break;
                                }
                            }
                        }
                        Ok(r) if r.status() == reqwest::StatusCode::OK => {
                            if let Ok(b) = r.bytes().await {
                                let s = usize::try_from(start).unwrap_or(usize::MAX);
                                if s < b.len() {
                                    let e = usize::try_from(end.saturating_add(1))
                                        .unwrap_or(b.len())
                                        .min(b.len());
                                    ok_bytes = Some(b[s..e].to_vec());
                                    break;
                                }
                            }
                        }
                        Ok(r) => {
                            eprintln!(
                                "Advertencia: BlockedStream bloque {idx} ({range_hdr}) HTTP {} (intento {})",
                                r.status(),
                                attempt + 1
                            );
                        }
                        Err(err) => {
                            eprintln!(
                                "Advertencia: BlockedStream bloque {idx} ({range_hdr}) error: {err} (intento {})",
                                attempt + 1
                            );
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(250 * u64::from(attempt + 1))).await;
                }
                if let Some(b) = ok_bytes {
                    buf_w.put_block(idx, b);
                } else {
                    buf_w.release_block(idx);
                    break;
                }
            }
        }));
    }

    for h in handles {
        let _ = h.await;
    }

    if !is_generation_active(generation) || buffer.is_cancelled() {
        return;
    }

    if let Some(all_bytes) = buffer.assemble_complete() {
        let tmp = target_path.with_extension("part.m4a");
        if fs::write(&tmp, &all_bytes).is_ok()
            && crate::audio::decode_file(&tmp).is_ok()
            && fs::rename(&tmp, &target_path).is_ok()
        {
            if let Some(dir) = target_path.parent() {
                prune_online_cache(dir, MAX_ONLINE_CACHE_BYTES);
            }
            if let Ok(mut guard) = active_state().lock() {
                if let Some(active) = guard.as_mut() {
                    if active.generation == generation {
                        active.completed_path = Some(target_path);
                    }
                }
            }
        } else {
            let _ = fs::remove_file(&tmp);
        }
    } else {
        buffer.finish(false);
    }
}

/// Descarga y cachea (LRU 250 MB) un videoclip MP4 720p H.264 (solo video, ya que se reproduce
/// silenciado y sincronizado con el motor de audio hi-fi de CX Player).
pub async fn download_video_clip_via_ytdlp(
    cache_dir: &Path,
    tools_dir: &Path,
    video_id: &str,
) -> Option<PathBuf> {
    let safe_id = sanitize_video_id(video_id);
    if safe_id.is_empty() {
        return None;
    }

    let dir = cache_dir.join("animated_covers");
    fs::create_dir_all(&dir).ok()?;
    let target = dir.join(format!("yt720_{safe_id}.mp4"));
    if target.is_file() && fs::metadata(&target).is_ok_and(|m| m.len() > 4096) {
        return Some(target);
    }

    let exe = resolve_ytdlp_executable(tools_dir).unwrap_or_else(|| "yt-dlp".to_string());
    let tmp = dir.join(format!("yt720_{safe_id}.part.mp4"));
    let _ = fs::remove_file(&tmp);
    let url = format!("https://music.youtube.com/watch?v={safe_id}");

    let mut cmd = tokio::process::Command::new(&exe);
    cmd.args([
        "--no-playlist",
        "--no-warnings",
        "--no-part",
        "--no-mtime",
        "--max-filesize",
        "65M",
    ]);
    if let Some(js_rt) = resolve_js_runtime_arg(tools_dir) {
        cmd.args(["--js-runtimes", &js_rt]);
    }
    cmd.args([
        "-f",
        "bestvideo[ext=mp4][vcodec^=avc1][height<=720]/best[ext=mp4][height<=720]/18",
        "-o",
        &tmp.to_string_lossy(),
        "--",
        &url,
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = tokio::time::timeout(Duration::from_secs(45), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() || !tmp.is_file() {
        let _ = fs::remove_file(&tmp);
        return None;
    }
    if fs::rename(&tmp, &target).is_err() {
        let _ = fs::remove_file(&tmp);
        return None;
    }
    crate::library::animated_cover::prune_lru_cache(
        &dir,
        crate::library::animated_cover::MAX_CACHE_TOTAL_BYTES,
    );
    Some(target)
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn online_seek_state_machine_handles_deferred_promote_normal_and_cancel() {
        cancel_active_online_stream();
        assert!(!has_active_online_stream());
        assert!(last_completed_online_file().is_none());
        assert!(matches!(
            handle_online_seek(30_000),
            OnlineSeekAction::NormalSeek
        ));

        // 1. Sesión InstantStream en curso (sin archivo completo aún): el seek se difiere.
        let generation = STREAM_GEN.fetch_add(1, Ordering::AcqRel) + 1;
        let buffer = StreamBuffer::new();
        {
            let mut guard = active_state().lock().unwrap();
            *guard = Some(ActiveOnlinePlayback {
                generation,
                buffer: Some(Arc::clone(&buffer)),
                completed_path: None,
                promoted_to_file: false,
                pending_seek_ms: None,
            });
        }
        assert!(has_active_online_stream());
        assert!(matches!(
            handle_online_seek(45_000),
            OnlineSeekAction::Deferred
        ));

        // 2. Termina la descarga en disco: el siguiente seek promueve al archivo completo.
        let tmp_file =
            std::env::temp_dir().join(format!("cx_online_seek_test_{}.m4a", std::process::id()));
        let _ = fs::write(&tmp_file, b"dummy-m4a");
        {
            let mut guard = active_state().lock().unwrap();
            if let Some(active) = guard.as_mut() {
                active.completed_path = Some(tmp_file.clone());
            }
        }
        assert_eq!(last_completed_online_file(), Some(tmp_file.clone()));
        match handle_online_seek(60_000) {
            OnlineSeekAction::PromoteAndSeek(p) => assert_eq!(p, tmp_file),
            other => panic!(
                "Expected PromoteAndSeek, got {:?}",
                std::mem::discriminant(&other)
            ),
        }
        assert!(buffer.is_cancelled());

        // 3. Una vez promovido, los siguientes seeks van directo al motor (`NormalSeek`).
        assert!(matches!(
            handle_online_seek(90_000),
            OnlineSeekAction::NormalSeek
        ));

        // 4. Metadatos online y caché en memoria de letras enriquecidas (sin SQLite).
        set_active_online_metadata(ActiveOnlineMetadata {
            video_id: "vid_test_1".to_string(),
            title: "No Surprises".to_string(),
            artist: "Radiohead".to_string(),
            album: Some("OK Computer".to_string()),
            duration_ms: Some(229_000),
            thumbnail_url: Some("https://example.com/cover.jpg".to_string()),
        });
        assert_eq!(
            active_online_metadata().map(|m| m.video_id),
            Some("vid_test_1".to_string())
        );
        let sample_lyrics = crate::state::RichLyricsData {
            track_id: -1,
            provider: "better-lyrics".to_string(),
            word_synced: true,
            lines: Vec::new(),
            plain_text: Some("A heart that's full up like a landfill".to_string()),
        };
        put_cached_online_lyrics("vid_test_1".to_string(), sample_lyrics.clone());
        assert_eq!(
            get_cached_online_lyrics("vid_test_1").map(|l| l.provider),
            Some("better-lyrics".to_string())
        );

        // 5. Al cancelar (cambio a pista local o Stop), la sesión online y sus metadatos quedan limpios.
        cancel_active_online_stream();
        assert!(!has_active_online_stream());
        assert!(active_online_metadata().is_none());
        assert!(last_completed_online_file().is_none());
        let _ = fs::remove_file(&tmp_file);
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    use std::time::Instant;

    #[test]
    #[ignore]
    fn test_live_youtube_stream_decodes_pcm() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let appdata = std::env::var("APPDATA").unwrap();
            let tools_dir = PathBuf::from(appdata)
                .join("com.maucx.cxplayer")
                .join("tools");
            let cache_dir = std::env::temp_dir().join("cx_live_instant_test");
            let _ = fs::remove_dir_all(&cache_dir);

            let t0 = Instant::now();
            let started = start_online_playback(
                &cache_dir,
                &tools_dir,
                "u5CVsCnxyXg",
                "https://music.youtube.com/watch?v=u5CVsCnxyXg",
                OnlineStreamEngine::Innertube,
            )
            .await
            .expect("start_online_playback failed");
            let elapsed = t0.elapsed();

            match started {
                OnlinePlaybackStart::BlockedStream {
                    generation,
                    buffer,
                    ext,
                    duration_ms,
                    target_path,
                    url,
                    user_agent,
                } => {
                    println!(
                        "BLOCKED STREAM (VISIONOS/ytm-rs) in {:?} | dur_ms={duration_ms:?}",
                        elapsed
                    );
                    let workers = tokio::spawn(run_blocked_stream_workers(
                        generation,
                        url,
                        user_agent,
                        target_path,
                        Arc::clone(&buffer),
                    ));
                    let (mut src, info) = crate::audio::open_stream_source(
                        buffer,
                        Some(&ext),
                        duration_ms.map(|ms| Duration::from_millis(ms as u64)),
                    )
                    .expect("open_stream_source failed on blocked stream");
                    println!("Symphonia opened (seekable): {info:?}");
                    let mut non_zero = 0usize;
                    let mut checked = 0usize;
                    while checked < 264_600 && non_zero < 200 {
                        if let Some(s) = src.next() {
                            checked += 1;
                            if s.abs() > 1e-4 {
                                non_zero += 1;
                            }
                        } else {
                            break;
                        }
                    }
                    println!(
                        "Decoded initial non_zero={non_zero} / {checked} samples in {:?}",
                        t0.elapsed()
                    );
                    assert!(non_zero > 0, "Expected real PCM audio from blocked stream");

                    // Probar seek instantáneo al minuto 2:00 (120_000 ms) sin esperar a yt-dlp!
                    let t_seek = Instant::now();
                    rodio::Source::try_seek(&mut src, Duration::from_secs(120))
                        .expect("try_seek must succeed on blocked stream");
                    let mut seek_nz = 0usize;
                    let mut seek_chk = 0usize;
                    while seek_chk < 400_000 && seek_nz < 100 {
                        if let Some(s) = src.next() {
                            seek_chk += 1;
                            if s.abs() > 1e-4 {
                                seek_nz += 1;
                            }
                        } else {
                            break;
                        }
                    }
                    println!(
                        "INSTANT SEEK to 2:00 decoded non_zero={seek_nz} / {seek_chk} in {:?}",
                        t_seek.elapsed()
                    );
                    assert!(seek_nz > 0, "Expected real PCM audio after instant seek");

                    // Diagnóstico directo de canción desde página de artista (Billie Eilish)
                    let artist_search = innertube::search("Billie Eilish", Some("artists"))
                        .await
                        .expect("search artist");
                    if let Some(ar) = artist_search.artists.first() {
                        let artist_page = innertube::get_artist(&ar.browse_id)
                            .await
                            .expect("get_artist");
                        println!(
                            "ARTIST {} ({}): {} songs",
                            ar.name,
                            ar.browse_id,
                            artist_page.songs.len()
                        );
                        if let Some(song) = artist_page.songs.first() {
                            println!(
                                "ARTIST SONG[0]: title={} vid={} dur={:?}",
                                song.title, song.video_id, song.duration_ms
                            );
                            let res = innertube::resolve_stream_url_experimental(&song.video_id)
                                .await;
                            println!(
                                "ARTIST SONG resolve: {:?}",
                                res.as_ref().map(|r| (
                                    &r.client_name,
                                    r.supports_full_ranges,
                                    r.itag,
                                    r.content_length,
                                    r.duration_ms
                                ))
                            );
                            if let Ok(stream) = res {
                                let total = stream.content_length.unwrap_or(0);
                                let first = fetch_http_range(&stream.url, &stream.user_agent, 0, 65_535)
                                    .await
                                    .expect("first block");
                                let abuf = StreamBuffer::new_blocked(total);
                                abuf.put_block(0, first);
                                let agen = STREAM_GEN.fetch_add(1, Ordering::AcqRel) + 1;
                                let aw = tokio::spawn(run_blocked_stream_workers(
                                    agen,
                                    stream.url.clone(),
                                    stream.user_agent.clone(),
                                    cache_dir.join("artist_test.m4a"),
                                    Arc::clone(&abuf),
                                ));
                                let reader = crate::online::stream_buffer::StreamReader::new(Arc::clone(&abuf));
                                let mss = symphonia::core::io::MediaSourceStream::new(Box::new(reader), Default::default());
                                let mut hint = symphonia::core::probe::Hint::new();
                                hint.with_extension("m4a");
                                let mut probed = symphonia::default::get_probe()
                                    .format(&hint, mss, &Default::default(), &Default::default())
                                    .expect("probe artist");
                                let tid = probed.format.tracks()[0].id;
                                let sr = probed.format.tracks()[0].codec_params.sample_rate.unwrap();
                                let p0 = probed.format.next_packet().expect("p0");
                                println!("ARTIST p0 ts={} ({:.2}s)", p0.ts(), p0.ts() as f64 / sr as f64);
                                let sres = probed.format.seek(
                                    symphonia::core::formats::SeekMode::Coarse,
                                    symphonia::core::formats::SeekTo::Time {
                                        time: symphonia::core::units::Time::from(Duration::from_secs(90)),
                                        track_id: Some(tid),
                                    },
                                );
                                println!("ARTIST seek(90s) res={sres:?}");
                                let p1 = probed.format.next_packet().expect("p1");
                                let p1_sec = p1.ts() as f64 / sr as f64;
                                println!("ARTIST p1 after seek ts={} ({p1_sec:.2}s)", p1.ts());
                                assert!(
                                    p1_sec >= 85.0 && p1_sec <= 95.0,
                                    "Expected artist seek near 90s, got {p1_sec:.2}s"
                                );
                                abuf.cancel();
                                let _ = aw.await;
                            }
                        }
                    }

                    // Probar resolución de videoclip 720p H.264 instantáneo
                    let t_vid = Instant::now();
                    let vid = innertube::resolve_video_stream_720p("u5CVsCnxyXg").await;
                    println!(
                        "VIDEO 720p resolved in {:?}: {:?}",
                        t_vid.elapsed(),
                        vid.as_ref().map(|v| (v.width, v.height, v.content_length))
                    );
                    if let Some(v) = vid {
                        let first = fetch_http_range(&v.url, &v.user_agent, 0, 65_535).await;
                        println!("VIDEO first 64KiB range status: {:?}", first.as_ref().map(|b| b.len()));
                        assert!(first.is_ok(), "Expected 720p video range request to succeed");
                    }

                    cancel_active_online_stream();
                    let _ = workers.await;
                }
                OnlinePlaybackStart::InstantStream {
                    buffer,
                    ext,
                    duration_ms,
                    prefix_bytes,
                    itag,
                    ..
                } => {
                    println!(
                        "INSTANT START in {:?} | preview={} bytes | itag={itag:?} | dur_ms={duration_ms:?}",
                        elapsed,
                        prefix_bytes.len()
                    );
                    let (mut src, info) =
                        crate::audio::open_stream_source(buffer, Some(&ext), None)
                            .expect("open_stream_source failed on 1MiB preview");
                    println!("Symphonia opened: {info:?}");
                    let mut non_zero = 0usize;
                    let mut checked = 0usize;
                    // Lee hasta ~3 s de audio (44100 Hz * 2 canales * 3 = 264,600 muestras) sin dormir por muestra.
                    while checked < 264_600 && non_zero < 200 {
                        if let Some(s) = src.next() {
                            checked += 1;
                            if s.abs() > 1e-4 {
                                non_zero += 1;
                            }
                        } else {
                            break;
                        }
                    }
                    println!(
                        "Decoded non_zero={non_zero} / {checked} samples in {:?}",
                        t0.elapsed()
                    );
                    assert!(non_zero > 0, "Expected real PCM audio from instant preview");
                }
                OnlinePlaybackStart::FullFile { path, engine, duration_ms } => {
                    println!(
                        "FULL FILE in {:?} | engine={engine:?} | dur_ms={duration_ms:?} | path={path:?}",
                        elapsed
                    );
                }
            }
            let _ = fs::remove_dir_all(&cache_dir);
        });
    }
}
