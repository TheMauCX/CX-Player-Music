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

// ---------------------------------------------------------------------------
// WP41: escáner v3 (exclusiones, mínimos, portadas de carpeta, etiquetas de ordenación)
// ---------------------------------------------------------------------------

use crate::state::{Settings, TrackPatch};

fn local_root(db: &Db, path: &Path) -> crate::state::Root {
    db.write(|conn| repo_tracks::add_root(conn, path.to_str().unwrap(), RootKind::Local))
        .unwrap()
}

fn scan_with(
    db: &Db,
    root: &crate::state::Root,
    cache_dir: &Path,
    settings: &Settings,
) -> scanner::ScanSummary {
    scanner::scan_root_with_settings(
        db,
        root,
        cache_dir,
        Arc::new(AtomicBool::new(false)),
        |_| {},
        settings,
    )
    .unwrap()
}

fn track_paths(db: &Db, only_present: bool) -> Vec<String> {
    db.read(|conn| {
        let sql = if only_present {
            "SELECT path FROM track WHERE missing = 0 ORDER BY path;"
        } else {
            "SELECT path FROM track ORDER BY path;"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    })
    .unwrap()
}

#[test]
fn test_excluded_paths_use_full_folder_prefix() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    for dir in ["rock", "rock/live", "rock2", "pop"] {
        fs::create_dir_all(root_path.join(dir)).unwrap();
    }
    create_valid_wav(&root_path.join("rock/a.wav"), 4000);
    create_valid_wav(&root_path.join("rock/live/b.wav"), 4000);
    create_valid_wav(&root_path.join("rock2/c.wav"), 4000);
    create_valid_wav(&root_path.join("pop/d.wav"), 4000);

    let db = Db::open_in_memory().unwrap();
    let root = local_root(&db, &root_path);
    let settings = Settings {
        // Ruta con barras invertidas y barra final: se normaliza igual que `normalize_path`.
        library_excluded_paths: vec![format!(
            "{}\\",
            root_path.join("rock").to_string_lossy().replace('/', "\\")
        )],
        ..Settings::default()
    };

    let summary = scan_with(&db, &root, &cache_dir, &settings);
    assert_eq!(summary.total_found, 2, "rock y rock/live excluidos");
    let paths = track_paths(&db, false);
    assert_eq!(paths.len(), 2);
    assert!(paths.iter().any(|p| p.ends_with("rock2/c.wav")));
    assert!(paths.iter().any(|p| p.ends_with("pop/d.wav")));
}

#[test]
fn test_newly_excluded_folder_marks_tracks_missing_without_deleting() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(root_path.join("skip")).unwrap();
    create_valid_wav(&root_path.join("skip/a.wav"), 4000);
    create_valid_wav(&root_path.join("keep.wav"), 4000);

    let db = Db::open_in_memory().unwrap();
    let root = local_root(&db, &root_path);
    scan_with(&db, &root, &cache_dir, &Settings::default());
    assert_eq!(track_paths(&db, true).len(), 2);

    let settings = Settings {
        library_excluded_paths: vec![scanner::normalize_path(&root_path.join("skip"))],
        ..Settings::default()
    };
    let summary = scan_with(&db, &root, &cache_dir, &settings);
    assert_eq!(summary.missing_marked, 1);
    assert_eq!(track_paths(&db, true).len(), 1);
    assert_eq!(track_paths(&db, false).len(), 2, "nunca se borran filas");
}

