//! Motor de sincronización automática e incremental de catálogo remoto (`docs/contracts/ipc.md` §2.9).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, Url};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::db::{repo_tracks, Db};
use crate::error::{AppError, AppResult};
use crate::library::covers::process_cover_image;
use crate::library::scanner::{self, normalize_path};
use crate::state::{
    CatalogCheckResult, CatalogCoverEntry, CatalogCoverKind, CatalogManifest, CatalogSyncPhase,
    CatalogSyncProgressEvent, CatalogTrackEntry, LibraryScanEvent, RootKind, Settings, TrackPatch,
};

/// URL oficial del manifiesto de catálogo remoto de CX Player.
pub const DEFAULT_CATALOG_URL: &str =
    "https://github.com/TheMauCX/CX-Music-Catalog/releases/latest/download/catalog.json";

/// Identificador de formato esperado en `catalog.json`.
pub const CATALOG_FORMAT: &str = "cx-music-catalog";
/// Versión máxima soportada del manifiesto de catálogo.
pub const CATALOG_VERSION: u32 = 1;

const STATE_FILENAME: &str = ".cx-catalog-state.json";
const MUSIC_DIR: &str = "music";
const COVERS_DIR: &str = "covers";

/// Índice local de pistas y portadas ya descargadas y verificadas en `dest_root`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogLocalState {
    pub manifest_id: String,
    pub updated_at: i64,
    #[serde(default)]
    pub tracks: BTreeMap<String, CatalogSyncedItem>,
    #[serde(default)]
    pub covers: BTreeMap<String, String>,
}

/// Registro local de una pista sincronizada.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSyncedItem {
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub lyrics_sha256: Option<String>,
}

/// Valida que una URL sea `https://` (en `#[cfg(test)]` permite también `http://127.0.0.1` o `localhost`).
pub fn validate_remote_url(raw: &str) -> AppResult<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput(
            "La URL del catálogo no puede estar vacía".into(),
        ));
    }

    let url = Url::parse(trimmed)
        .map_err(|e| AppError::InvalidInput(format!("URL inválida '{trimmed}': {e}")))?;

    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::InvalidInput(
            "La URL no puede contener credenciales embebidas".into(),
        ));
    }

    let Some(host) = url.host_str() else {
        return Err(AppError::InvalidInput(
            "La URL no contiene un host válido".into(),
        ));
    };

    if is_allowed_scheme_and_host(url.scheme(), host) {
        Ok(url)
    } else {
        Err(AppError::InvalidInput(format!(
            "Esquema de URL no permitido '{}': se requiere https://",
            url.scheme()
        )))
    }
}

fn is_allowed_scheme_and_host(scheme: &str, host: &str) -> bool {
    if scheme.eq_ignore_ascii_case("https") {
        return true;
    }
    #[cfg(test)]
    if scheme.eq_ignore_ascii_case("http")
        && (host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost") || host == "::1")
    {
        return true;
    }
    let _ = host;
    false
}

/// Valida un identificador seguro (por ejemplo `manifest.id`): un único segmento sin separadores ni traversal.
pub fn validate_safe_id(id: &str) -> AppResult<()> {
    validate_safe_rel_path(id)?;
    if id.contains('/') {
        return Err(AppError::InvalidInput(format!(
            "Identificador de catálogo inválido '{id}': no puede contener '/'"
        )));
    }
    Ok(())
}

/// Valida una ruta relativa segura (`track.key`, `cover.file`), rechazando path traversal,
/// rutas absolutas, barras invertidas, dos puntos, bytes nulos y segmentos `.` o `..`.
pub fn validate_safe_rel_path(rel: &str) -> AppResult<PathBuf> {
    if rel.is_empty() || rel.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "La ruta relativa del catálogo no puede estar vacía".into(),
        ));
    }
    if rel.contains('\0')
        || rel.contains('\\')
        || rel.contains(':')
        || rel.starts_with('/')
        || rel.ends_with('/')
    {
        return Err(AppError::InvalidInput(format!(
            "Ruta relativa insegura en catálogo: '{rel}'"
        )));
    }

    let mut out = PathBuf::new();
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(AppError::InvalidInput(format!(
                "Segmento inválido en ruta de catálogo: '{rel}'"
            )));
        }
        if seg.chars().any(|c| c.is_control()) {
            return Err(AppError::InvalidInput(format!(
                "Caracteres de control no permitidos en ruta de catálogo: '{rel}'"
            )));
        }
        out.push(seg);
    }

    if out.as_os_str().is_empty() {
        return Err(AppError::InvalidInput(format!(
            "Ruta relativa inválida en catálogo: '{rel}'"
        )));
    }
    Ok(out)
}

/// Valida que un digest SHA-256 tenga 64 caracteres hexadecimales y lo devuelve en minúsculas.
pub fn normalize_sha256(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AppError::InvalidInput(format!(
            "SHA-256 inválido en manifiesto: '{raw}'"
        )));
    }
    Ok(trimmed.to_ascii_lowercase())
}

