//! Gestión de herramientas externas para descargas (`yt-dlp` y motor JavaScript intercambiable).
//!
//! - Carpeta de instalación: `%APPDATA%\com.maucx.cxplayer\tools\` (`app_data_dir()/tools/`).
//! - Motor JavaScript por defecto: **QuickJS (`quickjs-ng/quickjs`)**, activo `qjs-windows-x86_64.exe`,
//!   manteniendo `JsRuntimeKind` (`Quickjs | Deno`) intercambiable.
//! - Verificación estricta de SHA-256 antes de mover el binario al destino final; ante cualquier fallo
//!   se elimina el archivo `.part` y no queda ningún ejecutable sin verificar.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::redirect::Policy;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::library::catalog::{atomic_replace, normalize_sha256, sha256_file_hex};
use crate::state::{
    DownloadToolTarget, DownloadToolsPhase, DownloadToolsProgressEvent, DownloadToolsStatus,
    JsRuntimeKind, ToolInfo,
};

/// Motor JavaScript por defecto (decisión aprobada en WP53).
pub const DEFAULT_JS_RUNTIME: JsRuntimeKind = JsRuntimeKind::Quickjs;

/// Días tras los cuales se activa `staleWarning` para recomendar actualizar `yt-dlp`.
pub const STALE_WARNING_DAYS: i64 = 30;
const STALE_WARNING_SECS: i64 = STALE_WARNING_DAYS * 24 * 60 * 60;

/// URL oficial de la última release de `yt-dlp/yt-dlp` en GitHub.
pub const DEFAULT_YTDLP_RELEASE_API: &str =
    "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";

/// URL oficial de la última release de `quickjs-ng/quickjs` en GitHub.
pub const DEFAULT_QUICKJS_RELEASE_API: &str =
    "https://api.github.com/repos/quickjs-ng/quickjs/releases/latest";

const TOOLS_META_FILENAME: &str = "tools.json";
const YTDLP_ASSET_NAME: &str = "yt-dlp.exe";
const YTDLP_SUMS_ASSET_NAME: &str = "SHA2-256SUMS";
const QUICKJS_ASSET_NAME: &str = "qjs-windows-x86_64.exe";

/// Endpoints configurables (en producción apuntan a GitHub Releases; en tests a un servidor local).
#[derive(Debug, Clone)]
pub struct ToolsEndpoints {
    pub ytdlp_release_api: String,
    pub quickjs_release_api: String,
    pub allow_local_http: bool,
}

impl Default for ToolsEndpoints {
    fn default() -> Self {
        Self {
            ytdlp_release_api: DEFAULT_YTDLP_RELEASE_API.to_string(),
            quickjs_release_api: DEFAULT_QUICKJS_RELEASE_API.to_string(),
            allow_local_http: false,
        }
    }
}

/// Metadatos locales persistidos en `<tools_dir>/tools.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsMetadata {
    #[serde(default)]
    pub ytdlp_version: Option<String>,
    #[serde(default)]
    pub ytdlp_installed_at: Option<i64>,
    #[serde(default)]
    pub js_runtime_kind: Option<JsRuntimeKind>,
    #[serde(default)]
    pub js_runtime_version: Option<String>,
    #[serde(default)]
    pub js_runtime_installed_at: Option<i64>,
}

/// Rutas resueltas de las herramientas instaladas listas para ejecutar.
#[derive(Debug, Clone)]
pub struct InstalledTools {
    pub ytdlp_path: PathBuf,
    pub js_runtime_kind: JsRuntimeKind,
    pub js_runtime_path: PathBuf,
}

impl InstalledTools {
    /// Argumento para `--js-runtimes <spec>` de `yt-dlp`.
    pub fn js_runtime_spec(&self) -> String {
        js_runtime_cli_spec(self.js_runtime_kind, &self.js_runtime_path)
    }
}

/// Devuelve el nombre de binario local de `yt-dlp`.
pub const fn ytdlp_binary_name() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

/// Devuelve el nombre de binario local para el motor JS indicado.
pub const fn js_runtime_binary_name(kind: JsRuntimeKind) -> &'static str {
    match kind {
        JsRuntimeKind::Quickjs => {
            if cfg!(windows) {
                "qjs.exe"
            } else {
                "qjs"
            }
        }
        JsRuntimeKind::Deno => {
            if cfg!(windows) {
                "deno.exe"
            } else {
                "deno"
            }
        }
    }
}

