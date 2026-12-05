//! Ejecución segura de procesos `yt-dlp` sin shell, validación de URLs/rutas y Job Object en Windows.

use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::Url;
use serde::Deserialize;

use crate::error::{AppError, AppResult};
use crate::state::{ProbeEntry, ProbeResult};

/// Límite máximo de entradas devueltas por una lista en `download_probe`.
pub const MAX_PLAYLIST_ENTRIES: usize = 200;

/// Prefijo de plantilla de progreso de `yt-dlp`.
pub const PROGRESS_PREFIX: &str = "CXPROG|";
/// Prefijo de plantilla de ruta final de `yt-dlp` (`--print after_move:`).
pub const FILEPATH_PREFIX: &str = "CXFILE|";

/// Timeout por defecto sin progreso ni salida del proceso (120 segundos).
pub const DEFAULT_STALL_TIMEOUT: Duration = Duration::from_secs(120);

/// Timeout por defecto para `download_probe` (60 segundos).
pub const DEFAULT_PROBE_TIMEOUT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------
// Validación estricta de URLs (solo `https://` público, sin `-`, sin privadas)
// ---------------------------------------------------------------------------

fn is_disallowed_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        // CGNAT 100.64.0.0/10
        || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
        // Benchmarking 198.18.0.0/15
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        // Reserved 240.0.0.0/4 y 0.0.0.0/8
        || o[0] == 0
        || o[0] >= 240
}

fn is_disallowed_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_disallowed_ipv4(mapped);
    }
    let segs = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // ULA fc00::/7
        || (segs[0] & 0xfe00) == 0xfc00
        // Link-local fe80::/10
        || (segs[0] & 0xffc0) == 0xfe80
}

fn is_disallowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_disallowed_ipv4(v4),
        IpAddr::V6(v6) => is_disallowed_ipv6(v6),
    }
}

fn is_disallowed_domain(host: &str) -> bool {
    let clean = host.trim_end_matches('.').to_ascii_lowercase();
    if clean.is_empty()
        || clean == "localhost"
        || clean.ends_with(".localhost")
        || clean.ends_with(".local")
        || clean.ends_with(".internal")
    {
        return true;
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        return is_disallowed_ip(ip);
    }
    false
}

/// Valida que una URL de descarga o miniatura sea `https://` público.
///
/// Rechaza:
/// - cadenas vacías o con caracteres de control/espacios internos;
/// - URLs que empiecen por `-` (prevención de inyección de opciones);
/// - cualquier esquema distinto de `https://` (`http://`, `file://`, `ftp://`, etc.);
/// - credenciales embebidas (`user:pass@`);
/// - `localhost`, `*.localhost`, `*.local`, `*.internal`;
/// - direcciones IP privadas, loopback, link-local, CGNAT, ULA, `0.0.0.0`, `::`.
pub fn validate_download_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput("La URL no puede estar vacía".into()));
    }
    if trimmed.starts_with('-') {
        return Err(AppError::InvalidInput(
            "La URL no puede empezar por '-'".into(),
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_ascii_whitespace())
    {
        return Err(AppError::InvalidInput(
            "La URL contiene espacios o caracteres de control no permitidos".into(),
        ));
    }

    let url = Url::parse(trimmed)
        .map_err(|e| AppError::InvalidInput(format!("URL inválida '{trimmed}': {e}")))?;

    if !url.scheme().eq_ignore_ascii_case("https") {
        return Err(AppError::InvalidInput(format!(
            "Solo se permiten URLs https:// (recibido '{}')",
            url.scheme()
        )));
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::InvalidInput(
            "La URL no puede contener credenciales embebidas".into(),
        ));
    }

    let Some(raw_host) = url.host_str() else {
        return Err(AppError::InvalidInput(
            "La URL no contiene un host válido".into(),
        ));
    };

    let host_unbracketed = raw_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw_host);

    if let Ok(ip) = host_unbracketed.parse::<IpAddr>() {
        if is_disallowed_ip(ip) {
            return Err(AppError::InvalidInput(format!(
                "Dirección IP local o privada no permitida: '{ip}'"
            )));
        }
    } else if is_disallowed_domain(host_unbracketed) {
        return Err(AppError::InvalidInput(format!(
            "Host local o privado no permitido: '{host_unbracketed}'"
        )));
    }

    Ok(url.as_str().to_string())
}