/// Resuelve la URL efectiva del catálogo (`url_override` > `settings.catalog_url` > `DEFAULT_CATALOG_URL`).
pub fn resolve_catalog_url(url_override: Option<&str>, settings: &Settings) -> AppResult<Url> {
    let candidate = url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            settings
                .catalog_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(DEFAULT_CATALOG_URL);
    validate_remote_url(candidate)
}

/// Resuelve la carpeta destino del catálogo (`dest_dir_override` > `settings.catalog_dest_dir` > `<app_data_dir>/catalog/<manifest.id>`).
pub fn resolve_dest_root(
    dest_dir_override: Option<&str>,
    settings: &Settings,
    app_data_dir: &Path,
    manifest_id: &str,
) -> AppResult<PathBuf> {
    validate_safe_id(manifest_id)?;
    let chosen = dest_dir_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            settings
                .catalog_dest_dir
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });

    Ok(match chosen {
        Some(dir) => PathBuf::from(dir),
        None => app_data_dir.join("catalog").join(manifest_id),
    })
}

static INIT_RUSTLS_PROVIDER: std::sync::Once = std::sync::Once::new();

fn build_http_client() -> AppResult<Client> {
    INIT_RUSTLS_PROVIDER.call_once(|| {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
    });

    let policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("Demasiadas redirecciones al descargar el catálogo");
        }
        let next = attempt.url();
        let allowed = next
            .host_str()
            .is_some_and(|h| is_allowed_scheme_and_host(next.scheme(), h));
        if allowed {
            attempt.follow()
        } else {
            attempt.error("Redirección bloqueada: se requiere HTTPS")
        }
    });

    Client::builder()
        .user_agent(concat!("CX-Player/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(300))
        .redirect(policy)
        .build()
        .map_err(|e| AppError::Internal(format!("No se pudo inicializar el cliente HTTP: {e}")))
}

fn validate_manifest(manifest: &CatalogManifest) -> AppResult<()> {
    if manifest.format != CATALOG_FORMAT {
        return Err(AppError::InvalidInput(format!(
            "Formato de catálogo no compatible: '{}'",
            manifest.format
        )));
    }
    if manifest.version == 0 || manifest.version > CATALOG_VERSION {
        return Err(AppError::InvalidInput(format!(
            "Versión de catálogo no compatible: {}",
            manifest.version
        )));
    }
    validate_safe_id(&manifest.id)?;

    for track in &manifest.tracks {
        validate_safe_rel_path(&track.key)?;
        validate_remote_url(&track.url)?;
        normalize_sha256(&track.sha256)?;
        if let Some(ref lrc_url) = track.lyrics_url {
            if !lrc_url.trim().is_empty() {
                validate_remote_url(lrc_url)?;
            }
        }
        if let Some(ref lrc_sha) = track.lyrics_sha256 {
            if !lrc_sha.trim().is_empty() {
                normalize_sha256(lrc_sha)?;
            }
        }
    }

    for cover in &manifest.covers {
        validate_safe_rel_path(&cover.file)?;
        validate_remote_url(&cover.url)?;
        normalize_sha256(&cover.sha256)?;
    }

    Ok(())
}

async fn fetch_manifest(client: &Client, url: &Url) -> AppResult<CatalogManifest> {
    let resp = client
        .get(url.clone())
        .send()
        .await
        .map_err(|e| AppError::Io(format!("Error al conectar con el catálogo ({url}): {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::Io(format!(
            "Error HTTP {} al descargar el manifiesto ({url})",
            resp.status()
        )));
    }

    let manifest: CatalogManifest = resp
        .json()
        .await
        .map_err(|e| AppError::InvalidInput(format!("Manifiesto de catálogo inválido: {e}")))?;

    validate_manifest(&manifest)?;
    Ok(manifest)
}