#[test]
fn test_min_size_and_min_duration_filters() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(&root_path).unwrap();
    // ~8,8 KB / 0,1 s ; ~44 KB / 0,5 s ; ~176 KB / 2 s
    create_valid_wav(&root_path.join("tiny.wav"), 4410);
    create_valid_wav(&root_path.join("short.wav"), 22050);
    create_valid_wav(&root_path.join("long.wav"), 88200);

    // Mínimo de tamaño: 20 KB descarta solo tiny.wav (antes de leer etiquetas).
    let db = Db::open_in_memory().unwrap();
    let root = local_root(&db, &root_path);
    let by_size = Settings {
        min_track_size_kb: 20,
        ..Settings::default()
    };
    let summary = scan_with(&db, &root, &cache_dir, &by_size);
    assert_eq!(summary.total_found, 2);
    assert_eq!(track_paths(&db, false).len(), 2);

    // Mínimo de duración: 1 s deja solo long.wav.
    let db = Db::open_in_memory().unwrap();
    let root = local_root(&db, &root_path);
    let by_duration = Settings {
        min_track_duration_s: 1,
        ..Settings::default()
    };
    let summary = scan_with(&db, &root, &cache_dir, &by_duration);
    assert_eq!(summary.processed, 1);
    let paths = track_paths(&db, false);
    assert_eq!(paths.len(), 1);
    assert!(paths[0].ends_with("long.wav"));

    // 0 = sin mínimo.
    let db = Db::open_in_memory().unwrap();
    let root = local_root(&db, &root_path);
    scan_with(&db, &root, &cache_dir, &Settings::default());
    assert_eq!(track_paths(&db, false).len(), 3);
}

#[test]
fn test_min_duration_applies_to_already_indexed_tracks() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(&root_path).unwrap();
    create_valid_wav(&root_path.join("short.wav"), 22050);
    create_valid_wav(&root_path.join("long.wav"), 88200);

    let db = Db::open_in_memory().unwrap();
    let root = local_root(&db, &root_path);
    scan_with(&db, &root, &cache_dir, &Settings::default());
    assert_eq!(track_paths(&db, true).len(), 2);

    let settings = Settings {
        min_track_duration_s: 1,
        ..Settings::default()
    };
    let summary = scan_with(&db, &root, &cache_dir, &settings);
    assert_eq!(summary.processed, 0, "no se relee nada");
    assert_eq!(summary.missing_marked, 1);
    let present = track_paths(&db, true);
    assert_eq!(present.len(), 1);
    assert!(present[0].ends_with("long.wav"));
}

#[test]
fn test_folder_cover_front_png_and_toggle() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(&root_path).unwrap();
    create_valid_wav(&root_path.join("song.wav"), 4000);
    // Nombre en mayúsculas: debe reconocerse sin distinguir mayúsculas.
    create_test_image(&root_path.join("Front.PNG"), 64, 64, 0, 0, 255);

    let artwork_of = |settings: &Settings| -> Option<i64> {
        let db = Db::open_in_memory().unwrap();
        let root = local_root(&db, &root_path);
        scan_with(&db, &root, &cache_dir, settings);
        db.read(|conn| {
            Ok(conn.query_row("SELECT artwork_id FROM track;", [], |r| {
                r.get::<_, Option<i64>>(0)
            })?)
        })
        .unwrap()
    };

    assert!(
        artwork_of(&Settings::default()).is_some(),
        "useFolderCovers activo: usa Front.PNG"
    );
    let off = Settings {
        use_folder_covers: false,
        ..Settings::default()
    };
    assert!(
        artwork_of(&off).is_none(),
        "useFolderCovers desactivado: sin portada de carpeta"
    );
}

