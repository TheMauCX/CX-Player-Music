//! Tests exhaustivos del motor de descargas (WP53) sin red externa ni `yt-dlp` real.
//!
//! Usa un servidor HTTP local (`127.0.0.1`) para instalación/verificación SHA-256 de herramientas
//! y un ejecutable nativo mock compilado en tiempo de test (sin shell) para probar sondeo,
//! descarga, colisiones, path traversal, cancelación con Job Object e importación en SQLite.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::db::{repo_playlists, repo_tracks, Db};
use crate::downloads::process::{
    build_download_args, build_probe_args, parse_probe_json, parse_progress_line,
    resolve_unique_dest_path, validate_download_url, MAX_PLAYLIST_ENTRIES,
};
use crate::downloads::tools::{
    get_tools_status, install_or_update_tools, js_runtime_binary_name, save_tools_metadata,
    ytdlp_binary_name, ToolsEndpoints, ToolsMetadata, STALE_WARNING_DAYS,
};
use crate::downloads::{DownloadEventEmitter, DownloadManager};
use crate::error::ErrorCode;
use crate::library::tags;
use crate::state::{
    DownloadItem, DownloadRequest, DownloadStatus, DownloadToolTarget, DownloadToolsPhase,
    DownloadToolsProgressEvent, JsRuntimeKind, Settings,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("cx_wp53_{prefix}_{pid}_{seq}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

#[derive(Default)]
struct RecordingEmitter {
    progress: Mutex<Vec<DownloadItem>>,
    tools: Mutex<Vec<DownloadToolsProgressEvent>>,
}

impl RecordingEmitter {
    fn progress_events(&self) -> Vec<DownloadItem> {
        self.progress.lock().unwrap().clone()
    }

    fn tools_events(&self) -> Vec<DownloadToolsProgressEvent> {
        self.tools.lock().unwrap().clone()
    }
}

impl DownloadEventEmitter for RecordingEmitter {
    fn emit_progress(&self, item: &DownloadItem) {
        self.progress.lock().unwrap().push(item.clone());
    }

    fn emit_tools(&self, event: &DownloadToolsProgressEvent) {
        self.tools.lock().unwrap().push(event.clone());
    }
}

// ---------------------------------------------------------------------------
// Compilación única de un binario mock nativo de yt-dlp (cero shell)
// ---------------------------------------------------------------------------

const MOCK_YTDLP_SRC: &str = r##"
use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Duration;

fn write_valid_wav(path: &PathBuf) {
    // WAV PCM 16-bit mono 44100 Hz (0.1s de silencio = 4410 muestras)
    let sample_rate: u32 = 44100;
    let num_samples: u32 = 4410;
    let data_size: u32 = num_samples * 2;
    let file_size: u32 = 36 + data_size;
    let mut f = File::create(path).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&file_size.to_le_bytes()).unwrap();
    f.write_all(b"WAVE").unwrap();
    f.write_all(b"fmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    f.write_all(&1u16.to_le_bytes()).unwrap(); // Mono
    f.write_all(&sample_rate.to_le_bytes()).unwrap();
    f.write_all(&(sample_rate * 2).to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data_size.to_le_bytes()).unwrap();
    let zeros = vec![0u8; data_size as usize];
    f.write_all(&zeros).unwrap();
    f.flush().unwrap();
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();

    // Modo proceso hijo para probar que Job Object mata todo el árbol de procesos.
    if args.first().map(|s| s.as_str()) == Some("--sleep-child") {
        thread::sleep(Duration::from_secs(60));
        return;
    }

    let is_probe = args.iter().any(|a| a == "--dump-single-json");
    let url = args
        .iter()
        .position(|a| a == "--")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default();

    let dest_dir = args
        .iter()
        .position(|a| a == "-P")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap());

    if is_probe {
        if url.contains("playlist-201") {
            let mut entries = String::new();
            for i in 1..=201 {
                if i > 1 {
                    entries.push(',');
                }
                entries.push_str(&format!(
                    r#"{{"url":"https://example.org/item/{i}","title":"Track {i}","uploader":"Test Author","duration":120.5}}"#
                ));
            }
            println!(r#"{{"_type":"playlist","title":"Big Test List","entries":[{entries}]}}"#);
            return;
        }
        println!(
            r#"{{"title":"Sample Audio","uploader":"Test Creator","duration":10.25,"webpage_url":"{url}"}}"#
        );
        return;
    }

    if url.contains("hang") {
        let exe = env::current_exe().unwrap();
        let child = Command::new(exe).arg("--sleep-child").spawn().unwrap();
        // Escribe el PID del hijo y un archivo .part dentro de dest_dir para verificar limpieza y terminación.
        let _ = fs::write(dest_dir.join("child.pid"), child.id().to_string());
        let _ = fs::write(dest_dir.join("partial.m4a.part"), b"partial");
        // También copia el PID a la carpeta padre (`dest_dir` real) para que el test lo lea incluso tras borrar `.cx-dl-*`.
        if let Some(parent) = dest_dir.parent() {
            let _ = fs::write(parent.join("spawned_child.pid"), child.id().to_string());
        }
        println!("CXPROG| 12.5%|102400.0|99|102400|819200");
        let _ = std::io::stdout().flush();
        thread::sleep(Duration::from_secs(60));
        return;
    }

    if url.contains("traversal") {
        let outside = dest_dir
            .parent()
            .and_then(|p| p.parent())
            .unwrap_or(&dest_dir)
            .join("escaped_output.wav");
        write_valid_wav(&outside);
        println!("CXFILE|{}", outside.display());
        return;
    }

    println!("CXPROG| 50.0%|524288.0|1|500000|1000000");
    println!("CXPROG| 100.0%|1048576.0|0|1000000|1000000");

    let file_name = if url.contains("collision") {
        "Collision Sample [demo1].wav"
    } else {
        "Sample Audio [demo1].wav"
    };
    let out_path = dest_dir.join(file_name);
    write_valid_wav(&out_path);
    println!("CXFILE|{}", out_path.display());
}
"##;

fn compiled_mock_ytdlp() -> &'static PathBuf {
    static BIN_PATH: OnceLock<PathBuf> = OnceLock::new();
    BIN_PATH.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("cx_wp53_mock_bin_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("mock_ytdlp.rs");
        let bin = dir.join(ytdlp_binary_name());
        fs::write(&src, MOCK_YTDLP_SRC).unwrap();
        let status = Command::new("rustc")
            .arg(&src)
            .arg("-o")
            .arg(&bin)
            .status()
            .expect("rustc debe estar disponible para compilar el ejecutable mock");
        assert!(status.success(), "falló la compilación del mock de yt-dlp");
        bin
    })
}

