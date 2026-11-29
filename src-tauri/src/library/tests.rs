use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::db::repo_tracks;
use crate::db::Db;
use crate::library::scanner;
use crate::state::{LibraryScanEvent, RootKind, ScanPhase};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("cx_lib_test_{pid}_{id}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("failed to create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Genera un archivo WAV PCM válido (16-bit, 44100 Hz, mono) en la ruta indicada.
fn create_valid_wav(path: &Path, num_samples: usize) {
    let data_len = (num_samples * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);

    // RIFF Header
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVE");

    // fmt subchunk
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes()); // subchunk size
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM format = 1
    bytes.extend_from_slice(&1u16.to_le_bytes()); // mono = 1
    bytes.extend_from_slice(&44100u32.to_le_bytes()); // sample rate = 44100
    bytes.extend_from_slice(&88200u32.to_le_bytes()); // byte rate = 44100 * 2
    bytes.extend_from_slice(&2u16.to_le_bytes()); // block align = 2
    bytes.extend_from_slice(&16u16.to_le_bytes()); // bits per sample = 16

    // data subchunk
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..num_samples {
        // Generar una onda sinusoidal simple
        let sample = ((i as f32 * 0.1).sin() * 10000.0) as i16;
        bytes.extend_from_slice(&sample.to_le_bytes());
    }

    let mut file = File::create(path).expect("failed to create wav file");
    file.write_all(&bytes).expect("failed to write wav bytes");
}

/// Crea una imagen sólida de prueba en formato JPEG.
fn create_test_image(path: &Path, width: u32, height: u32, r: u8, g: u8, b: u8) {
    let mut img = image::RgbImage::new(width, height);
    for pixel in img.pixels_mut() {
        *pixel = image::Rgb([r, g, b]);
    }
    img.save(path).expect("failed to save test image");
}

#[test]
fn test_scan_valid_wav_without_tags_and_covers() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(&root_path).unwrap();
    fs::create_dir_all(&cache_dir).unwrap();

    // 1. WAV válido sin tags
    let wav1 = root_path.join("track1.wav");
    create_valid_wav(&wav1, 44100); // 1 segundo de audio

    // 2. Imagen de portada cover.jpg (color rojo puro: #FF0000)
    let cover_path = root_path.join("cover.jpg");
    create_test_image(&cover_path, 300, 300, 255, 0, 0);

    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, root_path.to_str().unwrap(), RootKind::Local))
        .unwrap();

    let events = Arc::new(Mutex::new(Vec::new()));
    let events_clone = Arc::clone(&events);
    let cancel = Arc::new(AtomicBool::new(false));

    let summary = scanner::scan_root(
        &db,
        &root,
        &cache_dir,
        cancel,
        move |ev: LibraryScanEvent| {
            events_clone.lock().unwrap().push(ev);
        },
    )
    .unwrap();

    assert_eq!(summary.total_found, 1);
    assert_eq!(summary.processed, 1);
    assert_eq!(summary.skipped_unchanged, 0);
    assert_eq!(summary.errors, 0);
    assert!(!summary.cancelled);

    // Verificar en SQLite
    let track = db
        .read(|conn| {
            let mut stmt = conn.prepare("SELECT id, duration_ms, sample_rate, codec, artwork_id FROM track WHERE root_id = ?1;")?;
            let res = stmt.query_row([root.id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<i32>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                ))
            })?;
            Ok(res)
        })
        .unwrap();

    assert_eq!(track.2, Some(44100), "Sample rate must be 44100");
    assert_eq!(track.3.as_deref(), Some("wav"), "Codec must be wav");
    assert!(track.4.is_some(), "Artwork ID must be set from cover.jpg");

    // Verificar portada y color dominante
    let artwork = db
        .read(|conn| {
            let mut stmt = conn
                .prepare("SELECT hash, cache_path, dominant_color FROM artwork WHERE id = ?1;")?;
            let res = stmt.query_row([track.4.unwrap()], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            Ok(res)
        })
        .unwrap();

    let dominant = artwork.2.expect("dominant color must be set");
    assert!(
        dominant == "#FF0000" || dominant == "#FE0000",
        "Dominant color should be approximately red, got {dominant}"
    );
    assert!(
        Path::new(&artwork.1).is_file(),
        "Cached thumbnail file must exist"
    );

    // Verificar eventos emitidos
    let recorded_events = events.lock().unwrap().clone();
    assert!(!recorded_events.is_empty());
    assert_eq!(recorded_events.last().unwrap().phase, ScanPhase::Done);
}

