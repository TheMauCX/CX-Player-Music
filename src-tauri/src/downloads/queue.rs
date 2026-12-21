//! Cola de descargas concurrentes, etiquetado e importación automática a la biblioteca (WP53).

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, Url};
use rusqlite::OptionalExtension;

use crate::db::repo_downloads::{self, now_unix_secs, DownloadRecord};
use crate::db::{repo_playlists, repo_tracks, Db};
use crate::downloads::process::{
    resolve_unique_dest_path, run_download_process, run_probe_process, validate_download_url,
    validate_output_in_dest_dir, ActiveProcessHandle, DownloadProcessOutcome, ProgressUpdate,
    DEFAULT_PROBE_TIMEOUT, DEFAULT_STALL_TIMEOUT, MAX_PLAYLIST_ENTRIES,
};
use crate::downloads::tools::{self, get_tools_status, resolve_installed_tools, ToolsEndpoints};
use crate::error::{AppError, AppResult};
use crate::events::{
    emit_download_progress, emit_download_tools_throttled, DownloadProgressThrottle,
    DownloadToolsThrottle,
};
use crate::library::scanner::{self, normalize_path};
use crate::library::tags;
use crate::state::{
    DownloadItem, DownloadRequest, DownloadSettings, DownloadStatus, DownloadToolsProgressEvent,
    DownloadToolsStatus, ProbeResult, RootKind, TrackLink, TrackPatch,
};

const MAX_THUMBNAIL_BYTES: usize = 10 * 1024 * 1024;

/// Canal abstracto de emisión de eventos de descargas (implementado por `AppHandle` y mocks de test).
pub trait DownloadEventEmitter: Send + Sync {
    fn emit_progress(&self, item: &DownloadItem);
    fn emit_tools(&self, event: &DownloadToolsProgressEvent);
}

/// Emisor nulo por defecto (usado antes de conectar un `AppHandle`, p. ej. en `AppState::default()`).
pub struct NoopDownloadEmitter;

impl DownloadEventEmitter for NoopDownloadEmitter {
    fn emit_progress(&self, _item: &DownloadItem) {}
    fn emit_tools(&self, _event: &DownloadToolsProgressEvent) {}
}

/// Emisor respaldado por `tauri::AppHandle` con throttle automático para `download://tools`.
pub struct TauriDownloadEmitter<R: tauri::Runtime> {
    app: tauri::AppHandle<R>,
    tools_throttle: Mutex<DownloadToolsThrottle>,
}

impl<R: tauri::Runtime> TauriDownloadEmitter<R> {
    pub fn new(app: tauri::AppHandle<R>) -> Self {
        Self {
            app,
            tools_throttle: Mutex::new(DownloadToolsThrottle::new()),
        }
    }
}

impl<R: tauri::Runtime> DownloadEventEmitter for TauriDownloadEmitter<R> {
    fn emit_progress(&self, item: &DownloadItem) {
        let _ = emit_download_progress(&self.app, item);
    }

    fn emit_tools(&self, event: &DownloadToolsProgressEvent) {
        if let Ok(mut throttle) = self.tools_throttle.lock() {
            let _ = emit_download_tools_throttled(&self.app, &mut throttle, event);
        }
    }
}

struct ActiveJob {
    handle: Arc<ActiveProcessHandle>,
    job_dir: PathBuf,
    progress: ProgressUpdate,
}

#[derive(Default)]
struct QueueInner {
    pending: VecDeque<i64>,
    active: HashMap<i64, ActiveJob>,
    shutdown: bool,
}

/// Gestor central de herramientas, sondeo y cola concurrente de descargas con `yt-dlp`.
pub struct DownloadManager {
    db: Arc<Db>,
    cache_dir: PathBuf,
    tools_dir: PathBuf,
    default_dest_dir: PathBuf,
    endpoints: ToolsEndpoints,
    stall_timeout: Duration,
    probe_timeout: Duration,
    tools_install_lock: Arc<tokio::sync::Mutex<()>>,
    inner: Arc<Mutex<QueueInner>>,
    emitter: Mutex<Arc<dyn DownloadEventEmitter>>,
}