// ---------------------------------------------------------------------------
// Construcción de argumentos de yt-dlp (verificados con yt-dlp 2026.11.23)
// ---------------------------------------------------------------------------

/// Construye los argumentos para el sondeo previo (`download_probe`).
/// Incluye `--` inmediatamente antes de la URL.
pub fn build_probe_args(js_runtime_spec: &str, validated_url: &str) -> Vec<String> {
    vec![
        "--ignore-config".into(),
        "--no-plugin-dirs".into(),
        "--no-exec".into(),
        "--js-runtimes".into(),
        js_runtime_spec.into(),
        "--flat-playlist".into(),
        "--dump-single-json".into(),
        "--playlist-items".into(),
        format!("1:{}", MAX_PLAYLIST_ENTRIES + 1),
        "--".into(),
        validated_url.into(),
    ]
}

/// Construye los argumentos para una descarga individual (`bestaudio[ext=m4a]`).
/// Incluye `--` inmediatamente antes de la URL.
pub fn build_download_args(
    js_runtime_spec: &str,
    dest_dir: &Path,
    max_file_size_mb: u32,
    validated_url: &str,
) -> Vec<String> {
    let mut args = vec![
        "--ignore-config".into(),
        "--no-plugin-dirs".into(),
        "--no-exec".into(),
        "--js-runtimes".into(),
        js_runtime_spec.into(),
        "-f".into(),
        "bestaudio[ext=m4a]".into(),
        "--no-playlist".into(),
        "--windows-filenames".into(),
        "--no-overwrites".into(),
        "--no-continue".into(),
        "--newline".into(),
        "--progress-template".into(),
        "download:CXPROG|%(progress._percent_str)s|%(progress.speed)s|%(progress.eta)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s".into(),
        "--print".into(),
        "after_move:CXFILE|%(filepath)s".into(),
        "-P".into(),
        dest_dir.to_string_lossy().to_string(),
        "-o".into(),
        "%(title).120B [%(id)s].%(ext)s".into(),
    ];
    if max_file_size_mb > 0 {
        args.push("--max-filesize".into());
        args.push(format!("{max_file_size_mb}M"));
    }
    args.push("--".into());
    args.push(validated_url.into());
    args
}

// ---------------------------------------------------------------------------
// Validación de ruta de salida y resolución de nombre único (sin sobrescribir)
// ---------------------------------------------------------------------------

/// Comprueba con `canonicalize` que `file_path` existe como archivo regular y está estrictamente
/// dentro de `allowed_dir`.
pub fn validate_output_in_dest_dir(file_path: &Path, allowed_dir: &Path) -> AppResult<PathBuf> {
    let canon_dir = std::fs::canonicalize(allowed_dir).map_err(|e| {
        AppError::Io(format!(
            "No se pudo resolver la carpeta de destino '{}': {e}",
            allowed_dir.display()
        ))
    })?;
    let canon_file = std::fs::canonicalize(file_path).map_err(|e| {
        AppError::Io(format!(
            "El archivo descargado no existe o no es accesible '{}': {e}",
            file_path.display()
        ))
    })?;

    if !canon_file.starts_with(&canon_dir) {
        return Err(AppError::InvalidInput(format!(
            "Ruta de salida fuera de la carpeta de destino permitida: '{}'",
            file_path.display()
        )));
    }
    if !canon_file.is_file() {
        return Err(AppError::InvalidInput(format!(
            "La salida de yt-dlp no es un archivo regular: '{}'",
            file_path.display()
        )));
    }

    Ok(canon_file)
}