fn install_mock_tools(tools_dir: &Path) {
    fs::create_dir_all(tools_dir).unwrap();
    let mock_bin = compiled_mock_ytdlp();
    fs::copy(mock_bin, tools_dir.join(ytdlp_binary_name())).unwrap();
    // El mock de yt-dlp no invoca qjs.exe, basta un binario presente y válido en disco.
    fs::write(
        tools_dir.join(js_runtime_binary_name(JsRuntimeKind::Quickjs)),
        b"mock-qjs",
    )
    .unwrap();
    save_tools_metadata(
        tools_dir,
        &ToolsMetadata {
            ytdlp_version: Some("2026.11.23-mock".into()),
            ytdlp_installed_at: Some(1_800_000_000),
            js_runtime_kind: Some(JsRuntimeKind::Quickjs),
            js_runtime_version: Some("v0.14.0-mock".into()),
            js_runtime_installed_at: Some(1_800_000_000),
        },
    )
    .unwrap();
}

fn enable_downloads_in_db(db: &Db, dest_dir: Option<&Path>) {
    let mut settings = Settings::default();
    settings.downloads.enabled = true;
    settings.downloads.disclaimer_accepted = true;
    settings.downloads.dest_dir = dest_dir.map(|p| p.to_string_lossy().to_string());
    settings.downloads.max_concurrent = 2;
    db.write(|c| repo_tracks::set_settings(c, &settings))
        .unwrap();
}

