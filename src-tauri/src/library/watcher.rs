//! Vigilancia de carpetas locales con `notify` y *debounce*.
//!
//! Los eventos del sistema de archivos se agrupan (2 s sin actividad, con un tope de espera para
//! que una ráfaga continua no retrase indefinidamente) y cada lote se procesa en un hilo de
//! trabajo propio por la ruta incremental del escáner ([`scanner::reconcile_paths`]): altas y
//! modificaciones se reindexan; las bajas marcan `missing = 1` y nunca borran filas.
//!
//! Solo se vigilan raíces [`RootKind::Local`]; las de Drive siguen con el reescaneo periódico.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, RecvTimeoutError, Sender};
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::library::scanner::{self, fold_case, normalize_path, ScanFilter};
use crate::state::{LibraryWatchEvent, Root, RootKind, Settings};

/// Ventana de *debounce* por defecto (contrato `library://watch`).
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_secs(2);

/// Múltiplo del *debounce* tras el cual un lote se procesa aunque sigan llegando eventos.
const MAX_WAIT_FACTOR: u32 = 5;

/// Mensajes del *callback* de `notify` (y de `stop`) hacia el hilo de trabajo.
enum Msg {
    /// Rutas afectadas. `walk_dirs` indica si una carpeta existente debe recorrerse entera
    /// (alta o renombrado) o ignorarse (simple modificación de su contenido).
    Paths {
        paths: Vec<PathBuf>,
        walk_dirs: bool,
    },
    Stop,
}

/// Raíz vigilada con su prefijo normalizado para asignar rutas a raíces.
struct WatchedRoot {
    root: Root,
    /// Ruta normalizada (`/`), sin barra final y con mayúsculas plegadas en Windows.
    prefix: String,
}

/// Vigilante de carpetas de la biblioteca. Se detiene con [`LibraryWatcher::stop`] o al soltarlo.
pub struct LibraryWatcher {
    watcher: Option<RecommendedWatcher>,
    tx: Sender<Msg>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    watched: Vec<i64>,
}

impl LibraryWatcher {
    /// Arranca la vigilancia de las raíces locales de `roots`.
    ///
    /// No bloquea: el procesamiento ocurre en un hilo propio y `on_change` se invoca desde él, una
    /// vez por raíz y lote con cambios. Esta variante no extrae portadas (no conoce la caché
    /// `cxcover://`); para indexar con portadas usa [`LibraryWatcher::start_with_cache_dir`].
    pub fn start(
        db: Arc<Db>,
        roots: Vec<Root>,
        settings: Settings,
        on_change: impl Fn(LibraryWatchEvent) + Send + 'static,
    ) -> AppResult<LibraryWatcher> {
        Self::start_inner(db, roots, settings, None, DEFAULT_DEBOUNCE, on_change)
    }

    /// Como [`LibraryWatcher::start`], pero extrayendo portadas hacia `cache_dir`.
    pub fn start_with_cache_dir(
        db: Arc<Db>,
        roots: Vec<Root>,
        settings: Settings,
        cache_dir: PathBuf,
        on_change: impl Fn(LibraryWatchEvent) + Send + 'static,
    ) -> AppResult<LibraryWatcher> {
        Self::start_inner(
            db,
            roots,
            settings,
            Some(cache_dir),
            DEFAULT_DEBOUNCE,
            on_change,
        )
    }

    /// Identificadores de las raíces que se están vigilando realmente.
    pub fn watched_root_ids(&self) -> &[i64] {
        &self.watched
    }