/// Construye el valor exacto para `--js-runtimes` (`quickjs:<ruta>` o `deno:<ruta>`).
pub fn js_runtime_cli_spec(kind: JsRuntimeKind, path: &Path) -> String {
    let prefix = match kind {
        JsRuntimeKind::Quickjs => "quickjs",
        JsRuntimeKind::Deno => "deno",
    };
    format!("{prefix}:{}", path.display())
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Lee `tools.json` si existe; en caso contrario devuelve valores por defecto.
pub fn load_tools_metadata(tools_dir: &Path) -> ToolsMetadata {
    let path = tools_dir.join(TOOLS_META_FILENAME);
    let Ok(raw) = fs::read_to_string(&path) else {
        return ToolsMetadata::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// Guarda `tools.json` de forma atómica usando `catalog::atomic_replace`.
pub fn save_tools_metadata(tools_dir: &Path, meta: &ToolsMetadata) -> AppResult<()> {
    fs::create_dir_all(tools_dir)?;
    let dest = tools_dir.join(TOOLS_META_FILENAME);
    let part = PathBuf::from(format!("{}.part", dest.display()));
    let json = serde_json::to_vec_pretty(meta)
        .map_err(|e| AppError::Internal(format!("No se pudo serializar tools.json: {e}")))?;
    if let Err(e) = fs::write(&part, json) {
        let _ = fs::remove_file(&part);
        return Err(e.into());
    }
    atomic_replace(&part, &dest)
}

/// Comprueba el estado actual de instalación en disco sin realizar ninguna petición de red.
pub fn get_tools_status(tools_dir: &Path) -> DownloadToolsStatus {
    let meta = load_tools_metadata(tools_dir);
    let ytdlp_path = tools_dir.join(ytdlp_binary_name());
    let ytdlp_installed = ytdlp_path.is_file();

    let preferred_kind = meta.js_runtime_kind.unwrap_or(DEFAULT_JS_RUNTIME);
    let preferred_js_path = tools_dir.join(js_runtime_binary_name(preferred_kind));
    let (active_kind, js_path, js_installed) = if preferred_js_path.is_file() {
        (Some(preferred_kind), preferred_js_path, true)
    } else {
        let alt_kind = match preferred_kind {
            JsRuntimeKind::Quickjs => JsRuntimeKind::Deno,
            JsRuntimeKind::Deno => JsRuntimeKind::Quickjs,
        };
        let alt_path = tools_dir.join(js_runtime_binary_name(alt_kind));
        if alt_path.is_file() {
            (Some(alt_kind), alt_path, true)
        } else {
            (Some(preferred_kind), preferred_js_path, false)
        }
    };

    let now = now_unix_secs();
    let stale_warning = ytdlp_installed
        && meta
            .ytdlp_installed_at
            .is_some_and(|ts| now.saturating_sub(ts) > STALE_WARNING_SECS);

    DownloadToolsStatus {
        ytdlp: ToolInfo {
            installed: ytdlp_installed,
            version: if ytdlp_installed {
                meta.ytdlp_version
            } else {
                None
            },
            path: if ytdlp_installed {
                Some(ytdlp_path.to_string_lossy().to_string())
            } else {
                None
            },
            installed_at: if ytdlp_installed {
                meta.ytdlp_installed_at
            } else {
                None
            },
        },
        js_runtime: ToolInfo {
            installed: js_installed,
            version: if js_installed {
                meta.js_runtime_version
            } else {
                None
            },
            path: if js_installed {
                Some(js_path.to_string_lossy().to_string())
            } else {
                None
            },
            installed_at: if js_installed {
                meta.js_runtime_installed_at
            } else {
                None
            },
        },
        js_runtime_kind: active_kind,
        update_available: false,
        stale_warning,
    }
}

/// Resuelve las herramientas instaladas o devuelve `AppError::Tool` si falta alguna.
pub fn resolve_installed_tools(tools_dir: &Path) -> AppResult<InstalledTools> {
    let status = get_tools_status(tools_dir);
    let ytdlp_path = status
        .ytdlp
        .path
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            AppError::Tool(
                "yt-dlp no está instalado. Instálalo primero desde Descargas o Ajustes.".into(),
            )
        })?;
    let js_runtime_path = status
        .js_runtime
        .path
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            AppError::Tool(
                "El motor JavaScript no está instalado. Instálalo primero desde Descargas o Ajustes."
                    .into(),
            )
        })?;
    let js_runtime_kind = status.js_runtime_kind.unwrap_or(DEFAULT_JS_RUNTIME);

    Ok(InstalledTools {
        ytdlp_path,
        js_runtime_kind,
        js_runtime_path,
    })
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    digest: Option<String>,
}