impl DownloadManager {
    pub fn new(
        db: Arc<Db>,
        cache_dir: PathBuf,
        tools_dir: PathBuf,
        default_dest_dir: PathBuf,
    ) -> Arc<Self> {
        // Recupera cualquier descarga que quedara a medias en una sesión anterior.
        let _ = db.write(|conn| repo_downloads::recover_interrupted(conn));

        Arc::new(Self {
            db,
            cache_dir,
            tools_dir,
            default_dest_dir,
            endpoints: ToolsEndpoints::default(),
            stall_timeout: DEFAULT_STALL_TIMEOUT,
            probe_timeout: DEFAULT_PROBE_TIMEOUT,
            tools_install_lock: Arc::new(tokio::sync::Mutex::new(())),
            inner: Arc::new(Mutex::new(QueueInner::default())),
            emitter: Mutex::new(Arc::new(NoopDownloadEmitter)),
        })
    }

    /// Constructor configurable para tests (endpoints locales y timeouts cortos).
    #[cfg(test)]
    pub fn new_for_test(
        db: Arc<Db>,
        cache_dir: PathBuf,
        tools_dir: PathBuf,
        default_dest_dir: PathBuf,
        endpoints: ToolsEndpoints,
        stall_timeout: Duration,
        probe_timeout: Duration,
        emitter: Arc<dyn DownloadEventEmitter>,
    ) -> Arc<Self> {
        let _ = db.write(|conn| repo_downloads::recover_interrupted(conn));
        Arc::new(Self {
            db,
            cache_dir,
            tools_dir,
            default_dest_dir,
            endpoints,
            stall_timeout,
            probe_timeout,
            tools_install_lock: Arc::new(tokio::sync::Mutex::new(())),
            inner: Arc::new(Mutex::new(QueueInner::default())),
            emitter: Mutex::new(emitter),
        })
    }

    /// Conecta el emisor de eventos (p. ej. `TauriDownloadEmitter` tras arrancar la app).
    pub fn set_emitter(&self, emitter: Arc<dyn DownloadEventEmitter>) {
        if let Ok(mut guard) = self.emitter.lock() {
            *guard = emitter;
        }
    }

    fn current_emitter(&self) -> Arc<dyn DownloadEventEmitter> {
        self.emitter
            .lock()
            .map(|g| Arc::clone(&*g))
            .unwrap_or_else(|_| Arc::new(NoopDownloadEmitter))
    }

    pub fn tools_dir(&self) -> &Path {
        &self.tools_dir
    }

    /// Comprueba que `Settings.downloads.enabled == true`; si no, falla con `INVALID_INPUT`
    /// sin tocar la red ni lanzar procesos.
    pub fn ensure_enabled(&self) -> AppResult<DownloadSettings> {
        let settings = self.db.read(repo_tracks::get_settings).unwrap_or_default();
        if !settings.downloads.enabled {
            return Err(AppError::InvalidInput(
                "Las descargas están desactivadas en Ajustes".into(),
            ));
        }
        Ok(settings.downloads)
    }

    fn resolve_dest_dir(&self, request_dir: Option<&str>, cfg: &DownloadSettings) -> PathBuf {
        request_dir
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                cfg.dest_dir
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .map(PathBuf::from)
            .unwrap_or_else(|| self.default_dest_dir.clone())
    }

    /// Devuelve el estado de instalación local de las herramientas sin hacer peticiones de red.
    pub fn tools_status(&self) -> DownloadToolsStatus {
        get_tools_status(&self.tools_dir)
    }

    /// Instala o actualiza `yt-dlp` y `QuickJS` verificando SHA-256.
    pub async fn install_tools(&self) -> AppResult<DownloadToolsStatus> {
        self.ensure_enabled()?;
        let _guard = self.tools_install_lock.lock().await;
        let emitter = self.current_emitter();
        tools::install_or_update_tools(&self.tools_dir, &self.endpoints, move |evt| {
            emitter.emit_tools(&evt);
        })
        .await
    }