/// Resuelve una ruta única dentro de `dest_dir` para `file_name` sin sobrescribir jamás
/// ningún archivo existente (`nombre.m4a` -> `nombre (2).m4a` -> `nombre (3).m4a`...).
pub fn resolve_unique_dest_path(dest_dir: &Path, file_name: &OsStr) -> AppResult<PathBuf> {
    let name_path = Path::new(file_name);
    let clean_name = name_path
        .file_name()
        .ok_or_else(|| AppError::InvalidInput("Nombre de archivo de descarga inválido".into()))?;

    let direct = dest_dir.join(clean_name);
    if !direct.exists() {
        return Ok(direct);
    }

    let stem = Path::new(clean_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("audio");
    let ext = Path::new(clean_name).extension().and_then(|s| s.to_str());

    for idx in 2..=10_000u32 {
        let candidate_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({idx}).{e}"),
            _ => format!("{stem} ({idx})"),
        };
        let candidate = dest_dir.join(candidate_name);
        if !candidate.exists() {
            return Ok(candidate);
        }
    }

    Err(AppError::Io(
        "No se pudo encontrar un nombre de archivo libre en la carpeta de destino".into(),
    ))
}

// ---------------------------------------------------------------------------
// Parsers de progreso y de sondeo JSON (datos no fiables)
// ---------------------------------------------------------------------------

/// Progreso parseado de una línea `CXPROG|...`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ProgressUpdate {
    pub percent: Option<f32>,
    pub speed_bps: Option<u64>,
    pub eta_s: Option<u64>,
}