fn load_local_state(dest_root: &Path) -> CatalogLocalState {
    let state_path = dest_root.join(STATE_FILENAME);
    let Ok(raw) = fs::read_to_string(&state_path) else {
        return CatalogLocalState::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_local_state(dest_root: &Path, state: &CatalogLocalState) -> AppResult<()> {
    fs::create_dir_all(dest_root)?;
    let state_path = dest_root.join(STATE_FILENAME);
    let part_path = PathBuf::from(format!("{}.part", state_path.display()));
    let json = serde_json::to_vec_pretty(state).map_err(|e| {
        AppError::Internal(format!("No se pudo serializar estado de catálogo: {e}"))
    })?;
    if let Err(e) = fs::write(&part_path, json) {
        let _ = fs::remove_file(&part_path);
        return Err(e.into());
    }
    atomic_replace(&part_path, &state_path)
}

pub(crate) fn atomic_replace(part_path: &Path, dest: &Path) -> AppResult<()> {
    if dest.exists() {
        fs::remove_file(dest).map_err(|e| {
            let _ = fs::remove_file(part_path);
            AppError::Io(format!(
                "No se pudo reemplazar archivo {}: {e}",
                dest.display()
            ))
        })?;
    }
    fs::rename(part_path, dest).map_err(|e| {
        let _ = fs::remove_file(part_path);
        AppError::Io(format!(
            "No se pudo mover archivo descargado a {}: {e}",
            dest.display()
        ))
    })?;
    Ok(())
}

pub(crate) fn sha256_file_hex(path: &Path) -> AppResult<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Comprueba si una pista ya está presente y verificada en disco.
fn is_track_up_to_date(
    dest_root: &Path,
    local_state: &CatalogLocalState,
    entry: &CatalogTrackEntry,
) -> AppResult<bool> {
    let rel_path = validate_safe_rel_path(&entry.key)?;
    let audio_path = dest_root.join(MUSIC_DIR).join(rel_path);
    let Ok(meta) = fs::metadata(&audio_path) else {
        return Ok(false);
    };
    if !meta.is_file() {
        return Ok(false);
    }
    if entry.size > 0 && meta.len() != entry.size {
        return Ok(false);
    }

    let expected_sha = normalize_sha256(&entry.sha256)?;
    if let Some(synced) = local_state.tracks.get(&entry.key) {
        if synced.sha256.eq_ignore_ascii_case(&expected_sha)
            && (entry.size == 0 || synced.size == entry.size)
        {
            return Ok(true);
        }
    }

    // Si no hay entrada en índice local pero el archivo ya existe con tamaño compatible,
    // verificamos su SHA-256 real en disco para evitar descargas innecesarias.
    let disk_sha = sha256_file_hex(&audio_path)?;
    Ok(disk_sha == expected_sha)
}

fn compute_pending<'a>(
    manifest: &'a CatalogManifest,
    dest_root: &Path,
    local_state: &CatalogLocalState,
) -> AppResult<Vec<&'a CatalogTrackEntry>> {
    let mut pending = Vec::new();
    for track in &manifest.tracks {
        if !is_track_up_to_date(dest_root, local_state, track)? {
            pending.push(track);
        }
    }
    Ok(pending)
}

fn build_check_result(
    manifest: &CatalogManifest,
    pending: &[&CatalogTrackEntry],
) -> CatalogCheckResult {
    let pending_bytes: u64 = pending.iter().map(|t| t.size).sum();
    let pending_keys: Vec<String> = pending.iter().map(|t| t.key.clone()).collect();
    let new_or_updated_tracks = pending_keys.len();
    CatalogCheckResult {
        manifest_name: manifest.name.clone(),
        updated_at: manifest.updated_at,
        total_tracks: manifest.tracks.len(),
        new_or_updated_tracks,
        pending_bytes,
        pending_keys,
        up_to_date: new_or_updated_tracks == 0,
    }
}

/// Comprueba el catálogo remoto sin mutar SQLite ni escribir audio en disco.
pub async fn check_catalog(
    url_override: Option<&str>,
    settings: &Settings,
    app_data_dir: &Path,
) -> AppResult<CatalogCheckResult> {
    let url = resolve_catalog_url(url_override, settings)?;
    let client = build_http_client()?;
    let manifest = fetch_manifest(&client, &url).await?;
    let dest_root = resolve_dest_root(None, settings, app_data_dir, &manifest.id)?;
    let local_state = load_local_state(&dest_root);
    let pending = compute_pending(&manifest, &dest_root, &local_state)?;
    Ok(build_check_result(&manifest, &pending))
}

/// Descarga un archivo en streaming hacia `<dest>.part`, calcula SHA-256 durante la descarga,
/// verifica el digest si `expected_sha256` está presente y realiza rename atómico.
/// Ante cualquier fallo elimina `.part` y deja intacto cualquier archivo previo.
async fn download_verified_atomic(
    client: &Client,
    raw_url: &str,
    dest: &Path,
    expected_sha256: Option<&str>,
    mut on_chunk: impl FnMut(u64),
) -> AppResult<(String, u64)> {
    let url = validate_remote_url(raw_url)?;
    let expected = expected_sha256.map(normalize_sha256).transpose()?;

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }

    let part_path = PathBuf::from(format!("{}.part", dest.display()));
    let _ = fs::remove_file(&part_path);

    let result: AppResult<(String, u64)> = async {
        let mut resp = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| AppError::Io(format!("Error descargando {url}: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Io(format!(
                "Error HTTP {} al descargar {url}",
                resp.status()
            )));
        }

        let file = File::create(&part_path)?;
        let mut writer = BufWriter::new(file);
        let mut hasher = Sha256::new();
        let mut written: u64 = 0;

        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| AppError::Io(format!("Error leyendo flujo de {url}: {e}")))?
        {
            writer.write_all(&chunk)?;
            hasher.update(&chunk);
            let len = chunk.len() as u64;
            written = written.saturating_add(len);
            on_chunk(len);
        }

        writer.flush()?;
        drop(writer);

        let actual_hex = format!("{:x}", hasher.finalize());
        if let Some(ref exp) = expected {
            if &actual_hex != exp {
                return Err(AppError::InvalidInput(format!(
                    "SHA-256 inválido para {}: esperado {exp}, obtenido {actual_hex}",
                    dest.display()
                )));
            }
        }

        Ok((actual_hex, written))
    }
    .await;

    match result {
        Ok((hex, written)) => {
            atomic_replace(&part_path, dest)?;
            Ok((hex, written))
        }
        Err(err) => {
            let _ = fs::remove_file(&part_path);
            Err(err)
        }
    }
}