    /// Sondea una URL pública `https://` y devuelve título, autor, duración, miniatura y entradas.
    pub async fn probe(&self, url: String) -> AppResult<ProbeResult> {
        self.ensure_enabled()?;
        let validated = validate_download_url(&url)?;
        let installed = resolve_installed_tools(&self.tools_dir)?;
        let js_spec = installed.js_runtime_spec();
        let ytdlp_path = installed.ytdlp_path;
        let timeout = self.probe_timeout;

        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::Builder::new()
            .name("cx-dl-probe".into())
            .spawn(move || {
                let res = run_probe_process(&ytdlp_path, &js_spec, &validated, timeout);
                let _ = tx.send(res);
            })
            .map_err(|e| AppError::Internal(format!("No se pudo lanzar hilo de sondeo: {e}")))?;

        rx.await
            .map_err(|_| AppError::Internal("El hilo de sondeo terminó inesperadamente".into()))?
    }

    /// Encola una o varias URLs y arranca los trabajadores respetando `max_concurrent` (1..=3).
    pub fn start_downloads(
        self: &Arc<Self>,
        request: DownloadRequest,
    ) -> AppResult<Vec<DownloadItem>> {
        let cfg = self.ensure_enabled()?;
        if request.urls.is_empty() {
            return Err(AppError::InvalidInput(
                "Debe indicar al menos una URL para descargar".into(),
            ));
        }
        if request.urls.len() > MAX_PLAYLIST_ENTRIES {
            return Err(AppError::InvalidInput(format!(
                "Máximo {MAX_PLAYLIST_ENTRIES} URLs por tanda"
            )));
        }

        // Valida todas las URLs antes de insertar ninguna fila.
        let mut validated_urls = Vec::with_capacity(request.urls.len());
        for raw in &request.urls {
            validated_urls.push(validate_download_url(raw)?);
        }

        // Comprueba que las herramientas existan antes de encolar.
        let _ = resolve_installed_tools(&self.tools_dir)?;

        let dest_dir = self.resolve_dest_dir(request.dest_dir.as_deref(), &cfg);
        fs::create_dir_all(&dest_dir)?;
        let dest_str = dest_dir.to_string_lossy().to_string();

        let mut items = Vec::with_capacity(validated_urls.len());
        let mut ids = Vec::with_capacity(validated_urls.len());

        for url in validated_urls {
            let rec = self.db.write(|conn| {
                repo_downloads::insert_download(
                    conn,
                    &url,
                    None,
                    Some(&dest_str),
                    request.playlist_id,
                )
            })?;
            let item = rec.to_item(None, None, None);
            ids.push(rec.id);
            items.push(item);
        }

        let emitter = self.current_emitter();
        for item in &items {
            emitter.emit_progress(item);
        }

        {
            let mut inner = self
                .inner
                .lock()
                .map_err(|e| AppError::Internal(format!("Download queue lock poisoned: {e}")))?;
            if inner.shutdown {
                return Err(AppError::Internal(
                    "El gestor de descargas se está cerrando".into(),
                ));
            }
            for id in ids {
                inner.pending.push_back(id);
            }
        }

        self.schedule_workers();
        Ok(items)
    }

    /// Reencola una descarga en estado `error` o `cancelled`.
    pub fn retry_download(self: &Arc<Self>, id: i64) -> AppResult<DownloadItem> {
        self.ensure_enabled()?;
        let _ = resolve_installed_tools(&self.tools_dir)?;
        let rec = self
            .db
            .write(|conn| repo_downloads::reset_for_retry(conn, id))?;
        let _ = validate_download_url(&rec.url)?;
        let item = rec.to_item(None, None, None);

        self.current_emitter().emit_progress(&item);

        {
            let mut inner = self
                .inner
                .lock()
                .map_err(|e| AppError::Internal(format!("Download queue lock poisoned: {e}")))?;
            if !inner.shutdown && !inner.pending.contains(&id) && !inner.active.contains_key(&id) {
                inner.pending.push_back(id);
            }
        }

        self.schedule_workers();
        Ok(item)
    }