static INIT_RUSTLS_PROVIDER: std::sync::Once = std::sync::Once::new();

fn is_allowed_tool_url(url: &Url, allow_local_http: bool) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if url.scheme().eq_ignore_ascii_case("https") {
        return true;
    }
    if allow_local_http
        && url.scheme().eq_ignore_ascii_case("http")
        && (host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost") || host == "::1")
    {
        return true;
    }
    false
}

fn validate_tool_url(raw: &str, allow_local_http: bool) -> AppResult<Url> {
    let url = Url::parse(raw.trim())
        .map_err(|e| AppError::Tool(format!("URL de herramienta inválida '{raw}': {e}")))?;
    if !is_allowed_tool_url(&url, allow_local_http) {
        return Err(AppError::Tool(format!(
            "URL de herramienta no permitida (se requiere HTTPS): '{raw}'"
        )));
    }
    Ok(url)
}

fn build_tools_http_client(allow_local_http: bool) -> AppResult<Client> {
    INIT_RUSTLS_PROVIDER.call_once(|| {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
    });

    let policy = Policy::custom(move |attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("Demasiadas redirecciones al descargar herramientas");
        }
        if is_allowed_tool_url(attempt.url(), allow_local_http) {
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

/// Extrae el SHA-256 (64 hex minúsculas) de un campo `digest` de GitHub Releases (`"sha256:<hex>"`).
pub(crate) fn parse_github_digest(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .unwrap_or(trimmed);
    normalize_sha256(hex).map_err(|e| AppError::Tool(format!("Digest SHA-256 inválido: {e}")))
}

/// Busca el SHA-256 de `asset_name` dentro del archivo `SHA2-256SUMS` de `yt-dlp`.
pub(crate) fn parse_sha256sums_for_asset(content: &str, asset_name: &str) -> AppResult<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(file_raw) = parts.next() else {
            continue;
        };
        let file_clean = file_raw.trim_start_matches('*').trim_start_matches("./");
        if file_clean == asset_name {
            return normalize_sha256(hash).map_err(|e| {
                AppError::Tool(format!(
                    "SHA-256 malformado en SHA2-256SUMS para {asset_name}: {e}"
                ))
            });
        }
    }
    Err(AppError::Tool(format!(
        "No se encontró '{asset_name}' en SHA2-256SUMS"
    )))
}

async fn fetch_release(
    client: &Client,
    api_url: &str,
    allow_local_http: bool,
) -> AppResult<GitHubRelease> {
    let url = validate_tool_url(api_url, allow_local_http)?;
    let resp = client
        .get(url.clone())
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| AppError::Network(format!("Error consultando release ({url}): {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "Error HTTP {} consultando release ({url})",
            resp.status()
        )));
    }

    resp.json::<GitHubRelease>()
        .await
        .map_err(|e| AppError::Tool(format!("Respuesta de release inválida ({url}): {e}")))
}