fn wait_for_status(
    manager: &DownloadManager,
    id: i64,
    expected: &[DownloadStatus],
    timeout: Duration,
) -> DownloadItem {
    let start = Instant::now();
    loop {
        let items = manager.list_downloads().unwrap();
        if let Some(item) = items.into_iter().find(|i| i.id == id) {
            if expected.contains(&item.status) {
                return item;
            }
        }
        assert!(
            start.elapsed() < timeout,
            "timeout esperando estado {:?} para descarga {id}",
            expected
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(windows)]
fn is_pid_alive(pid: u32) -> bool {
    use std::ffi::c_void;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(
            dw_desired_access: u32,
            b_inherit_handle: i32,
            dw_process_id: u32,
        ) -> *mut c_void;
        fn GetExitCodeProcess(h_process: *mut c_void, lp_exit_code: *mut u32) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut exit_code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut exit_code);
        CloseHandle(handle);
        ok != 0 && exit_code == STILL_ACTIVE
    }
}

// ---------------------------------------------------------------------------
// 1. Seguridad de URLs y banderas de yt-dlp
// ---------------------------------------------------------------------------

#[test]
fn validate_download_url_rejects_unsafe_and_private_targets() {
    let invalid = [
        "",
        "   ",
        "-v",
        "--exec=calc",
        "-https://example.org/a",
        "http://example.org/a",
        "file:///C:/Windows/win.ini",
        "ftp://example.org/a",
        "https://user:pass@example.org/a",
        "https://localhost/watch?v=1",
        "https://sub.localhost/watch?v=1",
        "https://printer.local/audio",
        "https://service.internal/audio",
        "https://127.0.0.1/a",
        "https://127.1.2.3/a",
        "https://10.0.0.1/a",
        "https://172.16.0.1/a",
        "https://192.168.1.10/a",
        "https://169.254.169.254/latest/meta-data/",
        "https://100.64.0.1/a",
        "https://0.0.0.0/a",
        "https://[::1]/a",
        "https://[::]/a",
        "https://[fe80::1]/a",
        "https://[fc00::1]/a",
        "https://[::ffff:127.0.0.1]/a",
        "https://example.org/with space",
    ];

    for raw in invalid {
        let err = validate_download_url(raw).expect_err(&format!("debería rechazar '{raw}'"));
        assert_eq!(err.code(), ErrorCode::InvalidInput, "URL: {raw}");
    }

    let ok = validate_download_url("https://example.org/media/sample-1").unwrap();
    assert_eq!(ok, "https://example.org/media/sample-1");
}

#[test]
fn ytdlp_args_enforce_isolation_and_separator_before_url() {
    let probe = build_probe_args("quickjs:C:\\tools\\qjs.exe", "https://example.org/list");
    assert!(probe.contains(&"--ignore-config".to_string()));
    assert!(probe.contains(&"--no-plugin-dirs".to_string()));
    assert!(probe.contains(&"--no-exec".to_string()));
    assert!(!probe.contains(&"--no-plugins".to_string()));
    assert!(!probe.contains(&"--playlist-end".to_string()));
    assert!(!probe.contains(&"--no-color".to_string()));
    assert_eq!(probe[probe.len() - 2], "--");
    assert_eq!(probe[probe.len() - 1], "https://example.org/list");

    let dl = build_download_args(
        "quickjs:C:\\tools\\qjs.exe",
        Path::new("C:\\Music\\Descargas"),
        100,
        "https://example.org/item/1",
    );
    assert!(dl.contains(&"--ignore-config".to_string()));
    assert!(dl.contains(&"--no-plugin-dirs".to_string()));
    assert!(dl.contains(&"--no-exec".to_string()));
    assert!(dl.contains(&"--windows-filenames".to_string()));
    assert!(dl.contains(&"--no-overwrites".to_string()));
    assert!(dl.contains(&"--no-continue".to_string()));
    assert!(dl.contains(&"--max-filesize".to_string()));
    assert!(dl.contains(&"100M".to_string()));
    assert_eq!(dl[dl.len() - 2], "--");
    assert_eq!(dl[dl.len() - 1], "https://example.org/item/1");
}