    /// Cancela una descarga en cola o en curso, matando todo el árbol de procesos y limpiando parciales.
    pub fn cancel_download(&self, id: i64) -> AppResult<()> {
        let rec = self
            .db
            .read(|conn| repo_downloads::get_download(conn, id))?;
        if matches!(
            rec.status,
            DownloadStatus::Done | DownloadStatus::Cancelled | DownloadStatus::Error
        ) {
            return Ok(());
        }

        let active_to_kill: Option<(Arc<ActiveProcessHandle>, PathBuf)> = {
            let mut inner = self
                .inner
                .lock()
                .map_err(|e| AppError::Internal(format!("Download queue lock poisoned: {e}")))?;
            inner.pending.retain(|&queued_id| queued_id != id);
            inner
                .active
                .get(&id)
                .map(|job| (Arc::clone(&job.handle), job.job_dir.clone()))
        };

        if let Some((handle, job_dir)) = active_to_kill {
            handle.terminate();
            cleanup_job_dir(&job_dir);
        }

        let finished_at = Some(now_unix_secs());
        self.db.write(|conn| {
            repo_downloads::update_status(
                conn,
                id,
                DownloadStatus::Cancelled,
                Some("Cancelada por el usuario"),
                finished_at,
            )
        })?;

        if let Ok(updated) = self.db.read(|conn| repo_downloads::get_download(conn, id)) {
            self.current_emitter()
                .emit_progress(&updated.to_item(None, None, None));
        }

        Ok(())
    }

    /// Lista todas las descargas ordenadas por `created_at DESC`, enriquecidas con progreso en vivo.
    pub fn list_downloads(&self) -> AppResult<Vec<DownloadItem>> {
        let records = self.db.read(repo_downloads::list_downloads)?;
        let live: HashMap<i64, ProgressUpdate> = self
            .inner
            .lock()
            .map(|g| {
                g.active
                    .iter()
                    .map(|(&id, job)| (id, job.progress))
                    .collect()
            })
            .unwrap_or_default();

        Ok(records
            .into_iter()
            .map(|rec| {
                let prog = live.get(&rec.id).copied().unwrap_or_default();
                rec.to_item(prog.percent, prog.speed_bps, prog.eta_s)
            })
            .collect())
    }

    /// Borra filas terminales (`done`, `error`, `cancelled`) de SQLite. Jamás borra archivos del disco.
    pub fn clear_history(&self) -> AppResult<usize> {
        self.db.write(|conn| repo_downloads::clear_history(conn))
    }

    /// Cancela y mata todos los procesos activos al cerrar la aplicación.
    pub fn shutdown(&self) {
        let handles: Vec<(Arc<ActiveProcessHandle>, PathBuf)> = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            inner.shutdown = true;
            inner.pending.clear();
            inner
                .active
                .values()
                .map(|job| (Arc::clone(&job.handle), job.job_dir.clone()))
                .collect()
        };