fn parse_optional_f64(raw: &str) -> Option<f64> {
    let trimmed = raw.trim().trim_end_matches('%').trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("na")
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("unknown")
    {
        return None;
    }
    trimmed.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Parsea una línea de progreso `CXPROG|<percent>|<speed>|<eta>|<downloaded>|<total>`.
pub fn parse_progress_line(line: &str) -> Option<ProgressUpdate> {
    let rest = line.trim().strip_prefix(PROGRESS_PREFIX)?;
    let parts: Vec<&str> = rest.split('|').collect();
    if parts.len() < 3 {
        return None;
    }

    let mut percent = parse_optional_f64(parts[0]).map(|v| v.clamp(0.0, 100.0) as f32);
    let speed_bps = parse_optional_f64(parts[1])
        .filter(|&v| v >= 0.0)
        .map(|v| v as u64);
    let eta_s = parse_optional_f64(parts[2])
        .filter(|&v| v >= 0.0)
        .map(|v| v as u64);

    if percent.is_none() && parts.len() >= 5 {
        if let (Some(dl), Some(total)) =
            (parse_optional_f64(parts[3]), parse_optional_f64(parts[4]))
        {
            if total > 0.0 && dl >= 0.0 {
                percent = Some(((dl / total) * 100.0).clamp(0.0, 100.0) as f32);
            }
        }
    }

    Some(ProgressUpdate {
        percent,
        speed_bps,
        eta_s,
    })
}

/// Parsea una línea `CXFILE|<filepath>`.
pub fn parse_filepath_line(line: &str) -> Option<PathBuf> {
    let rest = line.trim().strip_prefix(FILEPATH_PREFIX)?;
    let trimmed = rest.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    Some(PathBuf::from(trimmed))
}

fn sanitize_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

fn sanitize_opt_text(raw: Option<String>) -> Option<String> {
    raw.map(|s| sanitize_text(&s)).filter(|s| !s.is_empty())
}

#[derive(Debug, Deserialize)]
struct RawProbeJson {
    #[serde(rename = "_type")]
    kind: Option<String>,
    title: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    artist: Option<String>,
    duration: Option<f64>,
    thumbnail: Option<String>,
    webpage_url: Option<String>,
    url: Option<String>,
    id: Option<String>,
    ie_key: Option<String>,
    #[serde(default)]
    entries: Option<Vec<Option<RawProbeEntry>>>,
}

#[derive(Debug, Deserialize)]
struct RawProbeEntry {
    title: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    artist: Option<String>,
    duration: Option<f64>,
    thumbnail: Option<String>,
    #[serde(default)]
    thumbnails: Vec<RawThumbnail>,
    webpage_url: Option<String>,
    url: Option<String>,
    id: Option<String>,
    ie_key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawThumbnail {
    url: Option<String>,
}

fn duration_secs_to_ms(secs: Option<f64>) -> Option<i64> {
    secs.filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| (v * 1000.0).round() as i64)
}

fn safe_thumbnail_url(raw: Option<String>) -> Option<String> {
    raw.and_then(|u| validate_download_url(&u).ok())
}

fn resolve_entry_url(
    url: Option<String>,
    webpage_url: Option<String>,
    id: Option<String>,
    ie_key: Option<String>,
    fallback_url: Option<&str>,
) -> Option<String> {
    for raw in [webpage_url, url].into_iter().flatten() {
        if let Ok(valid) = validate_download_url(&raw) {
            return Some(valid);
        }
    }
    if let Some(vid) = id.filter(|s| !s.trim().is_empty()) {
        if ie_key
            .as_deref()
            .is_some_and(|k| k.eq_ignore_ascii_case("youtube"))
        {
            let yt = format!("https://www.youtube.com/watch?v={}", vid.trim());
            if let Ok(valid) = validate_download_url(&yt) {
                return Some(valid);
            }
        }
    }
    fallback_url.and_then(|u| validate_download_url(u).ok())
}

/// Parsea el JSON de `--dump-single-json` de `yt-dlp` a `ProbeResult`,
/// truncando listas a `MAX_PLAYLIST_ENTRIES` (200) y saneando todos los campos.
pub fn parse_probe_json(json_str: &str, original_url: &str) -> AppResult<ProbeResult> {
    let raw: RawProbeJson = serde_json::from_str(json_str)
        .map_err(|e| AppError::Tool(format!("JSON de sondeo inválido de yt-dlp: {e}")))?;

    let is_playlist = raw
        .kind
        .as_deref()
        .is_some_and(|k| k.eq_ignore_ascii_case("playlist"))
        || raw.entries.is_some();

    if is_playlist {
        let raw_entries = raw.entries.unwrap_or_default();
        let mut entries = Vec::new();
        let mut truncated = false;

        for item in raw_entries.into_iter().flatten() {
            if entries.len() >= MAX_PLAYLIST_ENTRIES {
                truncated = true;
                break;
            }
            let Some(entry_url) =
                resolve_entry_url(item.url, item.webpage_url, item.id, item.ie_key, None)
            else {
                continue;
            };
            let title =
                sanitize_opt_text(item.title).unwrap_or_else(|| "Pista sin título".to_string());
            let uploader = sanitize_opt_text(item.artist.or(item.uploader).or(item.channel));
            let thumb_candidate = item
                .thumbnail
                .or_else(|| item.thumbnails.into_iter().rev().find_map(|t| t.url));
            entries.push(ProbeEntry {
                url: entry_url,
                title,
                uploader,
                duration_ms: duration_secs_to_ms(item.duration),
                thumbnail_url: safe_thumbnail_url(thumb_candidate),
            });
        }

        let title = sanitize_opt_text(raw.title).unwrap_or_else(|| "Lista sin título".to_string());
        return Ok(ProbeResult {
            is_playlist: true,
            title,
            entries,
            truncated,
        });
    }

    let entry_url = resolve_entry_url(
        raw.url,
        raw.webpage_url,
        raw.id,
        raw.ie_key,
        Some(original_url),
    )
    .ok_or_else(|| AppError::Tool("El sondeo no devolvió una URL https:// válida".into()))?;
    let title = sanitize_opt_text(raw.title).unwrap_or_else(|| "Pista sin título".to_string());
    let uploader = sanitize_opt_text(raw.artist.or(raw.uploader).or(raw.channel));

    Ok(ProbeResult {
        is_playlist: false,
        title: title.clone(),
        entries: vec![ProbeEntry {
            url: entry_url,
            title,
            uploader,
            duration_ms: duration_secs_to_ms(raw.duration),
            thumbnail_url: safe_thumbnail_url(raw.thumbnail),
        }],
        truncated: false,
    })
}

// ---------------------------------------------------------------------------
// Job Object en Windows (mata el árbol completo de procesos al cancelar/cerrar)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win_job {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::ptr::{null, null_mut};

    use crate::error::{AppError, AppResult};

    pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(lp_job_attributes: *mut c_void, lp_name: *const u16) -> Handle;
        fn SetInformationJobObject(
            h_job: Handle,
            job_object_information_class: u32,
            lp_job_object_information: *const c_void,
            cb_job_object_information_length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: Handle, h_process: Handle) -> i32;
        fn TerminateJobObject(h_job: Handle, u_exit_code: u32) -> i32;
        fn CloseHandle(h_object: Handle) -> i32;
    }

    /// Envoltorio RAII para un Job Object de Windows con `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
    pub struct ProcessJob {
        handle: Handle,
    }

    // Los handles de Job Object de kernel32 son seguros de enviar/usar entre hilos con sincronización.
    unsafe impl Send for ProcessJob {}
    unsafe impl Sync for ProcessJob {}

    impl ProcessJob {
        pub fn new() -> AppResult<Self> {
            let handle = unsafe { CreateJobObjectW(null_mut(), null()) };
            if handle.is_null() {
                return Err(AppError::Internal(format!(
                    "CreateJobObjectW falló: {}",
                    std::io::Error::last_os_error()
                )));
            }

            let mut info = JobObjectExtendedLimitInformation::default();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

            let ok = unsafe {
                SetInformationJobObject(
                    handle,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    (&info as *const JobObjectExtendedLimitInformation).cast::<c_void>(),
                    size_of::<JobObjectExtendedLimitInformation>() as u32,
                )
            };
            if ok == 0 {
                let err = std::io::Error::last_os_error();
                unsafe {
                    CloseHandle(handle);
                }
                return Err(AppError::Internal(format!(
                    "SetInformationJobObject falló: {err}"
                )));
            }

            Ok(Self { handle })
        }

        pub fn assign_child(&self, child: &Child) -> AppResult<()> {
            let process_handle = child.as_raw_handle();
            let ok = unsafe { AssignProcessToJobObject(self.handle, process_handle) };
            if ok == 0 {
                return Err(AppError::Internal(format!(
                    "AssignProcessToJobObject falló: {}",
                    std::io::Error::last_os_error()
                )));
            }
            Ok(())
        }

        pub fn terminate(&self) {
            unsafe {
                let _ = TerminateJobObject(self.handle, 1);
            }
        }
    }

    impl Drop for ProcessJob {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                unsafe {
                    CloseHandle(self.handle);
                }
                self.handle = null_mut();
            }
        }
    }
}