    pub(crate) fn start_inner(
        db: Arc<Db>,
        roots: Vec<Root>,
        settings: Settings,
        cache_dir: Option<PathBuf>,
        debounce: Duration,
        on_change: impl Fn(LibraryWatchEvent) + Send + 'static,
    ) -> AppResult<LibraryWatcher> {
        let (tx, rx) = unbounded::<Msg>();

        let handler_tx = tx.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else { return };
            let walk_dirs = match event.kind {
                EventKind::Access(_) => return,
                EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_)) => true,
                _ => false,
            };
            if !event.paths.is_empty() {
                let _ = handler_tx.send(Msg::Paths {
                    paths: event.paths,
                    walk_dirs,
                });
            }
        })
        .map_err(|e| {
            AppError::Internal(format!("No se pudo crear el vigilante de carpetas: {e}"))
        })?;

        let mut watched = Vec::new();
        let mut watched_roots = Vec::new();
        for root in roots.into_iter().filter(|r| r.kind == RootKind::Local) {
            let path = Path::new(&root.path);
            if !path.is_dir() {
                continue;
            }
            match watcher.watch(path, RecursiveMode::Recursive) {
                Ok(()) => {
                    watched.push(root.id);
                    let prefix = fold_case(normalize_path(path).trim_end_matches('/'));
                    watched_roots.push(WatchedRoot { root, prefix });
                }
                Err(err) => eprintln!("No se pudo vigilar {}: {err}", root.path),
            }
        }

        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("library-watcher".into())
            .spawn(move || {
                worker(
                    &rx,
                    &worker_stop,
                    &db,
                    &watched_roots,
                    &settings,
                    cache_dir.as_deref(),
                    debounce,
                    &on_change,
                );
            })
            .map_err(|e| {
                AppError::Internal(format!("No se pudo lanzar el hilo del vigilante: {e}"))
            })?;

        Ok(LibraryWatcher {
            watcher: Some(watcher),
            tx,
            stop,
            thread: Some(thread),
            watched,
        })
    }

    /// Detiene la vigilancia y espera al hilo de trabajo. Es idempotente; los eventos pendientes
    /// de procesar se descartan.
    pub fn stop(&mut self) {
        // Soltar el vigilante de `notify` corta la entrega de nuevos eventos.
        self.watcher.take();
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Msg::Stop);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LibraryWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `true` para archivos temporales o parciales que no deben indexarse (`.part`, `.tmp`,
/// `.crdownload`…, ocultos con punto, `~$…` y copias de seguridad con `~`).
pub fn is_ignored_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_lowercase();
    if lower.starts_with('.') || lower.starts_with("~$") || lower.ends_with('~') {
        return true;
    }
    const TEMP_EXTENSIONS: [&str; 7] = [
        "part",
        "tmp",
        "temp",
        "crdownload",
        "partial",
        "download",
        "swp",
    ];
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| TEMP_EXTENSIONS.contains(&ext.to_lowercase().as_str()))
}

/// Raíz vigilada que contiene la ruta (la de prefijo más largo si hubiera anidadas).
fn match_root<'a>(roots: &'a [WatchedRoot], path: &Path) -> Option<&'a WatchedRoot> {
    let folded = fold_case(&normalize_path(path));
    roots
        .iter()
        .filter(|r| {
            folded == r.prefix
                || folded
                    .strip_prefix(r.prefix.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|r| r.prefix.len())
}

/// Lote pendiente: por raíz, ruta -> «recorrer si es carpeta».
type Pending = HashMap<i64, HashMap<PathBuf, bool>>;

#[allow(clippy::too_many_arguments)]
fn worker(
    rx: &crossbeam_channel::Receiver<Msg>,
    stop: &AtomicBool,
    db: &Db,
    roots: &[WatchedRoot],
    settings: &Settings,
    cache_dir: Option<&Path>,
    debounce: Duration,
    on_change: &dyn Fn(LibraryWatchEvent),
) {
    let filter = ScanFilter::from_settings(settings);
    let max_wait = debounce.saturating_mul(MAX_WAIT_FACTOR);
    let mut pending: Pending = HashMap::new();
    let mut first_at: Option<Instant> = None;
    let mut last_at = Instant::now();

    loop {
        let received = if pending.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            let deadline = (last_at + debounce).min(first_at.unwrap_or(last_at) + max_wait);
            rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        };

        let mut flush = false;
        match received {
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => flush = true,
            Ok(Msg::Paths { paths, walk_dirs }) => {
                let now = Instant::now();
                for path in paths {
                    if is_ignored_path(&path) || filter.is_excluded(&normalize_path(&path)) {
                        continue;
                    }
                    let Some(root) = match_root(roots, &path) else {
                        continue;
                    };
                    let walk = pending
                        .entry(root.root.id)
                        .or_default()
                        .entry(path)
                        .or_insert(false);
                    *walk |= walk_dirs;
                    first_at.get_or_insert(now);
                    last_at = now;
                }
                if let Some(first) = first_at {
                    flush = now.duration_since(first) >= max_wait;
                }
            }
        }

        if flush && !pending.is_empty() {
            first_at = None;
            process_batch(
                std::mem::take(&mut pending),
                stop,
                db,
                roots,
                settings,
                cache_dir,
                on_change,
            );
            if stop.load(Ordering::SeqCst) {
                return;
            }
        }
    }
}