fn cover_state_key(cover: &CatalogCoverEntry) -> String {
    let kind = match cover.kind {
        CatalogCoverKind::Album => "album",
        CatalogCoverKind::Artist => "artist",
    };
    format!("{kind}:{}", cover.name)
}

fn apply_manifest_metadata_and_covers(
    db: &Db,
    manifest: &CatalogManifest,
    dest_root: &Path,
    cache_dir: &Path,
    downloaded_covers: &[(CatalogCoverEntry, PathBuf)],
) -> AppResult<()> {
    // 1. Portadas propias de álbumes/artistas descargadas
    for (cover, cover_path) in downloaded_covers {
        if let Ok(bytes) = fs::read(cover_path) {
            if let Ok(processed) = process_cover_image(&bytes, cache_dir) {
                let artwork_id = db.write(|conn| {
                    repo_tracks::upsert_artwork(
                        conn,
                        &processed.hash,
                        &processed.cache_path,
                        processed.dominant_color.as_deref(),
                    )
                })?;
                match cover.kind {
                    CatalogCoverKind::Album => {
                        db.write(|conn| {
                            repo_tracks::set_album_cover(conn, &cover.name, artwork_id)
                        })?;
                    }
                    CatalogCoverKind::Artist => {
                        db.write(|conn| {
                            repo_tracks::set_artist_cover(conn, &cover.name, artwork_id)
                        })?;
                    }
                }
            }
        }
    }

    // 2. Metadatos, enlaces y letras .lrc por cada pista del manifiesto
    db.write(|conn| {
        for entry in &manifest.tracks {
            let rel = validate_safe_rel_path(&entry.key)?;
            let audio_path = dest_root.join(MUSIC_DIR).join(&rel);
            let norm_path = normalize_path(&audio_path);
            let win_path = norm_path.replace('/', "\\");

            let track_id: Option<i64> = conn
                .query_row(
                    "SELECT id FROM track WHERE path = ?1 OR path = ?2 OR REPLACE(path, '\\', '/') = ?1 LIMIT 1;",
                    rusqlite::params![norm_path, win_path],
                    |r| r.get(0),
                )
                .optional()?;

            let Some(id) = track_id else {
                continue;
            };

            if entry.title.is_some() || entry.artist.is_some() || entry.album.is_some() {
                let patch = TrackPatch {
                    title: entry.title.as_ref().map(|v| Some(v.clone())),
                    artist: entry.artist.as_ref().map(|v| Some(v.clone())),
                    album: entry.album.as_ref().map(|v| Some(v.clone())),
                    ..Default::default()
                };
                let _ = repo_tracks::update_track_metadata(conn, id, &patch);
            }

            if !entry.links.is_empty() {
                let _ = repo_tracks::set_track_links(conn, id, &entry.links);
            }

            let lrc_path = audio_path.with_extension("lrc");
            if lrc_path.is_file() {
                if let Ok(lrc_text) = fs::read_to_string(&lrc_path) {
                    if !lrc_text.trim().is_empty() {
                        let _ = repo_tracks::save_track_lyrics(conn, id, Some(&lrc_text), None);
                    }
                }
            }
        }
        Ok(())
    })
}

/// Ejecuta la sincronización incremental del catálogo remoto:
/// 1. Descarga y valida `catalog.json` (`checking`).
/// 2. Descarga solo pistas nuevas o modificadas + sidecars `.lrc` + portadas (`downloading`).
/// 3. Registra `dest_root` en `roots`, escanea la carpeta una vez (`applying`), aplica metadatos/links/letras.
/// 4. Guarda `.cx-catalog-state.json`, emite `done` y devuelve el `CatalogCheckResult` actualizado.
#[allow(clippy::too_many_arguments)]
pub async fn sync_catalog(
    db: Arc<Db>,
    app_data_dir: &Path,
    cache_dir: &Path,
    scan_cancel: Arc<AtomicBool>,
    url_override: Option<&str>,
    dest_dir_override: Option<&str>,
    on_progress: impl Fn(CatalogSyncProgressEvent) + Send + Sync,
    on_scan: impl Fn(LibraryScanEvent) + Send + Sync + 'static,
) -> AppResult<CatalogCheckResult> {
    let result = sync_catalog_inner(
        db,
        app_data_dir,
        cache_dir,
        scan_cancel,
        url_override,
        dest_dir_override,
        &on_progress,
        on_scan,
    )
    .await;

    if let Err(ref err) = result {
        on_progress(CatalogSyncProgressEvent {
            phase: CatalogSyncPhase::Error,
            done_files: 0,
            total_files: 0,
            downloaded_bytes: 0,
            total_bytes: 0,
            current_file: None,
            added_tracks: 0,
            message: Some(err.to_string()),
        });
    }

    result
}