/// Controlador compartible de un proceso en ejecución para cancelación o cierre de la app.
#[derive(Default)]
pub struct ActiveProcessHandle {
    cancelled: AtomicBool,
    #[cfg(windows)]
    job: Mutex<Option<win_job::ProcessJob>>,
    #[cfg(not(windows))]
    pid: Mutex<Option<u32>>,
}

impl ActiveProcessHandle {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    fn attach_child(&self, child: &Child) -> AppResult<()> {
        #[cfg(windows)]
        {
            let job = win_job::ProcessJob::new()?;
            job.assign_child(child)?;
            if self.is_cancelled() {
                job.terminate();
            }
            if let Ok(mut guard) = self.job.lock() {
                *guard = Some(job);
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            if let Ok(mut guard) = self.pid.lock() {
                *guard = Some(child.id());
            }
            Ok(())
        }
    }

    /// Marca como cancelado y mata inmediatamente todo el árbol de procesos asociado.
    pub fn terminate(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        #[cfg(windows)]
        {
            if let Ok(guard) = self.job.lock() {
                if let Some(ref job) = *guard {
                    job.terminate();
                }
            }
        }
        #[cfg(not(windows))]
        {
            if let Ok(guard) = self.pid.lock() {
                if let Some(pid) = *guard {
                    let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
                }
            }
        }
    }