#[test]
fn test_sort_tags_are_written_read_and_stored() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(&root_path).unwrap();

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("tone.flac");
    let song = root_path.join("tone.flac");
    fs::copy(&fixture, &song).unwrap();

    let patch = TrackPatch {
        title: Some(Some("The Song".into())),
        artist: Some(Some("Beta; Alfa".into())),
        album: Some(Some("An Album".into())),
        album_artist: Some(Some("The Band".into())),
        genre: Some(Some("Rock/Pop".into())),
        title_sort: Some(Some("Song, The".into())),
        artist_sort: Some(Some("Beta, A".into())),
        album_sort: Some(Some("Album, An".into())),
        album_artist_sort: Some(Some("Band, The".into())),
        ..TrackPatch::default()
    };
    crate::library::tags::write_tags_to_file(&song, &patch, None).unwrap();

    // Lectura directa con lofty.
    let meta = crate::library::tags::read_audio_metadata(&song).unwrap();
    assert_eq!(meta.title_sort.as_deref(), Some("Song, The"));
    assert_eq!(meta.artist_sort.as_deref(), Some("Beta, A"));
    assert_eq!(meta.album_sort.as_deref(), Some("Album, An"));
    assert_eq!(meta.album_artist_sort.as_deref(), Some("Band, The"));

    // Escaneo: columnas *_sort y artistas/géneros normalizados con los separadores de Settings.
    let db = Db::open_in_memory().unwrap();
    let root = local_root(&db, &root_path);
    scan_with(&db, &root, &cache_dir, &Settings::default());
    let sorts: (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = db
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT title_sort, artist_sort, album_sort, album_artist_sort FROM track;",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?)
        })
        .unwrap();
    assert_eq!(sorts.0.as_deref(), Some("Song, The"));
    assert_eq!(sorts.1.as_deref(), Some("Beta, A"));
    assert_eq!(sorts.2.as_deref(), Some("Album, An"));
    assert_eq!(sorts.3.as_deref(), Some("Band, The"));

    let (mains, genres): (i64, i64) = db
        .read(|conn| {
            let mains = conn.query_row(
                "SELECT COUNT(*) FROM track_artist WHERE role = 'main';",
                [],
                |r| r.get(0),
            )?;
            let genres = conn.query_row("SELECT COUNT(*) FROM track_genre;", [], |r| r.get(0))?;
            Ok((mains, genres))
        })
        .unwrap();
    assert_eq!(mains, 2, "«Beta; Alfa» se separa por ';'");
    assert_eq!(genres, 2, "«Rock/Pop» se separa por '/'");

    // Separadores explícitos distintos: «Beta; Alfa» ya no se parte.
    let no_split = Settings {
        artist_separators: vec![" & ".into()],
        genre_separators: Vec::new(),
        ..Settings::default()
    };
    let db2 = Db::open_in_memory().unwrap();
    let root2 = local_root(&db2, &root_path);
    scan_with(&db2, &root2, &cache_dir, &no_split);
    let mains2: i64 = db2
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM track_artist WHERE role = 'main';",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(mains2, 1);
}

#[test]
fn test_rescan_unchanged_library_does_not_modify_rows() {
    let temp_dir = TempDir::new();
    let root_path = temp_dir.path().join("music");
    let cache_dir = temp_dir.path().join("cache");
    fs::create_dir_all(root_path.join("sub")).unwrap();
    create_valid_wav(&root_path.join("a.wav"), 8000);
    create_valid_wav(&root_path.join("sub/b.wav"), 8000);
    create_test_image(&root_path.join("cover.jpg"), 32, 32, 10, 20, 30);

    let db = Db::open_in_memory().unwrap();
    let root = local_root(&db, &root_path);
    let settings = Settings {
        library_excluded_paths: vec![scanner::normalize_path(&root_path.join("nothing"))],
        min_track_duration_s: 0,
        ..Settings::default()
    };
    let first = scan_with(&db, &root, &cache_dir, &settings);
    assert_eq!(first.processed, 2);

    // Triggers temporales que cuentan cualquier escritura en las tablas de pistas.
    db.write(|conn| {
        conn.execute_batch(
            "CREATE TEMP TABLE _chg (n INTEGER);
             CREATE TEMP TRIGGER _t_ins AFTER INSERT ON track BEGIN INSERT INTO _chg VALUES (1); END;
             CREATE TEMP TRIGGER _t_upd AFTER UPDATE ON track BEGIN INSERT INTO _chg VALUES (1); END;
             CREATE TEMP TRIGGER _t_del AFTER DELETE ON track BEGIN INSERT INTO _chg VALUES (1); END;
             CREATE TEMP TRIGGER _a_ins AFTER INSERT ON track_artist BEGIN INSERT INTO _chg VALUES (1); END;
             CREATE TEMP TRIGGER _a_del AFTER DELETE ON track_artist BEGIN INSERT INTO _chg VALUES (1); END;
             CREATE TEMP TRIGGER _g_ins AFTER INSERT ON track_genre BEGIN INSERT INTO _chg VALUES (1); END;
             CREATE TEMP TRIGGER _g_del AFTER DELETE ON track_genre BEGIN INSERT INTO _chg VALUES (1); END;",
        )?;
        Ok(())
    })
    .unwrap();
    let second = scan_with(&db, &root, &cache_dir, &settings);
    let writes: i64 = db
        .write(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM _chg;", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(second.processed, 0);
    assert_eq!(second.skipped_unchanged, 2);
    assert_eq!(second.missing_marked, 0);
    assert_eq!(
        writes, 0,
        "un reescaneo sin cambios no escribe ninguna fila"
    );
}