        for (handle, job_dir) in handles {
            handle.terminate();
            cleanup_job_dir(&job_dir);
        }
    }

    fn effective_max_concurrent(&self) -> usize {
        let configured = self
            .db
            .read(repo_tracks::get_settings)
            .map(|s| s.downloads.max_concurrent)
            .unwrap_or(2);
        configured.clamp(1, 3) as usize
    }

    fn schedule_workers(self: &Arc<Self>) {
        let max_concurrent = self.effective_max_concurrent();
        loop {
            let next_job: Option<(i64, Arc<ActiveProcessHandle>, PathBuf)> = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                if inner.shutdown || inner.active.len() >= max_concurrent {
                    return;
                }
                let Some(id) = inner.pending.pop_front() else {
                    return;
                };
                let handle = ActiveProcessHandle::new();
                let job_dir = self.job_dir_for_id(id);
                inner.active.insert(
                    id,
                    ActiveJob {
                        handle: Arc::clone(&handle),
                        job_dir: job_dir.clone(),
                        progress: ProgressUpdate::default(),
                    },
                );
                Some((id, handle, job_dir))
            };

            let Some((id, handle, job_dir)) = next_job else {
                return;
            };

            let manager = Arc::clone(self);
            let _ = std::thread::Builder::new()
                .name(format!("cx-dl-worker-{id}"))
                .spawn(move || {
                    manager.run_worker(id, handle, job_dir);
                });
        }
    }

    fn job_dir_for_id(&self, id: i64) -> PathBuf {
        let dest = self
            .db
            .read(|conn| repo_downloads::get_download(conn, id))
            .ok()
            .and_then(|r| r.dest_dir)
            .map(PathBuf::from)
            .unwrap_or_else(|| self.default_dest_dir.clone());
        dest.join(format!(".cx-dl-{id}"))
    }

    fn emit_record_status(&self, id: i64, progress: ProgressUpdate) {
        if let Ok(rec) = self.db.read(|conn| repo_downloads::get_download(conn, id)) {
            let item = rec.to_item(progress.percent, progress.speed_bps, progress.eta_s);
            self.current_emitter().emit_progress(&item);
        }
    }

    fn finish_worker_slot(self: &Arc<Self>, id: i64, job_dir: &Path) {
        cleanup_job_dir(job_dir);
        if let Ok(mut inner) = self.inner.lock() {
            inner.active.remove(&id);
        }
        self.schedule_workers();
    }

    fn run_worker(self: &Arc<Self>, id: i64, handle: Arc<ActiveProcessHandle>, job_dir: PathBuf) {
        let result = self.execute_single_download(id, &handle, &job_dir);
        match result {
            Ok(WorkerOutcome::Done) => {}
            Ok(WorkerOutcome::Cancelled) => {
                let _ = self.db.write(|conn| {
                    repo_downloads::update_status(
                        conn,
                        id,
                        DownloadStatus::Cancelled,
                        Some("Cancelada por el usuario"),
                        Some(now_unix_secs()),
                    )
                });
                self.emit_record_status(id, ProgressUpdate::default());
            }
            Err(err) => {
                if handle.is_cancelled() {
                    let _ = self.db.write(|conn| {
                        repo_downloads::update_status(
                            conn,
                            id,
                            DownloadStatus::Cancelled,
                            Some("Cancelada por el usuario"),
                            Some(now_unix_secs()),
                        )
                    });
                } else {
                    let msg = err.to_string();
                    let _ = self.db.write(|conn| {
                        repo_downloads::update_status(
                            conn,
                            id,
                            DownloadStatus::Error,
                            Some(&msg),
                            Some(now_unix_secs()),
                        )
                    });
                }
                self.emit_record_status(id, ProgressUpdate::default());
            }
        }

        self.finish_worker_slot(id, &job_dir);
    }

    fn execute_single_download(
        &self,
        id: i64,
        handle: &Arc<ActiveProcessHandle>,
        job_dir: &Path,
    ) -> AppResult<WorkerOutcome> {
        let rec = self
            .db
            .read(|conn| repo_downloads::get_download(conn, id))?;
        if handle.is_cancelled() || rec.status == DownloadStatus::Cancelled {
            return Ok(WorkerOutcome::Cancelled);
        }

        let validated_url = validate_download_url(&rec.url)?;
        let installed = resolve_installed_tools(&self.tools_dir)?;
        let js_spec = installed.js_runtime_spec();

        let settings = self.db.read(repo_tracks::get_settings).unwrap_or_default();
        let dest_dir = self.resolve_dest_dir(rec.dest_dir.as_deref(), &settings.downloads);
        fs::create_dir_all(&dest_dir)?;
        fs::create_dir_all(job_dir)?;

        // 1. Fase Probing (best-effort para obtener título, uploader y miniatura).
        self.db.write(|conn| {
            repo_downloads::update_status(conn, id, DownloadStatus::Probing, None, None)
        })?;
        self.emit_record_status(id, ProgressUpdate::default());

        let mut probed_title = rec.title.clone();
        let mut probed_artist: Option<String> = None;
        let mut probed_thumbnail: Option<String> = None;

        if let Ok(probe_res) = run_probe_process(
            &installed.ytdlp_path,
            &js_spec,
            &validated_url,
            self.probe_timeout,
        ) {
            if let Some(entry) = probe_res.entries.into_iter().next() {
                if !entry.title.trim().is_empty() {
                    probed_title = Some(entry.title);
                }
                probed_artist = entry.uploader;
                probed_thumbnail = entry.thumbnail_url;
                if let Some(ref title) = probed_title {
                    let _ = self
                        .db
                        .write(|conn| repo_downloads::update_title(conn, id, Some(title)));
                }
            }
        }

        if handle.is_cancelled() {
            return Ok(WorkerOutcome::Cancelled);
        }

        // 2. Fase Downloading
        self.db.write(|conn| {
            repo_downloads::update_status(conn, id, DownloadStatus::Downloading, None, None)
        })?;
        self.emit_record_status(id, ProgressUpdate::default());

        let rec_snapshot = self
            .db
            .read(|conn| repo_downloads::get_download(conn, id))?;
        let inner_ref = Arc::clone(&self.inner);
        let emitter = self.current_emitter();
        let throttle = Arc::new(Mutex::new(DownloadProgressThrottle::new()));
        let max_file_size_mb = settings.downloads.max_file_size_mb;

        let outcome = run_download_process(
            &installed.ytdlp_path,
            &js_spec,
            job_dir,
            max_file_size_mb,
            &validated_url,
            self.stall_timeout,
            handle,
            move |prog| {
                if let Ok(mut guard) = inner_ref.lock() {
                    if let Some(job) = guard.active.get_mut(&id) {
                        job.progress = prog;
                    }
                }
                if let Ok(mut th) = throttle.lock() {
                    if th.should_emit(DownloadStatus::Downloading) {
                        let item = rec_snapshot.to_item(prog.percent, prog.speed_bps, prog.eta_s);
                        emitter.emit_progress(&item);
                    }
                }
            },
        )?;

        let downloaded_path = match outcome {
            DownloadProcessOutcome::Cancelled => return Ok(WorkerOutcome::Cancelled),
            DownloadProcessOutcome::Completed { filepath } => filepath,
        };

        if handle.is_cancelled() {
            return Ok(WorkerOutcome::Cancelled);
        }

        // 3. Fase Processing: validar ruta, mover sin sobrescribir, etiquetar e importar.
        self.db.write(|conn| {
            repo_downloads::update_status(conn, id, DownloadStatus::Processing, None, None)
        })?;
        self.emit_record_status(
            id,
            ProgressUpdate {
                percent: Some(100.0),
                speed_bps: None,
                eta_s: None,
            },
        );

        // Valida con canonicalize que el archivo resultante esté estrictamente dentro de `job_dir` y `dest_dir`.
        let canon_in_job = validate_output_in_dest_dir(&downloaded_path, job_dir)?;
        let _ = validate_output_in_dest_dir(&canon_in_job, &dest_dir)?;

        let file_name = canon_in_job
            .file_name()
            .ok_or_else(|| AppError::InvalidInput("Nombre de archivo descargado inválido".into()))?
            .to_os_string();
        let final_path = resolve_unique_dest_path(&dest_dir, &file_name)?;

        fs::rename(&canon_in_job, &final_path).map_err(|e| {
            AppError::Io(format!(
                "No se pudo mover la descarga a '{}': {e}",
                final_path.display()
            ))
        })?;

        let final_canon = validate_output_in_dest_dir(&final_path, &dest_dir)?;

        // Título de respaldo a partir del nombre del archivo si el sondeo no lo obtuvo.
        let effective_title = probed_title.or_else(|| {
            final_canon
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });

        // Etiquetado básico + enlace de origen (y portada si se pudo descargar miniatura segura).
        self.apply_tags_and_cover(
            &final_canon,
            &validated_url,
            effective_title.as_deref(),
            probed_artist.as_deref(),
            probed_thumbnail.as_deref(),
        );

        // Asegurar raíz `dest_dir` en biblioteca e importar con `scanner::reconcile_paths`.
        let track_id = self.import_into_library(&dest_dir, &final_canon, &validated_url, &rec)?;

        // v5: completar álbum, año, género y portada en línea si el usuario lo activó.
        // Un fallo aquí nunca invalida la descarga.
        if let Some(track_id) = track_id {
            let settings = self.db.read(repo_tracks::get_settings).unwrap_or_default();
            if settings.metadata_auto_fetch {
                let _ = tauri::async_runtime::block_on(crate::commands::metadata::autofill_track(
                    Arc::clone(&self.db),
                    self.cache_dir.clone(),
                    &crate::library::metadata_fetch::MetadataEndpoints::default(),
                    track_id,
                    crate::library::metadata_fetch::MetadataApplyOptions {
                        overwrite: false,
                        include_cover: true,
                        write_to_file: true,
                    },
                ));
            }
        }

        let norm_final = normalize_path(&final_canon);
        self.db.write(|conn| {
            repo_downloads::mark_done(conn, id, &norm_final, track_id, effective_title.as_deref())
        })?;
        self.emit_record_status(
            id,
            ProgressUpdate {
                percent: Some(100.0),
                speed_bps: None,
                eta_s: None,
            },
        );

        Ok(WorkerOutcome::Done)
    }

    fn apply_tags_and_cover(
        &self,
        audio_path: &Path,
        source_url: &str,
        title: Option<&str>,
        artist: Option<&str>,
        thumbnail_url: Option<&str>,
    ) {
        let link = TrackLink {
            platform: detect_link_platform(source_url).to_string(),
            url: source_url.to_string(),
        };

        let existing = tags::read_audio_metadata(audio_path).ok();
        let mut patch = TrackPatch::default();
        let mut has_patch = false;

        if existing.as_ref().and_then(|m| m.title.as_ref()).is_none() {
            if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
                patch.title = Some(Some(t.trim().to_string()));
                has_patch = true;
            }
        }
        if existing.as_ref().and_then(|m| m.artist.as_ref()).is_none() {
            if let Some(a) = artist.filter(|s| !s.trim().is_empty()) {
                patch.artist = Some(Some(a.trim().to_string()));
                has_patch = true;
            }
        }

        if has_patch {
            let _ = tags::write_tags_to_file(audio_path, &patch, Some(&[link]));
        } else {
            let _ = tags::write_links_to_file(audio_path, &[link]);
        }

        if let Some(thumb) = thumbnail_url {
            let candidates = hd_thumbnail_candidates(thumb);
            let fetched = candidates
                .iter()
                .find_map(|cand| fetch_safe_thumbnail(cand).ok());
            if let Some(bytes) = fetched {
                // MP4/M4A solo admite JPEG/PNG: convierte WebP u otros formatos a JPEG.
                let cover = normalize_cover_bytes(&bytes).unwrap_or(bytes);
                let _ = tags::write_cover_to_file(audio_path, &cover);
            }
        }
    }

    fn import_into_library(
        &self,
        dest_dir: &Path,
        audio_path: &Path,
        source_url: &str,
        rec: &DownloadRecord,
    ) -> AppResult<Option<i64>> {
        let dest_norm = normalize_path(dest_dir);
        let dest_str = dest_dir.to_string_lossy().to_string();
        let existing_roots = self.db.read(repo_tracks::list_roots)?;
        let root = match existing_roots
            .into_iter()
            .find(|r| normalize_path(Path::new(&r.path)) == dest_norm)
        {
            Some(r) => r,
            None => self
                .db
                .write(|conn| repo_tracks::add_root(conn, &dest_str, RootKind::Local))?,
        };

        let settings = self.db.read(repo_tracks::get_settings).unwrap_or_default();
        let _ = scanner::reconcile_paths(
            &self.db,
            &root,
            &[audio_path.to_path_buf()],
            Some(&self.cache_dir),
            &settings,
        )?;

        let norm_path = normalize_path(audio_path);
        let win_path = norm_path.replace('/', "\\");
        let track_id: Option<i64> = self.db.read(|conn| {
            conn.query_row(
                "SELECT id FROM track WHERE path = ?1 OR path = ?2 OR REPLACE(path, '\\', '/') = ?1 LIMIT 1;",
                rusqlite::params![norm_path, win_path],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| AppError::Db(e.to_string()))
        })?;

        if let Some(tid) = track_id {
            // Garantiza el enlace de origen también en `track_link` incluso si el formato no soporta TXXX:LINKS.
            let link = TrackLink {
                platform: detect_link_platform(source_url).to_string(),
                url: source_url.to_string(),
            };
            let _ = self
                .db
                .write(|conn| repo_tracks::set_track_links(conn, tid, &[link]));

            if let Some(pid) = rec.playlist_id {
                let _ = self
                    .db
                    .write(|conn| repo_playlists::add_tracks_to_playlist(conn, pid, &[tid]));
            }
        }

        Ok(track_id)
    }
}