    fn clear(&self) {
        #[cfg(windows)]
        {
            if let Ok(mut guard) = self.job.lock() {
                *guard = None;
            }
        }
        #[cfg(not(windows))]
        {
            if let Ok(mut guard) = self.pid.lock() {
                *guard = None;
            }
        }
    }
}

/// Crea un `Command` sin shell (y con `CREATE_NO_WINDOW` en Windows).
fn build_no_shell_command(executable: &Path, args: &[String]) -> Command {
    let mut cmd = Command::new(executable);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Fuerza UTF-8 en la salida de yt-dlp para que títulos con comillas/acentos/CJK
        // no se corrompan al imprimir la ruta final (`CXFILE|`).
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(win_job::CREATE_NO_WINDOW);
    }
    cmd
}

/// Ejecuta `yt-dlp` en modo sondeo (`--dump-single-json`) con timeout y Job Object.
pub fn run_probe_process(
    ytdlp_path: &Path,
    js_runtime_spec: &str,
    url: &str,
    timeout: Duration,
) -> AppResult<ProbeResult> {
    let validated_url = validate_download_url(url)?;
    let args = build_probe_args(js_runtime_spec, &validated_url);

    let mut child = build_no_shell_command(ytdlp_path, &args)
        .spawn()
        .map_err(|e| AppError::Tool(format!("No se pudo lanzar yt-dlp para sondeo: {e}")))?;

    let handle = ActiveProcessHandle::new();
    if let Err(err) = handle.attach_child(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err);
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::Tool("No se pudo capturar stdout de yt-dlp".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::Tool("No se pudo capturar stderr de yt-dlp".into()))?;

    let stdout_thread = std::thread::spawn(move || {
        let mut out = String::new();
        let mut reader = BufReader::new(stdout);
        let _ = std::io::Read::read_to_string(&mut reader, &mut out);
        out
    });
    let stderr_thread = std::thread::spawn(move || {
        let mut out = String::new();
        let mut reader = BufReader::new(stderr);
        let _ = std::io::Read::read_to_string(&mut reader, &mut out);
        out
    });

    let started = Instant::now();
    let timed_out = Arc::new(AtomicBool::new(false));
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    timed_out.store(true, Ordering::SeqCst);
                    handle.terminate();
                    let _ = child.kill();
                    let st = child.wait().map_err(|e| {
                        AppError::Tool(format!("Error esperando cierre de yt-dlp: {e}"))
                    })?;
                    break st;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                handle.terminate();
                return Err(AppError::Tool(format!(
                    "Error esperando proceso de sondeo yt-dlp: {e}"
                )));
            }
        }
    };

    handle.clear();
    let stdout_text = stdout_thread.join().unwrap_or_default();
    let stderr_text = stderr_thread.join().unwrap_or_default();

    if timed_out.load(Ordering::SeqCst) {
        return Err(AppError::Tool(
            "Tiempo de espera agotado durante el sondeo con yt-dlp".into(),
        ));
    }

    if !status.success() {
        let detail = sanitize_text(&stderr_text);
        let msg = if detail.is_empty() {
            format!("yt-dlp terminó con código {:?}", status.code())
        } else {
            detail
        };
        return Err(AppError::Tool(format!("Error al sondear URL: {msg}")));
    }

    parse_probe_json(&stdout_text, &validated_url)
}

/// Resultado de la ejecución de un proceso de descarga.
#[derive(Debug)]
pub enum DownloadProcessOutcome {
    Completed { filepath: PathBuf },
    Cancelled,
}