#[allow(clippy::too_many_arguments)]
async fn sync_catalog_inner(
    db: Arc<Db>,
    app_data_dir: &Path,
    cache_dir: &Path,
    scan_cancel: Arc<AtomicBool>,
    url_override: Option<&str>,
    dest_dir_override: Option<&str>,
    on_progress: &(dyn Fn(CatalogSyncProgressEvent) + Send + Sync),
    on_scan: impl Fn(LibraryScanEvent) + Send + Sync + 'static,
) -> AppResult<CatalogCheckResult> {
    let settings = db.read(repo_tracks::get_settings).unwrap_or_default();

    on_progress(CatalogSyncProgressEvent {
        phase: CatalogSyncPhase::Checking,
        done_files: 0,
        total_files: 0,
        downloaded_bytes: 0,
        total_bytes: 0,
        current_file: None,
        added_tracks: 0,
        message: Some("Comprobando catálogo remoto...".into()),
    });

    let url = resolve_catalog_url(url_override, &settings)?;
    let client = build_http_client()?;
    let manifest = fetch_manifest(&client, &url).await?;
    let dest_root = resolve_dest_root(dest_dir_override, &settings, app_data_dir, &manifest.id)?;
    fs::create_dir_all(dest_root.join(MUSIC_DIR))?;

    let mut local_state = load_local_state(&dest_root);
    local_state.manifest_id = manifest.id.clone();

    let pending: Vec<CatalogTrackEntry> = compute_pending(&manifest, &dest_root, &local_state)?
        .into_iter()
        .cloned()
        .collect();

    let total_files = pending.len();
    let total_bytes: u64 = pending.iter().map(|t| t.size).sum();
    let mut done_files = 0usize;
    let mut downloaded_bytes = 0u64;
    let mut added_tracks = 0usize;

    for track in &pending {
        let rel = validate_safe_rel_path(&track.key)?;
        let audio_dest = dest_root.join(MUSIC_DIR).join(&rel);
        let expected_sha = normalize_sha256(&track.sha256)?;

        let label = track.title.clone().unwrap_or_else(|| track.key.clone());
        on_progress(CatalogSyncProgressEvent {
            phase: CatalogSyncPhase::Downloading,
            done_files,
            total_files,
            downloaded_bytes,
            total_bytes,
            current_file: Some(label.clone()),
            added_tracks,
            message: None,
        });

        let mut track_bytes_so_far = 0u64;
        let (_hex, written) = download_verified_atomic(
            &client,
            &track.url,
            &audio_dest,
            Some(&expected_sha),
            |chunk_len| {
                track_bytes_so_far = track_bytes_so_far.saturating_add(chunk_len);
                on_progress(CatalogSyncProgressEvent {
                    phase: CatalogSyncPhase::Downloading,
                    done_files,
                    total_files,
                    downloaded_bytes: downloaded_bytes.saturating_add(track_bytes_so_far),
                    total_bytes,
                    current_file: Some(label.clone()),
                    added_tracks,
                    message: None,
                });
            },
        )
        .await?;

        downloaded_bytes = downloaded_bytes.saturating_add(written);

        // Descarga opcional de letra .lrc homónima
        let mut synced_lrc_sha = None;
        if let Some(ref lrc_url) = track.lyrics_url {
            if !lrc_url.trim().is_empty() {
                let lrc_dest = audio_dest.with_extension("lrc");
                let (lrc_hex, _) = download_verified_atomic(
                    &client,
                    lrc_url,
                    &lrc_dest,
                    track.lyrics_sha256.as_deref(),
                    |_| {},
                )
                .await?;
                synced_lrc_sha = Some(lrc_hex);
            }
        }

        local_state.tracks.insert(
            track.key.clone(),
            CatalogSyncedItem {
                sha256: expected_sha,
                size: if track.size > 0 { track.size } else { written },
                lyrics_sha256: synced_lrc_sha,
            },
        );

        done_files += 1;
        added_tracks += 1;
    }

    // Asegura que pistas ya presentes en disco (p.ej. índice ausente) queden registradas en estado local.
    for track in &manifest.tracks {
        if !local_state.tracks.contains_key(&track.key) {
            if let Ok(sha) = normalize_sha256(&track.sha256) {
                local_state.tracks.insert(
                    track.key.clone(),
                    CatalogSyncedItem {
                        sha256: sha,
                        size: track.size,
                        lyrics_sha256: track.lyrics_sha256.clone(),
                    },
                );
            }
        }
    }

    // Descarga incremental de portadas de álbumes/artistas
    let mut downloaded_covers: Vec<(CatalogCoverEntry, PathBuf)> = Vec::new();
    for cover in &manifest.covers {
        let key = cover_state_key(cover);
        let expected_sha = normalize_sha256(&cover.sha256)?;
        let rel = validate_safe_rel_path(&cover.file)?;
        let cover_dest = dest_root.join(COVERS_DIR).join(rel);
        let already = local_state
            .covers
            .get(&key)
            .is_some_and(|h| h.eq_ignore_ascii_case(&expected_sha))
            && cover_dest.is_file();

        if !already {
            download_verified_atomic(
                &client,
                &cover.url,
                &cover_dest,
                Some(&expected_sha),
                |_| {},
            )
            .await?;
            local_state.covers.insert(key, expected_sha);
            downloaded_covers.push((cover.clone(), cover_dest));
        }
    }

    // Fase applying: registrar raíz, escanear biblioteca una sola vez y aplicar metadatos
    on_progress(CatalogSyncProgressEvent {
        phase: CatalogSyncPhase::Applying,
        done_files,
        total_files,
        downloaded_bytes,
        total_bytes,
        current_file: None,
        added_tracks,
        message: Some("Indexando pistas en la biblioteca...".into()),
    });

    let root_norm = normalize_path(&dest_root);
    let root_path_str = dest_root.to_string_lossy().to_string();
    let existing_roots = db.read(repo_tracks::list_roots)?;
    let root = match existing_roots
        .into_iter()
        .find(|r| normalize_path(Path::new(&r.path)) == root_norm)
    {
        Some(r) => r,
        None => db.write(|conn| repo_tracks::add_root(conn, &root_path_str, RootKind::Local))?,
    };

    let needs_scan = added_tracks > 0 || !downloaded_covers.is_empty() || {
        // Si la raíz no tiene pistas indexadas aún en BD, escaneamos igual.
        let count: i64 = db.read(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM track WHERE root_id = ?1;",
                [root.id],
                |r| r.get(0),
            )
            .map_err(|e| AppError::Db(e.to_string()))
        })?;
        count == 0
    };

    if needs_scan {
        let db_scan = Arc::clone(&db);
        let cache_scan = cache_dir.to_path_buf();
        let cancel_scan = Arc::clone(&scan_cancel);
        tokio::task::spawn_blocking(move || {
            scanner::scan_root(&db_scan, &root, &cache_scan, cancel_scan, on_scan)
        })
        .await
        .map_err(|e| AppError::Internal(format!("Error esperando escaneo de catálogo: {e}")))??;

        let db_meta = Arc::clone(&db);
        let manifest_clone = manifest.clone();
        let dest_clone = dest_root.clone();
        let cache_meta = cache_dir.to_path_buf();
        tokio::task::spawn_blocking(move || {
            apply_manifest_metadata_and_covers(
                &db_meta,
                &manifest_clone,
                &dest_clone,
                &cache_meta,
                &downloaded_covers,
            )
        })
        .await
        .map_err(|e| AppError::Internal(format!("Error aplicando metadatos de catálogo: {e}")))??;
    }

    local_state.updated_at = manifest.updated_at;
    save_local_state(&dest_root, &local_state)?;

    let remaining = compute_pending(&manifest, &dest_root, &local_state)?;
    let check_result = build_check_result(&manifest, &remaining);

    on_progress(CatalogSyncProgressEvent {
        phase: CatalogSyncPhase::Done,
        done_files,
        total_files,
        downloaded_bytes,
        total_bytes,
        current_file: None,
        added_tracks,
        message: Some(format!("{} pistas añadidas o actualizadas", added_tracks)),
    });

    Ok(check_result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader as StdBufReader};
    use std::net::TcpListener;
    use std::sync::{Arc as StdArc, Mutex as StdMutex};

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cx_catalog_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct MockHttpServer {
        base_url: String,
        routes: StdArc<StdMutex<HashMap<String, Vec<u8>>>>,
        stop: StdArc<AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl MockHttpServer {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let routes: StdArc<StdMutex<HashMap<String, Vec<u8>>>> =
                StdArc::new(StdMutex::new(HashMap::new()));
            let stop = StdArc::new(AtomicBool::new(false));

            let routes_srv = StdArc::clone(&routes);
            let stop_srv = StdArc::clone(&stop);

            let handle = std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop_srv.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    let Ok(mut stream) = stream else { break };
                    let mut reader = StdBufReader::new(&stream);
                    let mut request_line = String::new();
                    if reader.read_line(&mut request_line).is_err() {
                        continue;
                    }
                    // Consume headers
                    loop {
                        let mut hdr = String::new();
                        match reader.read_line(&mut hdr) {
                            Ok(0) | Err(_) => break,
                            Ok(_) if hdr == "\r\n" || hdr == "\n" => break,
                            Ok(_) => {}
                        }
                    }

                    let path = request_line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("/")
                        .to_string();

                    let body_opt = routes_srv.lock().unwrap().get(&path).cloned();
                    if let Some(body) = body_opt {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&body);
                    } else {
                        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot Found";
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    let _ = stream.flush();
                }
            });

            Self {
                base_url: format!("http://127.0.0.1:{}", addr.port()),
                routes,
                stop,
                handle: Some(handle),
            }
        }

        fn set_route(&self, path: &str, bytes: Vec<u8>) {
            self.routes.lock().unwrap().insert(path.to_string(), bytes);
        }
    }

    impl Drop for MockHttpServer {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(addr) = self.base_url.strip_prefix("http://") {
                let _ = std::net::TcpStream::connect(addr);
            }
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        format!("{:x}", hasher.finalize())
    }

    #[test]
    fn test_rejects_traversal_and_external_http_urls() {
        for bad in [
            "",
            "   ",
            "../evil.mp3",
            "sub/../evil.mp3",
            "/abs/path.mp3",
            "C:\\Windows\\evil.mp3",
            "C:/evil.mp3",
            "dir\\file.mp3",
            "./file.mp3",
            "a//b.mp3",
            "evil\0.mp3",
        ] {
            assert!(
                validate_safe_rel_path(bad).is_err(),
                "Debe rechazar ruta insegura: {bad:?}"
            );
        }
        assert!(validate_safe_rel_path("Originals/Tema 01.flac").is_ok());

        for bad_id in ["", ".", "..", "a/b", "a\\b", "c:d"] {
            assert!(
                validate_safe_id(bad_id).is_err(),
                "Debe rechazar id inseguro: {bad_id:?}"
            );
        }

        // URL externa sin HTTPS debe fallar siempre
        assert!(validate_remote_url("http://example.com/catalog.json").is_err());
        assert!(validate_remote_url("ftp://example.com/catalog.json").is_err());
        assert!(validate_remote_url("file:///C:/catalog.json").is_err());
        assert!(validate_remote_url("https://user:pass@example.com/catalog.json").is_err());
        assert!(validate_remote_url(
            "https://github.com/TheMauCX/CX-Music-Catalog/releases/latest/download/catalog.json"
        )
        .is_ok());
        // En tests permite loopback http://127.0.0.1
        assert!(validate_remote_url("http://127.0.0.1:8080/catalog.json").is_ok());
    }

    #[test]
    fn test_catalog_check_incremental_sync_and_corrupt_sha_cleanup() {
        let server = MockHttpServer::start();
        let track1_bytes = fs::read(fixtures().join("tagged.flac")).unwrap();
        let track2_bytes = fs::read(fixtures().join("tone.flac")).unwrap();
        let track3_bytes = fs::read(fixtures().join("tone.mp3")).unwrap();
        let lrc_bytes = b"[00:01.00] Hola mundo\n".to_vec();

        server.set_route("/tracks/tagged.flac", track1_bytes.clone());
        server.set_route("/tracks/tone.flac", track2_bytes.clone());
        server.set_route("/tracks/tone.lrc", lrc_bytes.clone());
        server.set_route("/tracks/tone3.mp3", track3_bytes.clone());

        let manifest_v1 = CatalogManifest {
            format: CATALOG_FORMAT.to_string(),
            version: 1,
            id: "test-catalog".to_string(),
            name: "Catálogo de Prueba".to_string(),
            updated_at: 1_700_000_100,
            tracks: vec![
                CatalogTrackEntry {
                    key: "Originals/tagged.flac".to_string(),
                    url: format!("{}/tracks/tagged.flac", server.base_url),
                    sha256: sha256_hex(&track1_bytes),
                    size: track1_bytes.len() as u64,
                    title: Some("Tagged Track".to_string()),
                    artist: Some("MauCX".to_string()),
                    album: Some("CX Originals".to_string()),
                    links: vec![],
                    lyrics_url: None,
                    lyrics_sha256: None,
                },
                CatalogTrackEntry {
                    key: "Originals/tone.flac".to_string(),
                    url: format!("{}/tracks/tone.flac", server.base_url),
                    sha256: sha256_hex(&track2_bytes),
                    size: track2_bytes.len() as u64,
                    title: Some("Tone Track".to_string()),
                    artist: Some("MauCX".to_string()),
                    album: Some("CX Originals".to_string()),
                    links: vec![],
                    lyrics_url: Some(format!("{}/tracks/tone.lrc", server.base_url)),
                    lyrics_sha256: Some(sha256_hex(&lrc_bytes)),
                },
            ],
            covers: vec![],
        };
        server.set_route("/catalog.json", serde_json::to_vec(&manifest_v1).unwrap());

        let app_data = temp_dir("appdata");
        let cache_dir = temp_dir("cache");
        let db = Arc::new(Db::open_in_memory().unwrap());
        let catalog_url = format!("{}/catalog.json", server.base_url);
        let settings = Settings {
            catalog_url: Some(catalog_url.clone()),
            ..Default::default()
        };

        tauri::async_runtime::block_on(async {
            // 1. Primer check detecta 2 pistas pendientes sin mutar BD ni disco
            let check1 = check_catalog(None, &settings, &app_data).await.unwrap();
            assert!(!check1.up_to_date);
            assert_eq!(check1.total_tracks, 2);
            assert_eq!(check1.new_or_updated_tracks, 2);
            assert_eq!(
                check1.pending_bytes,
                (track1_bytes.len() + track2_bytes.len()) as u64
            );
            assert!(db.read(repo_tracks::list_roots).unwrap().is_empty());

            // 2. Sync descarga, verifica SHA-256, indexa en SQLite y guarda .lrc
            let phases = StdArc::new(StdMutex::new(Vec::new()));
            let phases_cb = StdArc::clone(&phases);
            let sync1 = sync_catalog(
                Arc::clone(&db),
                &app_data,
                &cache_dir,
                Arc::new(AtomicBool::new(false)),
                Some(&catalog_url),
                None,
                move |evt| {
                    phases_cb.lock().unwrap().push(evt.phase);
                },
                |_| {},
            )
            .await
            .unwrap();
            assert!(sync1.up_to_date);
            assert_eq!(sync1.new_or_updated_tracks, 0);

            let recorded_phases = phases.lock().unwrap().clone();
            assert!(recorded_phases.contains(&CatalogSyncPhase::Checking));
            assert!(recorded_phases.contains(&CatalogSyncPhase::Downloading));
            assert!(recorded_phases.contains(&CatalogSyncPhase::Applying));
            assert_eq!(recorded_phases.last(), Some(&CatalogSyncPhase::Done));

            let dest_root = app_data.join("catalog").join("test-catalog");
            assert!(dest_root.join("music/Originals/tagged.flac").is_file());
            assert!(dest_root.join("music/Originals/tone.flac").is_file());
            assert!(dest_root.join("music/Originals/tone.lrc").is_file());

            // 3. Segundo check retorna upToDate: true, newOrUpdatedTracks: 0
            let check2 = check_catalog(None, &settings, &app_data).await.unwrap();
            assert!(check2.up_to_date);
            assert_eq!(check2.new_or_updated_tracks, 0);
            assert_eq!(check2.pending_bytes, 0);

            // 4. Agregar 1 pista nueva: solo descarga 1 archivo
            let mut manifest_v2 = manifest_v1.clone();
            manifest_v2.updated_at = 1_700_000_200;
            manifest_v2.tracks.push(CatalogTrackEntry {
                key: "Originals/tone3.mp3".to_string(),
                url: format!("{}/tracks/tone3.mp3", server.base_url),
                sha256: sha256_hex(&track3_bytes),
                size: track3_bytes.len() as u64,
                title: Some("Tone Three".to_string()),
                artist: Some("MauCX".to_string()),
                album: Some("CX Originals".to_string()),
                links: vec![],
                lyrics_url: None,
                lyrics_sha256: None,
            });
            server.set_route("/catalog.json", serde_json::to_vec(&manifest_v2).unwrap());

            let check3 = check_catalog(None, &settings, &app_data).await.unwrap();
            assert!(!check3.up_to_date);
            assert_eq!(check3.new_or_updated_tracks, 1);
            assert_eq!(check3.pending_keys, vec!["Originals/tone3.mp3"]);

            let downloaded_in_sync2 = StdArc::new(StdMutex::new(0usize));
            let dl_cb = StdArc::clone(&downloaded_in_sync2);
            let sync2 = sync_catalog(
                Arc::clone(&db),
                &app_data,
                &cache_dir,
                Arc::new(AtomicBool::new(false)),
                Some(&catalog_url),
                None,
                move |evt| {
                    if evt.phase == CatalogSyncPhase::Done {
                        *dl_cb.lock().unwrap() = evt.added_tracks;
                    }
                },
                |_| {},
            )
            .await
            .unwrap();
            assert!(sync2.up_to_date);
            assert_eq!(*downloaded_in_sync2.lock().unwrap(), 1);

            // 5. SHA-256 corrupto aborta limpiando .part y sin dejar archivo corrupto
            let mut manifest_bad = manifest_v2.clone();
            manifest_bad.tracks.push(CatalogTrackEntry {
                key: "Originals/corrupt.mp3".to_string(),
                url: format!("{}/tracks/tone3.mp3", server.base_url),
                sha256: "0".repeat(64),
                size: track3_bytes.len() as u64,
                title: None,
                artist: None,
                album: None,
                links: vec![],
                lyrics_url: None,
                lyrics_sha256: None,
            });
            server.set_route("/catalog.json", serde_json::to_vec(&manifest_bad).unwrap());

            let err_res = sync_catalog(
                Arc::clone(&db),
                &app_data,
                &cache_dir,
                Arc::new(AtomicBool::new(false)),
                Some(&catalog_url),
                None,
                |_| {},
                |_| {},
            )
            .await;
            assert!(err_res.is_err());
            let corrupt_dest = dest_root.join("music/Originals/corrupt.mp3");
            let corrupt_part = PathBuf::from(format!("{}.part", corrupt_dest.display()));
            assert!(!corrupt_dest.exists(), "No debe quedar archivo corrupto");
            assert!(!corrupt_part.exists(), "Debe limpiarse el .part");
        });

        let _ = fs::remove_dir_all(&app_data);
        let _ = fs::remove_dir_all(&cache_dir);
    }
}