#[test]
fn progress_and_probe_parsers_handle_limits_and_untrusted_data() {
    let p = parse_progress_line("CXPROG| 42.5%|2097152.0|12|425000|1000000").unwrap();
    assert_eq!(p.percent, Some(42.5));
    assert_eq!(p.speed_bps, Some(2_097_152));
    assert_eq!(p.eta_s, Some(12));

    let fallback = parse_progress_line("CXPROG|NA|NA|NA|250|1000").unwrap();
    assert_eq!(fallback.percent, Some(25.0));

    // Lista de 201 elementos se trunca a 200 con `truncated = true`.
    let entries: Vec<String> = (1..=201)
        .map(|i| {
            format!(r#"{{"url":"https://example.org/t/{i}","title":"Track {i}","duration":30.0}}"#)
        })
        .collect();
    let json = format!(
        r#"{{"_type":"playlist","title":"Test List","entries":[{}]}}"#,
        entries.join(",")
    );
    let probed = parse_probe_json(&json, "https://example.org/list").unwrap();
    assert!(probed.is_playlist);
    assert_eq!(probed.entries.len(), MAX_PLAYLIST_ENTRIES);
    assert!(probed.truncated);
}

// ---------------------------------------------------------------------------
// 2. Desactivado por defecto (`Settings.downloads.enabled == false`)
// ---------------------------------------------------------------------------

#[test]
fn disabled_setting_blocks_network_and_process_commands() {
    let dir = unique_temp_dir("disabled");
    let db = Arc::new(Db::open_in_memory().unwrap());
    let emitter = Arc::new(RecordingEmitter::default());
    let manager = DownloadManager::new_for_test(
        Arc::clone(&db),
        dir.join("cache"),
        dir.join("tools"),
        dir.join("out"),
        ToolsEndpoints::default(),
        Duration::from_secs(5),
        Duration::from_secs(5),
        emitter,
    );

    let err_install = tauri::async_runtime::block_on(manager.install_tools()).unwrap_err();
    assert_eq!(err_install.code(), ErrorCode::InvalidInput);

    let err_probe =
        tauri::async_runtime::block_on(manager.probe("https://example.org/a".into())).unwrap_err();
    assert_eq!(err_probe.code(), ErrorCode::InvalidInput);

    let err_start = manager
        .start_downloads(DownloadRequest {
            urls: vec!["https://example.org/a".into()],
            dest_dir: None,
            playlist_id: None,
        })
        .unwrap_err();
    assert_eq!(err_start.code(), ErrorCode::InvalidInput);

    let err_retry = manager.retry_download(1).unwrap_err();
    assert_eq!(err_retry.code(), ErrorCode::InvalidInput);

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 3. Instalación de herramientas con servidor HTTP local y verificación SHA-256
// ---------------------------------------------------------------------------

#[test]
fn tools_install_verifies_sha256_and_computes_stale_warning() {
    let dir = unique_temp_dir("tools_ok");
    let tools_dir = dir.join("tools");

    let ytdlp_bytes = b"fake-ytdlp-binary-payload-v1".to_vec();
    let ytdlp_sha = sha256_hex(&ytdlp_bytes);
    let qjs_bytes = b"fake-quickjs-binary-payload-v1".to_vec();
    let qjs_sha = sha256_hex(&qjs_bytes);

    let mut routes: HashMap<String, (u16, String, Vec<u8>)> = HashMap::new();
    // Placeholder; rellenamos URLs tras arrancar el servidor.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    drop(listener);

    let ytdlp_release = format!(
        r#"{{"tag_name":"2026.11.23","assets":[
            {{"name":"yt-dlp.exe","browser_download_url":"{base}/bin/yt-dlp.exe","size":{},"digest":"sha256:{ytdlp_sha}"}},
            {{"name":"SHA2-256SUMS","browser_download_url":"{base}/bin/SHA2-256SUMS","size":128}}
        ]}}"#,
        ytdlp_bytes.len()
    );
    let sums = format!("{ytdlp_sha}  yt-dlp.exe\n");
    let qjs_release = format!(
        r#"{{"tag_name":"v0.14.0","assets":[
            {{"name":"qjs-windows-x86_64.exe","browser_download_url":"{base}/bin/qjs.exe","size":{},"digest":"sha256:{qjs_sha}"}}
        ]}}"#,
        qjs_bytes.len()
    );

    routes.insert(
        "/ytdlp/latest".into(),
        (200, "application/json".into(), ytdlp_release.into_bytes()),
    );
    routes.insert(
        "/bin/SHA2-256SUMS".into(),
        (200, "text/plain".into(), sums.into_bytes()),
    );
    routes.insert(
        "/bin/yt-dlp.exe".into(),
        (200, "application/octet-stream".into(), ytdlp_bytes.clone()),
    );
    routes.insert(
        "/qjs/latest".into(),
        (200, "application/json".into(), qjs_release.into_bytes()),
    );
    routes.insert(
        "/bin/qjs.exe".into(),
        (200, "application/octet-stream".into(), qjs_bytes.clone()),
    );

    let server_listener = TcpListener::bind(addr).unwrap();
    let handle = std::thread::spawn(move || {
        for _ in 0..5 {
            let Ok((mut stream, _)) = server_listener.accept() else {
                break;
            };
            let mut buf = [0u8; 4096];
            let Ok(n) = stream.read(&mut buf) else {
                continue;
            };
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (status, ct, body) =
                routes
                    .get(path)
                    .cloned()
                    .unwrap_or((404, "text/plain".into(), b"404".to_vec()));
            let hdr = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(hdr.as_bytes());
            let _ = stream.write_all(&body);
        }
    });

    let endpoints = ToolsEndpoints {
        ytdlp_release_api: format!("{base}/ytdlp/latest"),
        quickjs_release_api: format!("{base}/qjs/latest"),
        allow_local_http: true,
    };

    let emitter = Arc::new(RecordingEmitter::default());
    let emitter_ref = Arc::clone(&emitter);
    let status = tauri::async_runtime::block_on(install_or_update_tools(
        &tools_dir,
        &endpoints,
        move |evt| emitter_ref.emit_tools(&evt),
    ))
    .unwrap();

    let _ = handle.join();

    assert!(status.ytdlp.installed);
    assert_eq!(status.ytdlp.version.as_deref(), Some("2026.11.23"));
    assert!(status.js_runtime.installed);
    assert_eq!(status.js_runtime.version.as_deref(), Some("v0.14.0"));
    assert_eq!(status.js_runtime_kind, Some(JsRuntimeKind::Quickjs));
    assert!(!status.stale_warning);

    let events = emitter.tools_events();
    assert!(events
        .iter()
        .any(|e| e.tool == DownloadToolTarget::Ytdlp && e.phase == DownloadToolsPhase::Verifying));
    assert!(events
        .iter()
        .any(|e| e.tool == DownloadToolTarget::Ytdlp && e.phase == DownloadToolsPhase::Done));
    assert!(events
        .iter()
        .any(|e| e.tool == DownloadToolTarget::JsRuntime && e.phase == DownloadToolsPhase::Done));

    // Simular instalación de hace > 30 días para comprobar `stale_warning`.
    let old_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - (STALE_WARNING_DAYS + 2) * 86_400;
    save_tools_metadata(
        &tools_dir,
        &ToolsMetadata {
            ytdlp_version: Some("2026.10.01".into()),
            ytdlp_installed_at: Some(old_ts),
            js_runtime_kind: Some(JsRuntimeKind::Quickjs),
            js_runtime_version: Some("v0.14.0".into()),
            js_runtime_installed_at: Some(old_ts),
        },
    )
    .unwrap();
    let stale_status = get_tools_status(&tools_dir);
    assert!(stale_status.stale_warning);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tools_install_rejects_bad_sha256_without_leaving_binary() {
    let dir = unique_temp_dir("tools_bad_sha");
    let tools_dir = dir.join("tools");

    let tampered_bytes = b"corrupted-ytdlp-binary".to_vec();
    let wrong_sha = "0".repeat(64);

    let mut routes: HashMap<String, (u16, String, Vec<u8>)> = HashMap::new();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");

    let ytdlp_release = format!(
        r#"{{"tag_name":"2026.11.23","assets":[
            {{"name":"yt-dlp.exe","browser_download_url":"{base}/bin/yt-dlp.exe","size":{}}},
            {{"name":"SHA2-256SUMS","browser_download_url":"{base}/bin/SHA2-256SUMS","size":128}}
        ]}}"#,
        tampered_bytes.len()
    );
    let sums = format!("{wrong_sha}  yt-dlp.exe\n");

    routes.insert(
        "/ytdlp/latest".into(),
        (200, "application/json".into(), ytdlp_release.into_bytes()),
    );
    routes.insert(
        "/bin/SHA2-256SUMS".into(),
        (200, "text/plain".into(), sums.into_bytes()),
    );
    routes.insert(
        "/bin/yt-dlp.exe".into(),
        (200, "application/octet-stream".into(), tampered_bytes),
    );

    let handle = std::thread::spawn(move || {
        for _ in 0..3 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 4096];
            let Ok(n) = stream.read(&mut buf) else {
                continue;
            };
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (status, ct, body) =
                routes
                    .get(path)
                    .cloned()
                    .unwrap_or((404, "text/plain".into(), b"404".to_vec()));
            let hdr = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(hdr.as_bytes());
            let _ = stream.write_all(&body);
        }
    });

    let endpoints = ToolsEndpoints {
        ytdlp_release_api: format!("{base}/ytdlp/latest"),
        quickjs_release_api: format!("{base}/qjs/latest"),
        allow_local_http: true,
    };

    let err =
        tauri::async_runtime::block_on(install_or_update_tools(&tools_dir, &endpoints, |_| {}))
            .unwrap_err();
    let _ = handle.join();

    assert_eq!(err.code(), ErrorCode::ToolError);
    assert!(!tools_dir.join(ytdlp_binary_name()).exists());
    assert!(!tools_dir
        .join(format!("{}.part", ytdlp_binary_name()))
        .exists());

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 4. Flujo completo: descarga -> etiquetas + enlace -> SQLite + playlist -> clear_history
// ---------------------------------------------------------------------------