#[allow(clippy::too_many_arguments)]
async fn download_and_verify_binary<F>(
    client: &Client,
    tool: DownloadToolTarget,
    raw_url: &str,
    dest: &Path,
    expected_sha256: &str,
    expected_size: Option<u64>,
    allow_local_http: bool,
    on_progress: &F,
) -> AppResult<()>
where
    F: Fn(DownloadToolsProgressEvent) + Send + Sync,
{
    let url = validate_tool_url(raw_url, allow_local_http)?;
    let expected = normalize_sha256(expected_sha256)
        .map_err(|e| AppError::Tool(format!("SHA-256 esperado inválido: {e}")))?;

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }

    let part_path = PathBuf::from(format!("{}.part", dest.display()));
    let _ = fs::remove_file(&part_path);

    let download_res: AppResult<u64> = async {
        let mut resp = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| AppError::Network(format!("Error descargando {url}: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Network(format!(
                "Error HTTP {} al descargar {url}",
                resp.status()
            )));
        }

        let total_bytes = resp.content_length().or(expected_size);
        let file = File::create(&part_path)?;
        let mut writer = BufWriter::new(file);
        let mut downloaded_bytes: u64 = 0;

        on_progress(DownloadToolsProgressEvent {
            tool,
            phase: DownloadToolsPhase::Downloading,
            downloaded_bytes: 0,
            total_bytes,
            percent: Some(0),
            message: None,
        });

        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| AppError::Network(format!("Error leyendo flujo de {url}: {e}")))?
        {
            writer.write_all(&chunk)?;
            downloaded_bytes = downloaded_bytes.saturating_add(chunk.len() as u64);
            let percent = total_bytes.filter(|&t| t > 0).map(|t| {
                let pct = (downloaded_bytes.saturating_mul(100)) / t;
                pct.min(100) as u8
            });
            on_progress(DownloadToolsProgressEvent {
                tool,
                phase: DownloadToolsPhase::Downloading,
                downloaded_bytes,
                total_bytes,
                percent,
                message: None,
            });
        }

        writer.flush()?;
        drop(writer);
        Ok(downloaded_bytes)
    }
    .await;

    let downloaded_bytes = match download_res {
        Ok(n) => n,
        Err(err) => {
            let _ = fs::remove_file(&part_path);
            return Err(err);
        }
    };

    on_progress(DownloadToolsProgressEvent {
        tool,
        phase: DownloadToolsPhase::Verifying,
        downloaded_bytes,
        total_bytes: Some(downloaded_bytes),
        percent: Some(100),
        message: Some("Verificando SHA-256...".into()),
    });

    let actual_sha = match sha256_file_hex(&part_path) {
        Ok(h) => h,
        Err(err) => {
            let _ = fs::remove_file(&part_path);
            return Err(AppError::Tool(format!(
                "No se pudo calcular SHA-256 del archivo descargado: {err}"
            )));
        }
    };

    if actual_sha != expected {
        let _ = fs::remove_file(&part_path);
        return Err(AppError::Tool(format!(
            "Verificación SHA-256 fallida para {}: esperado {expected}, obtenido {actual_sha}",
            dest.file_name().and_then(|n| n.to_str()).unwrap_or("tool")
        )));
    }

    atomic_replace(&part_path, dest)?;
    Ok(())
}