/// Procesa un lote: una reconciliación y, si hubo cambios, un `LibraryWatchEvent` por raíz.
fn process_batch(
    pending: Pending,
    stop: &AtomicBool,
    db: &Db,
    roots: &[WatchedRoot],
    settings: &Settings,
    cache_dir: Option<&Path>,
    on_change: &dyn Fn(LibraryWatchEvent),
) {
    let mut per_root: Vec<(i64, HashMap<PathBuf, bool>)> = pending.into_iter().collect();
    per_root.sort_by_key(|(id, _)| *id);

    for (root_id, entries) in per_root {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Some(watched) = roots.iter().find(|r| r.root.id == root_id) else {
            continue;
        };
        // Una carpeta existente solo se recorre si fue alta o renombrado; una simple
        // modificación de su contenido ya llega como eventos de sus archivos.
        let mut paths: Vec<PathBuf> = entries
            .into_iter()
            .filter(|(path, walk)| *walk || !path.is_dir())
            .map(|(path, _)| path)
            .collect();
        if paths.is_empty() {
            continue;
        }
        paths.sort();

        match scanner::reconcile_paths(db, &watched.root, &paths, cache_dir, settings) {
            Ok(outcome) if !outcome.is_empty() => on_change(LibraryWatchEvent {
                root_id,
                added: outcome.added,
                updated: outcome.updated,
                removed: outcome.removed,
            }),
            Ok(_) => {}
            Err(err) => eprintln!(
                "Error aplicando cambios de la carpeta {}: {err}",
                watched.root.path
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::AtomicU64;
    use std::sync::mpsc;

    use crate::db::repo_tracks;

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    const TIMEOUT: Duration = Duration::from_secs(30);
    const TEST_DEBOUNCE: Duration = Duration::from_millis(250);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("cx_watch_test_{}_{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_wav(path: &Path, samples: u32) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..samples {
            writer
                .write_sample(((i as f32 * 0.1).sin() * 8000.0) as i16)
                .unwrap();
        }
        writer.finalize().unwrap();
    }

    /// Espera con *timeout* a que se cumpla `cond`, sondeando cada 25 ms.
    fn wait_for(what: &str, cond: impl Fn() -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            if cond() {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("timeout esperando: {what}");
    }

    /// Acumula los eventos recibidos hasta que `done` se cumple (o falla por *timeout*).
    fn collect_until(
        rx: &mpsc::Receiver<LibraryWatchEvent>,
        totals: &mut (usize, usize, usize),
        what: &str,
        done: impl Fn(&(usize, usize, usize)) -> bool,
    ) {
        let deadline = Instant::now() + TIMEOUT;
        while !done(totals) {
            let left = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(ev) => {
                    totals.0 += ev.added;
                    totals.1 += ev.updated;
                    totals.2 += ev.removed;
                }
                Err(_) => panic!("timeout esperando evento: {what} (acumulado {totals:?})"),
            }
        }
    }

    fn setup(
        kind: RootKind,
        dir: &Path,
    ) -> (
        Arc<Db>,
        Root,
        mpsc::Sender<LibraryWatchEvent>,
        mpsc::Receiver<LibraryWatchEvent>,
    ) {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let root = db
            .write(|c| repo_tracks::add_root(c, dir.to_str().unwrap(), kind))
            .unwrap();
        let (tx, rx) = mpsc::channel();
        (db, root, tx, rx)
    }

    fn start(
        db: &Arc<Db>,
        roots: Vec<Root>,
        cache: &Path,
        tx: mpsc::Sender<LibraryWatchEvent>,
    ) -> LibraryWatcher {
        LibraryWatcher::start_inner(
            Arc::clone(db),
            roots,
            Settings::default(),
            Some(cache.to_path_buf()),
            TEST_DEBOUNCE,
            move |ev| {
                let _ = tx.send(ev);
            },
        )
        .unwrap()
    }

    fn track_row(db: &Db, path: &Path) -> Option<(i64, bool)> {
        db.read(|c| {
            match c.query_row(
                "SELECT size, missing FROM track WHERE path = ?1;",
                [normalize_path(path)],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? != 0)),
            ) {
                Ok(v) => Ok(Some(v)),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                Err(e) => Err(e.into()),
            }
        })
        .unwrap()
    }

    #[test]
    fn watcher_detects_create_modify_and_delete() {
        let tmp = TempDir::new();
        let music = tmp.0.join("music");
        fs::create_dir_all(&music).unwrap();
        let (db, root, tx, rx) = setup(RootKind::Local, &music);
        let mut watcher = start(&db, vec![root.clone()], &tmp.0.join("cache"), tx);
        assert_eq!(watcher.watched_root_ids(), &[root.id]);
        let mut totals = (0, 0, 0);

        // Alta.
        let file = music.join("nueva.wav");
        write_wav(&file, 4_000);
        collect_until(&rx, &mut totals, "alta", |t| t.0 >= 1);
        wait_for("pista indexada", || track_row(&db, &file).is_some());

        // Modificación (distinto tamaño para que `mtime` de 1 s no importe).
        write_wav(&file, 12_000);
        let new_size = fs::metadata(&file).unwrap().len() as i64;
        wait_for("pista actualizada", || {
            track_row(&db, &file).is_some_and(|(size, _)| size == new_size)
        });

        // Baja: se marca ausente, nunca se borra.
        fs::remove_file(&file).unwrap();
        collect_until(&rx, &mut totals, "baja", |t| t.2 >= 1);
        assert_eq!(
            track_row(&db, &file).map(|(_, missing)| missing),
            Some(true)
        );
        assert_eq!(totals.0, 1, "una sola pista nueva en toda la prueba");
        assert_eq!(totals.2, 1, "una sola baja");

        watcher.stop();
        watcher.stop(); // idempotente
    }

    #[test]
    fn watcher_marks_a_removed_folder_as_missing() {
        let tmp = TempDir::new();
        let music = tmp.0.join("music");
        let album = music.join("album");
        fs::create_dir_all(&album).unwrap();
        write_wav(&album.join("a.wav"), 4_000);
        write_wav(&album.join("b.wav"), 4_000);
        let (db, root, tx, rx) = setup(RootKind::Local, &music);
        scanner::scan_root(
            &db,
            &root,
            &tmp.0.join("cache"),
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .unwrap();

        let _watcher = start(&db, vec![root.clone()], &tmp.0.join("cache"), tx);
        let mut totals = (0, 0, 0);
        fs::remove_dir_all(&album).unwrap();
        collect_until(&rx, &mut totals, "baja de carpeta", |t| t.2 >= 2);
        let missing: i64 = db
            .read(|c| {
                Ok(
                    c.query_row("SELECT COUNT(*) FROM track WHERE missing = 1;", [], |r| {
                        r.get(0)
                    })?,
                )
            })
            .unwrap();
        assert_eq!(missing, 2);
    }

    #[test]
    fn watcher_ignores_temp_files_and_non_local_roots() {
        let tmp = TempDir::new();
        let music = tmp.0.join("music");
        let drive = tmp.0.join("drive");
        fs::create_dir_all(&music).unwrap();
        fs::create_dir_all(&drive).unwrap();
        let (db, local, tx, rx) = setup(RootKind::Local, &music);
        let drive_root = db
            .write(|c| repo_tracks::add_root(c, drive.to_str().unwrap(), RootKind::Drive))
            .unwrap();
        let watcher = start(
            &db,
            vec![local.clone(), drive_root],
            &tmp.0.join("cache"),
            tx,
        );
        assert_eq!(watcher.watched_root_ids(), &[local.id]);

        write_wav(&drive.join("remota.wav"), 4_000);
        write_wav(&music.join("descarga.wav.part"), 4_000);
        write_wav(&music.join("buena.wav"), 4_000);
        let mut totals = (0, 0, 0);
        collect_until(&rx, &mut totals, "alta de buena.wav", |t| t.0 >= 1);

        let count: i64 = db
            .read(|c| Ok(c.query_row("SELECT COUNT(*) FROM track;", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 1, "solo buena.wav: ni .part ni la raíz de Drive");
    }

    #[test]
    fn dropping_the_watcher_stops_it_cleanly() {
        let tmp = TempDir::new();
        let music = tmp.0.join("music");
        fs::create_dir_all(&music).unwrap();
        let (db, root, tx, rx) = setup(RootKind::Local, &music);
        let watcher = start(&db, vec![root], &tmp.0.join("cache"), tx);

        let started = Instant::now();
        drop(watcher);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "el Drop debe esperar al hilo sin colgarse"
        );

        write_wav(&music.join("tarde.wav"), 4_000);
        assert!(
            rx.recv_timeout(TEST_DEBOUNCE * 4).is_err(),
            "tras soltar el vigilante no debe haber más eventos"
        );
        assert!(track_row(&db, &music.join("tarde.wav")).is_none());
    }

    #[test]
    fn ignored_paths() {
        for name in [
            "a.mp3.part",
            "b.TMP",
            "c.crdownload",
            ".hidden.mp3",
            "~$lock.mp3",
            "d.mp3~",
        ] {
            assert!(is_ignored_path(Path::new(name)), "{name}");
        }
        for name in ["a.mp3", "Mi Canción.flac", "carpeta", "x.opus"] {
            assert!(!is_ignored_path(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn match_root_requires_a_full_folder_prefix() {
        let mk = |id: i64, p: &str| WatchedRoot {
            root: Root {
                id,
                path: p.into(),
                kind: RootKind::Local,
                added_at: 0,
            },
            prefix: fold_case(p),
        };
        let roots = vec![mk(1, "/m/rock"), mk(2, "/m/rock/live")];
        assert_eq!(
            match_root(&roots, Path::new("/m/rock/a.mp3"))
                .unwrap()
                .root
                .id,
            1
        );
        assert_eq!(
            match_root(&roots, Path::new("/m/rock/live/a.mp3"))
                .unwrap()
                .root
                .id,
            2
        );
        assert!(match_root(&roots, Path::new("/m/rock2/a.mp3")).is_none());
    }
}