impl Drop for DownloadManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

enum WorkerOutcome {
    Done,
    Cancelled,
}

/// Limpia archivos parciales (`.part`, `.ytdl`) y la carpeta temporal de trabajo del job.
fn cleanup_job_dir(job_dir: &Path) {
    if !job_dir.exists() {
        return;
    }
    if let Ok(entries) = fs::read_dir(job_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                let _ = fs::remove_file(&p);
            }
        }
    }
    let _ = fs::remove_dir_all(job_dir);
}

/// Detecta la plataforma de un enlace para `TrackLink.platform` (`youtube`, `soundcloud`, `bandcamp`, `other`).
pub fn detect_link_platform(raw_url: &str) -> &'static str {
    let Ok(url) = Url::parse(raw_url) else {
        return "other";
    };
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    if host == "youtu.be" || host == "youtube.com" || host.ends_with(".youtube.com") {
        "youtube"
    } else if host == "soundcloud.com" || host.ends_with(".soundcloud.com") {
        "soundcloud"
    } else if host == "bandcamp.com" || host.ends_with(".bandcamp.com") {
        "bandcamp"
    } else {
        "other"
    }
}

/// Convierte una portada a JPEG si no es ya JPEG/PNG (p. ej. miniaturas WebP de YouTube),
/// porque los contenedores MP4/M4A no admiten WebP. Devuelve `None` si ya es compatible
/// o no se puede decodificar.
pub(crate) fn normalize_cover_bytes(bytes: &[u8]) -> Option<Vec<u8>> {
    match image::guess_format(bytes) {
        Ok(image::ImageFormat::Jpeg) | Ok(image::ImageFormat::Png) => None,
        _ => {
            let img = image::load_from_memory(bytes).ok()?;
            let rgb = image::DynamicImage::ImageRgb8(img.to_rgb8());
            let mut out = std::io::Cursor::new(Vec::new());
            rgb.write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
            Some(out.into_inner())
        }
    }
}