#[test]
fn end_to_end_download_tags_imports_adds_to_playlist_and_clear_history_keeps_file() {
    let dir = unique_temp_dir("e2e");
    let tools_dir = dir.join("tools");
    let dest_dir = dir.join("descargas");
    install_mock_tools(&tools_dir);

    let db = Arc::new(Db::open_in_memory().unwrap());
    enable_downloads_in_db(&db, Some(&dest_dir));
    let playlist = db
        .write(|c| repo_playlists::create_playlist(c, "Mis Descargas", None))
        .unwrap();

    let emitter = Arc::new(RecordingEmitter::default());
    let manager = DownloadManager::new_for_test(
        Arc::clone(&db),
        dir.join("cache"),
        tools_dir,
        dest_dir.clone(),
        ToolsEndpoints::default(),
        Duration::from_secs(15),
        Duration::from_secs(15),
        Arc::clone(&emitter) as Arc<dyn DownloadEventEmitter>,
    );

    // Sondeo de lista > 200 elementos trunca a 200.
    let probe =
        tauri::async_runtime::block_on(manager.probe("https://example.org/playlist-201".into()))
            .unwrap();
    assert!(probe.is_playlist);
    assert_eq!(probe.entries.len(), 200);
    assert!(probe.truncated);

    // Descarga real con mock -> etiquetado -> importación -> playlist.
    let queued = manager
        .start_downloads(DownloadRequest {
            urls: vec!["https://example.org/media/demo1".into()],
            dest_dir: None,
            playlist_id: Some(playlist.id),
        })
        .unwrap();
    assert_eq!(queued.len(), 1);
    let dl_id = queued[0].id;

    let done = wait_for_status(
        &manager,
        dl_id,
        &[DownloadStatus::Done, DownloadStatus::Error],
        Duration::from_secs(15),
    );
    assert_eq!(
        done.status,
        DownloadStatus::Done,
        "error inesperado: {:?}",
        done.error_message
    );
    let track_id = done
        .track_id
        .expect("track_id debe estar poblado en SQLite");

    // Comprobar pista en SQLite (título, artista, enlace de origen).
    let detail = db
        .read(|c| repo_tracks::get_track_detail(c, track_id))
        .unwrap();
    assert_eq!(detail.title.as_deref(), Some("Sample Audio"));
    assert_eq!(detail.artist.as_deref(), Some("Test Creator"));
    assert!(detail
        .links
        .iter()
        .any(|l| l.url == "https://example.org/media/demo1"));

    // Comprobar etiquetas escritas físicamente en el archivo de audio.
    let audio_path = PathBuf::from(&detail.path);
    assert!(audio_path.is_file());
    let file_meta = tags::read_audio_metadata(&audio_path).unwrap();
    assert_eq!(file_meta.title.as_deref(), Some("Sample Audio"));
    assert_eq!(file_meta.artist.as_deref(), Some("Test Creator"));
    assert!(file_meta
        .links
        .iter()
        .any(|l| l.url == "https://example.org/media/demo1"));

    // Comprobar inclusión en la playlist indicada.
    let pl_tracks = db
        .read(|c| {
            let mut stmt =
                c.prepare("SELECT track_id FROM playlist_track WHERE playlist_id = ?1;")?;
            let ids: Result<Vec<i64>, _> = stmt.query_map([playlist.id], |r| r.get(0))?.collect();
            Ok(ids?)
        })
        .unwrap();
    assert_eq!(pl_tracks, vec![track_id]);

    // `download_clear_history` borra la fila terminal de SQLite y NUNCA borra el archivo de disco.
    let cleared = manager.clear_history().unwrap();
    assert_eq!(cleared, 1);
    assert!(manager.list_downloads().unwrap().is_empty());
    assert!(
        audio_path.is_file(),
        "clear_history jamás debe borrar archivos de audio del disco"
    );

    // Eventos emitidos deben incluir Queued y Done.
    let events = emitter.progress_events();
    assert!(events.iter().any(|e| e.status == DownloadStatus::Queued));
    assert!(events.iter().any(|e| e.status == DownloadStatus::Done));

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 5. No-sobrescritura y rechazo de salida fuera de `dest_dir` (traversal)
// ---------------------------------------------------------------------------

#[test]
fn no_overwrite_collision_and_path_traversal_rejection() {
    let dir = unique_temp_dir("safety");
    let tools_dir = dir.join("tools");
    let dest_dir = dir.join("descargas");
    fs::create_dir_all(&dest_dir).unwrap();
    install_mock_tools(&tools_dir);

    // Archivo preexistente con contenido centinela que NO debe sobrescribirse.
    let existing_file = dest_dir.join("Collision Sample [demo1].wav");
    fs::write(&existing_file, b"DO-NOT-OVERWRITE").unwrap();

    // Verifica además el helper directo de sufijo único.
    let unique = resolve_unique_dest_path(&dest_dir, existing_file.file_name().unwrap()).unwrap();
    assert_eq!(
        unique.file_name().unwrap().to_string_lossy(),
        "Collision Sample [demo1] (2).wav"
    );

    let db = Arc::new(Db::open_in_memory().unwrap());
    enable_downloads_in_db(&db, Some(&dest_dir));
    let manager = DownloadManager::new_for_test(
        Arc::clone(&db),
        dir.join("cache"),
        tools_dir,
        dest_dir.clone(),
        ToolsEndpoints::default(),
        Duration::from_secs(15),
        Duration::from_secs(15),
        Arc::new(RecordingEmitter::default()),
    );

    // 1) Colisión: debe guardar con sufijo `(2)` y preservar intacto el archivo original.
    let items = manager
        .start_downloads(DownloadRequest {
            urls: vec!["https://example.org/collision/1".into()],
            dest_dir: None,
            playlist_id: None,
        })
        .unwrap();
    let done = wait_for_status(
        &manager,
        items[0].id,
        &[DownloadStatus::Done, DownloadStatus::Error],
        Duration::from_secs(15),
    );
    assert_eq!(done.status, DownloadStatus::Done);
    assert_eq!(fs::read(&existing_file).unwrap(), b"DO-NOT-OVERWRITE");
    assert!(dest_dir.join("Collision Sample [demo1] (2).wav").is_file());

    // 2) Path traversal: `CXFILE|` fuera de `dest_dir` debe fallar con `Error` sin importarse.
    let bad = manager
        .start_downloads(DownloadRequest {
            urls: vec!["https://example.org/traversal/1".into()],
            dest_dir: None,
            playlist_id: None,
        })
        .unwrap();
    let failed = wait_for_status(
        &manager,
        bad[0].id,
        &[DownloadStatus::Done, DownloadStatus::Error],
        Duration::from_secs(15),
    );
    assert_eq!(failed.status, DownloadStatus::Error);
    assert!(failed.track_id.is_none());

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 6. Cancelación mata el árbol completo de procesos (Job Object) y limpia parciales
// ---------------------------------------------------------------------------

#[test]
fn cancel_kills_process_tree_and_cleans_partials() {
    let dir = unique_temp_dir("cancel_tree");
    let tools_dir = dir.join("tools");
    let dest_dir = dir.join("descargas");
    fs::create_dir_all(&dest_dir).unwrap();
    install_mock_tools(&tools_dir);

    let db = Arc::new(Db::open_in_memory().unwrap());
    enable_downloads_in_db(&db, Some(&dest_dir));
    let manager = DownloadManager::new_for_test(
        Arc::clone(&db),
        dir.join("cache"),
        tools_dir,
        dest_dir.clone(),
        ToolsEndpoints::default(),
        Duration::from_secs(30),
        Duration::from_secs(15),
        Arc::new(RecordingEmitter::default()),
    );

    let items = manager
        .start_downloads(DownloadRequest {
            urls: vec!["https://example.org/hang/1".into()],
            dest_dir: None,
            playlist_id: None,
        })
        .unwrap();
    let id = items[0].id;

    // Esperar a que el proceso mock arranque y cree su proceso hijo.
    let pid_file = dest_dir.join("spawned_child.pid");
    let start = Instant::now();
    while !pid_file.is_file() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "el mock de descarga colgada no escribió spawned_child.pid a tiempo"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    let child_pid: u32 = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();

    #[cfg(windows)]
    assert!(
        is_pid_alive(child_pid),
        "el proceso hijo {child_pid} debería estar vivo antes de cancelar"
    );

    manager.cancel_download(id).unwrap();

    let cancelled = wait_for_status(
        &manager,
        id,
        &[DownloadStatus::Cancelled],
        Duration::from_secs(5),
    );
    assert_eq!(cancelled.status, DownloadStatus::Cancelled);

    // En Windows, el Job Object debe haber matado también al proceso hijo.
    #[cfg(windows)]
    {
        let wait_dead = Instant::now();
        while is_pid_alive(child_pid) {
            assert!(
                wait_dead.elapsed() < Duration::from_secs(5),
                "el proceso hijo {child_pid} quedó huérfano tras cancelar"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    // La carpeta temporal `.cx-dl-<id>` (y sus `.part`) debe haberse limpiado.
    let job_dir = dest_dir.join(format!(".cx-dl-{id}"));
    let wait_clean = Instant::now();
    while job_dir.exists() {
        assert!(
            wait_clean.elapsed() < Duration::from_secs(5),
            "la carpeta temporal {} no se limpió al cancelar",
            job_dir.display()
        );
        std::thread::sleep(Duration::from_millis(25));
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cover_normalization_converts_webp_to_jpeg_and_keeps_jpeg_png() {
    use crate::downloads::queue::normalize_cover_bytes;

    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        8,
        8,
        image::Rgb([200, 30, 90]),
    ));

    let mut webp = std::io::Cursor::new(Vec::new());
    img.write_to(&mut webp, image::ImageFormat::WebP)
        .expect("codificar webp");
    let converted = normalize_cover_bytes(webp.get_ref()).expect("webp debe convertirse");
    assert!(matches!(
        image::guess_format(&converted),
        Ok(image::ImageFormat::Jpeg)
    ));

    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png)
        .expect("codificar png");
    assert!(normalize_cover_bytes(png.get_ref()).is_none());
    assert!(normalize_cover_bytes(b"no es una imagen").is_none());
}