/// Ejecuta `yt-dlp` para descargar una URL en `job_dir`, reportando progreso por `on_progress`
/// y vigilando tanto la cancelación (vía `handle`) como el timeout sin progreso (`stall_timeout`).
#[allow(clippy::too_many_arguments)]
pub fn run_download_process<F>(
    ytdlp_path: &Path,
    js_runtime_spec: &str,
    job_dir: &Path,
    max_file_size_mb: u32,
    url: &str,
    stall_timeout: Duration,
    handle: &Arc<ActiveProcessHandle>,
    on_progress: F,
) -> AppResult<DownloadProcessOutcome>
where
    F: Fn(ProgressUpdate) + Send + Sync + 'static,
{
    let validated_url = validate_download_url(url)?;
    if handle.is_cancelled() {
        return Ok(DownloadProcessOutcome::Cancelled);
    }

    let args = build_download_args(js_runtime_spec, job_dir, max_file_size_mb, &validated_url);
    let mut child = build_no_shell_command(ytdlp_path, &args)
        .spawn()
        .map_err(|e| AppError::Tool(format!("No se pudo lanzar yt-dlp: {e}")))?;

    if let Err(err) = handle.attach_child(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err);
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::Tool("No se pudo capturar stdout de yt-dlp".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::Tool("No se pudo capturar stderr de yt-dlp".into()))?;

    let last_activity = Arc::new(Mutex::new(Instant::now()));
    let printed_path: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
    let stderr_tail: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

    let activity_out = Arc::clone(&last_activity);
    let path_out = Arc::clone(&printed_path);
    let stdout_thread = std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(mut guard) = activity_out.lock() {
                *guard = Instant::now();
            }
            if let Some(prog) = parse_progress_line(&line) {
                on_progress(prog);
            } else if let Some(path) = parse_filepath_line(&line) {
                if let Ok(mut guard) = path_out.lock() {
                    *guard = Some(path);
                }
            }
        }
    });

    let activity_err = Arc::clone(&last_activity);
    let tail_err = Arc::clone(&stderr_tail);
    let stderr_thread = std::thread::spawn(move || {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(mut guard) = activity_err.lock() {
                *guard = Instant::now();
            }
            let clean = sanitize_text(&line);
            if !clean.is_empty() {
                if let Ok(mut guard) = tail_err.lock() {
                    if guard.len() >= 10 {
                        guard.remove(0);
                    }
                    guard.push(clean);
                }
            }
        }
    });

    let mut stalled = false;
    let status = loop {
        if handle.is_cancelled() {
            handle.terminate();
            let _ = child.kill();
            let st = child.wait().map_err(|e| {
                AppError::Tool(format!("Error esperando cancelación de yt-dlp: {e}"))
            })?;
            break st;
        }

        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                let elapsed = last_activity
                    .lock()
                    .map(|t| t.elapsed())
                    .unwrap_or(Duration::ZERO);
                if elapsed >= stall_timeout {
                    stalled = true;
                    handle.terminate();
                    let _ = child.kill();
                    let st = child.wait().map_err(|e| {
                        AppError::Tool(format!("Error esperando cierre por timeout: {e}"))
                    })?;
                    break st;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                handle.terminate();
                return Err(AppError::Tool(format!(
                    "Error esperando proceso de descarga yt-dlp: {e}"
                )));
            }
        }
    };

    handle.clear();
    let _ = stdout_thread.join();
    let _ = stderr_thread.join();

    if handle.is_cancelled() {
        return Ok(DownloadProcessOutcome::Cancelled);
    }

    if stalled {
        return Err(AppError::Tool(
            "Descarga cancelada por tiempo máximo sin progreso agotado".into(),
        ));
    }

    if !status.success() {
        let tail = stderr_tail
            .lock()
            .map(|v| v.join(" | "))
            .unwrap_or_default();
        let msg = if tail.is_empty() {
            format!("yt-dlp falló con código {:?}", status.code())
        } else {
            tail
        };
        return Err(AppError::Tool(msg));
    }

    let printed = printed_path.lock().ok().and_then(|g| g.clone());

    // Si la ruta impresa no existe (p. ej. yt-dlp sanitizó distinto el nombre en disco que el
    // texto impreso), se recurre al único archivo de audio completo dentro de `job_dir`.
    let filepath = match printed {
        Some(p) if p.is_file() => p,
        other => find_single_audio_file(job_dir).or(other).ok_or_else(|| {
            AppError::Tool("yt-dlp terminó sin informar la ruta del archivo descargado".into())
        })?,
    };

    Ok(DownloadProcessOutcome::Completed { filepath })
}

/// Devuelve el único archivo de audio completo (sin `.part`/`.ytdl`/`.json`/imágenes) de `dir`.
fn find_single_audio_file(dir: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            matches!(
                ext.as_str(),
                "m4a" | "mp3" | "opus" | "ogg" | "flac" | "wav" | "aac" | "webm"
            )
        })
        .collect();
    if found.len() == 1 {
        found.pop()
    } else {
        None
    }
}