/// Genera variantes en alta resolución de miniaturas de YouTube/Google antes de caer a la original.
fn hd_thumbnail_candidates(raw_url: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if raw_url.contains("googleusercontent.com/") || raw_url.contains("ggpht.com/") {
        if let Some(eq_pos) = raw_url.rfind('=') {
            let suffix = &raw_url[eq_pos..];
            if suffix.contains('w') || suffix.contains('s') {
                out.push(format!("{}=w1000-h1000-l90-rj", &raw_url[..eq_pos]));
            }
        }
    } else if raw_url.contains("ytimg.com/vi/") || raw_url.contains("img.youtube.com/vi/") {
        for low in [
            "/default.jpg",
            "/mqdefault.jpg",
            "/hqdefault.jpg",
            "/sddefault.jpg",
            "/hq720.jpg",
        ] {
            if let Some(pos) = raw_url.find(low) {
                let base = &raw_url[..pos];
                out.push(format!("{base}/maxresdefault.jpg"));
                out.push(format!("{base}/hq720.jpg"));
                out.push(format!("{base}/sddefault.jpg"));
                break;
            }
        }
    }
    if !out.iter().any(|u| u == raw_url) {
        out.push(raw_url.to_string());
    }
    out
}

fn fetch_safe_thumbnail(raw_url: &str) -> AppResult<Vec<u8>> {
    let validated = validate_download_url(raw_url)?;
    let policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Demasiadas redirecciones al descargar miniatura");
        }
        if validate_download_url(attempt.url().as_str()).is_ok() {
            attempt.follow()
        } else {
            attempt.error("Redirección bloqueada para miniatura")
        }
    });

    let client = Client::builder()
        .user_agent(concat!("CX-Player/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .redirect(policy)
        .build()
        .map_err(|e| AppError::Network(e.to_string()))?;

    tauri::async_runtime::block_on(async move {
        let mut resp = client
            .get(&validated)
            .send()
            .await
            .map_err(|e| AppError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(AppError::Network(format!(
                "HTTP {} al descargar miniatura",
                resp.status()
            )));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| AppError::Network(e.to_string()))?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_THUMBNAIL_BYTES {
                return Err(AppError::InvalidInput("Miniatura demasiado grande".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.is_empty() {
            return Err(AppError::InvalidInput("Miniatura vacía".into()));
        }
        Ok(bytes)
    })
}