/// Instala o actualiza `yt-dlp.exe` y `qjs.exe` en `tools_dir` verificando sus SHA-256.
pub async fn install_or_update_tools<F>(
    tools_dir: &Path,
    endpoints: &ToolsEndpoints,
    on_progress: F,
) -> AppResult<DownloadToolsStatus>
where
    F: Fn(DownloadToolsProgressEvent) + Send + Sync,
{
    fs::create_dir_all(tools_dir)?;
    let client = build_tools_http_client(endpoints.allow_local_http)?;
    let mut meta = load_tools_metadata(tools_dir);

    // 1. Instalar / actualizar yt-dlp.exe
    let ytdlp_result: AppResult<()> = async {
        on_progress(DownloadToolsProgressEvent {
            tool: DownloadToolTarget::Ytdlp,
            phase: DownloadToolsPhase::Checking,
            downloaded_bytes: 0,
            total_bytes: None,
            percent: None,
            message: Some("Comprobando última versión de yt-dlp...".into()),
        });

        let release = fetch_release(
            &client,
            &endpoints.ytdlp_release_api,
            endpoints.allow_local_http,
        )
        .await?;

        let bin_asset = release
            .assets
            .iter()
            .find(|a| a.name == YTDLP_ASSET_NAME)
            .ok_or_else(|| {
                AppError::Tool(format!(
                    "La release {} de yt-dlp no contiene '{YTDLP_ASSET_NAME}'",
                    release.tag_name
                ))
            })?;

        let sums_asset = release
            .assets
            .iter()
            .find(|a| a.name == YTDLP_SUMS_ASSET_NAME)
            .ok_or_else(|| {
                AppError::Tool(format!(
                    "La release {} de yt-dlp no contiene '{YTDLP_SUMS_ASSET_NAME}'",
                    release.tag_name
                ))
            })?;

        let sums_url =
            validate_tool_url(&sums_asset.browser_download_url, endpoints.allow_local_http)?;
        let sums_resp = client
            .get(sums_url.clone())
            .send()
            .await
            .map_err(|e| AppError::Network(format!("Error descargando SHA2-256SUMS: {e}")))?;
        if !sums_resp.status().is_success() {
            return Err(AppError::Network(format!(
                "Error HTTP {} al descargar SHA2-256SUMS",
                sums_resp.status()
            )));
        }
        let sums_text = sums_resp
            .text()
            .await
            .map_err(|e| AppError::Tool(format!("Error leyendo SHA2-256SUMS: {e}")))?;

        let expected_sha = parse_sha256sums_for_asset(&sums_text, YTDLP_ASSET_NAME)?;

        // Doble comprobación opcional contra el campo `digest` del asset de GitHub Releases.
        if let Some(ref digest_raw) = bin_asset.digest {
            let digest_sha = parse_github_digest(digest_raw)?;
            if digest_sha != expected_sha {
                return Err(AppError::Tool(
                    "Inconsistencia entre SHA2-256SUMS y digest de GitHub Releases para yt-dlp.exe"
                        .into(),
                ));
            }
        }

        let dest = tools_dir.join(ytdlp_binary_name());
        download_and_verify_binary(
            &client,
            DownloadToolTarget::Ytdlp,
            &bin_asset.browser_download_url,
            &dest,
            &expected_sha,
            bin_asset.size,
            endpoints.allow_local_http,
            &on_progress,
        )
        .await?;

        meta.ytdlp_version = Some(release.tag_name);
        meta.ytdlp_installed_at = Some(now_unix_secs());
        save_tools_metadata(tools_dir, &meta)?;

        on_progress(DownloadToolsProgressEvent {
            tool: DownloadToolTarget::Ytdlp,
            phase: DownloadToolsPhase::Done,
            downloaded_bytes: bin_asset.size.unwrap_or(0),
            total_bytes: bin_asset.size,
            percent: Some(100),
            message: Some("yt-dlp listo".into()),
        });
        Ok(())
    }
    .await;

    if let Err(err) = ytdlp_result {
        on_progress(DownloadToolsProgressEvent {
            tool: DownloadToolTarget::Ytdlp,
            phase: DownloadToolsPhase::Error,
            downloaded_bytes: 0,
            total_bytes: None,
            percent: None,
            message: Some(err.to_string()),
        });
        return Err(err);
    }

    // 2. Instalar / actualizar QuickJS (qjs.exe)
    let js_result: AppResult<()> = async {
        on_progress(DownloadToolsProgressEvent {
            tool: DownloadToolTarget::JsRuntime,
            phase: DownloadToolsPhase::Checking,
            downloaded_bytes: 0,
            total_bytes: None,
            percent: None,
            message: Some("Comprobando última versión de QuickJS...".into()),
        });

        let release = fetch_release(
            &client,
            &endpoints.quickjs_release_api,
            endpoints.allow_local_http,
        )
        .await?;

        let bin_asset = release
            .assets
            .iter()
            .find(|a| a.name == QUICKJS_ASSET_NAME)
            .ok_or_else(|| {
                AppError::Tool(format!(
                    "La release {} de QuickJS no contiene '{QUICKJS_ASSET_NAME}'",
                    release.tag_name
                ))
            })?;

        let digest_raw = bin_asset.digest.as_deref().ok_or_else(|| {
            AppError::Tool(format!(
                "La release {} de QuickJS no incluye digest SHA-256 para '{QUICKJS_ASSET_NAME}'",
                release.tag_name
            ))
        })?;
        let expected_sha = parse_github_digest(digest_raw)?;

        let dest = tools_dir.join(js_runtime_binary_name(JsRuntimeKind::Quickjs));
        download_and_verify_binary(
            &client,
            DownloadToolTarget::JsRuntime,
            &bin_asset.browser_download_url,
            &dest,
            &expected_sha,
            bin_asset.size,
            endpoints.allow_local_http,
            &on_progress,
        )
        .await?;

        meta.js_runtime_kind = Some(JsRuntimeKind::Quickjs);
        meta.js_runtime_version = Some(release.tag_name);
        meta.js_runtime_installed_at = Some(now_unix_secs());
        save_tools_metadata(tools_dir, &meta)?;

        on_progress(DownloadToolsProgressEvent {
            tool: DownloadToolTarget::JsRuntime,
            phase: DownloadToolsPhase::Done,
            downloaded_bytes: bin_asset.size.unwrap_or(0),
            total_bytes: bin_asset.size,
            percent: Some(100),
            message: Some("QuickJS listo".into()),
        });
        Ok(())
    }
    .await;

    if let Err(err) = js_result {
        on_progress(DownloadToolsProgressEvent {
            tool: DownloadToolTarget::JsRuntime,
            phase: DownloadToolsPhase::Error,
            downloaded_bytes: 0,
            total_bytes: None,
            percent: None,
            message: Some(err.to_string()),
        });
        return Err(err);
    }

    Ok(get_tools_status(tools_dir))
}