#[test]
fn test_rescan_unchanged_processes_zero_tags() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(&root_path).unwrap();

    // Crear 2 archivos WAV válidos
    create_valid_wav(&root_path.join("song1.wav"), 22050);
    create_valid_wav(&root_path.join("song2.wav"), 44100);

    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, root_path.to_str().unwrap(), RootKind::Local))
        .unwrap();

    let cancel = Arc::new(AtomicBool::new(false));

    // Primer escaneo: procesa ambos archivos
    let summary1 = scanner::scan_root(&db, &root, &cache_dir, Arc::clone(&cancel), |_| {}).unwrap();
    assert_eq!(summary1.total_found, 2);
    assert_eq!(summary1.processed, 2);
    assert_eq!(summary1.skipped_unchanged, 0);

    // Segundo escaneo consecutivo sin cambios: 0 lecturas de tags
    let start2 = std::time::Instant::now();
    let summary2 = scanner::scan_root(&db, &root, &cache_dir, Arc::clone(&cancel), |_| {}).unwrap();
    let dur2 = start2.elapsed();
    eprintln!("[PERF] Incremental rescan (unchanged): {dur2:?}");
    assert_eq!(summary2.total_found, 2);
    assert_eq!(
        summary2.processed, 0,
        "Second scan must process 0 tag reads"
    );
    assert_eq!(
        summary2.skipped_unchanged, 2,
        "Both files must be skipped as intact"
    );
    assert_eq!(summary2.errors, 0);
}

#[test]
fn test_corrupt_file_does_not_abort_scan() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(&root_path).unwrap();

    // Archivo válido
    create_valid_wav(&root_path.join("good.wav"), 44100);

    // Archivo corrupto (extensión .mp3 pero contenido basura)
    let corrupt_path = root_path.join("corrupted.mp3");
    let mut f = File::create(&corrupt_path).unwrap();
    f.write_all(b"GARBAGE_BYTES_THAT_ARE_NOT_VALID_AUDIO")
        .unwrap();

    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, root_path.to_str().unwrap(), RootKind::Drive))
        .unwrap();

    let cancel = Arc::new(AtomicBool::new(false));
    let summary = scanner::scan_root(&db, &root, &cache_dir, cancel, |_| {}).unwrap();

    assert_eq!(summary.total_found, 2);
    assert_eq!(summary.processed, 1, "Good file must be processed");
    assert_eq!(
        summary.errors, 1,
        "Corrupted file must record error without aborting"
    );
    assert!(!summary.cancelled);

    // Comprobar que la pista válida fue insertada en SQLite
    let count: i64 = db
        .read(|conn| {
            let cnt = conn.query_row(
                "SELECT COUNT(*) FROM track WHERE root_id = ?1;",
                [root.id],
                |r| r.get(0),
            )?;
            Ok(cnt)
        })
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn test_missing_tracks_marked_on_deletion() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(&root_path).unwrap();

    let track1 = root_path.join("track1.wav");
    let track2 = root_path.join("track2.wav");
    create_valid_wav(&track1, 44100);
    create_valid_wav(&track2, 44100);

    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, root_path.to_str().unwrap(), RootKind::Local))
        .unwrap();

    let cancel = Arc::new(AtomicBool::new(false));
    let s1 = scanner::scan_root(&db, &root, &cache_dir, Arc::clone(&cancel), |_| {}).unwrap();
    assert_eq!(s1.processed, 2);

    // Eliminar track2 del disco
    fs::remove_file(&track2).unwrap();

    // Re-escanear
    let s2 = scanner::scan_root(&db, &root, &cache_dir, Arc::clone(&cancel), |_| {}).unwrap();
    assert_eq!(s2.total_found, 1);
    assert_eq!(s2.skipped_unchanged, 1);
    assert_eq!(s2.missing_marked, 1, "track2 must be marked as missing");

    // Verificar en SQLite
    let (t1_missing, t2_missing): (bool, bool) = db
        .read(|conn| {
            let t1: i64 = conn.query_row(
                "SELECT missing FROM track WHERE path = ?1;",
                [scanner::normalize_path(&track1)],
                |r| r.get(0),
            )?;
            let t2: i64 = conn.query_row(
                "SELECT missing FROM track WHERE path = ?1;",
                [scanner::normalize_path(&track2)],
                |r| r.get(0),
            )?;
            Ok((t1 != 0, t2 != 0))
        })
        .unwrap();

    assert!(!t1_missing, "track1 must NOT be missing");
    assert!(t2_missing, "track2 must be marked missing");
}

#[test]
fn test_cancellation_token() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(&root_path).unwrap();

    for i in 0..5 {
        create_valid_wav(&root_path.join(format!("track{i}.wav")), 44100);
    }

    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, root_path.to_str().unwrap(), RootKind::Local))
        .unwrap();

    // Token ya cancelado antes de iniciar
    let cancel = Arc::new(AtomicBool::new(true));
    let summary = scanner::scan_root(&db, &root, &cache_dir, cancel, |_| {}).unwrap();

    assert!(summary.cancelled, "Summary must indicate cancellation");
}
