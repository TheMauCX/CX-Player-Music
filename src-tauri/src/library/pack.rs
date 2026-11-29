//! Paquete de biblioteca: un ZIP portable con la música de una carpeta, sus metadatos de usuario
//! (favoritos, notas, etiquetas, enlaces, letras, playlists) y las imágenes propias de álbumes y
//! artistas. Todas las rutas del manifiesto son relativas a la carpeta de música.
//!
//! Estructura del ZIP:
//! - `cx-library.json`: manifiesto (`PackManifest`)
//! - `music/...`: archivos de audio, letras `.lrc`/`.txt` e imágenes de carpeta
//! - `covers/...`: imágenes propias de álbumes y artistas

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::db::backup::{self, BackupDocument, BackupPlaylist, BackupTrackMeta};
use crate::db::{repo_tracks, Db};
use crate::error::{AppError, AppResult};
use crate::library::covers::process_cover_image;
use crate::library::scanner::{self, normalize_path};
use crate::library::tags::SUPPORTED_AUDIO_EXTENSIONS;
use crate::state::{LibraryScanEvent, RootKind, Settings};

/// Identificador del formato dentro del manifiesto.
pub const PACK_FORMAT: &str = "cx-library-pack";
/// Versión actual del manifiesto.
pub const PACK_VERSION: u32 = 1;
/// Nombre del manifiesto dentro del ZIP.
pub const MANIFEST_NAME: &str = "cx-library.json";
const MUSIC_DIR: &str = "music";
const COVERS_DIR: &str = "covers";

/// Extensiones no musicales que acompañan a la música: letras e imágenes de carpeta.
const SIDECAR_EXTENSIONS: &[&str] = &["lrc", "txt", "jpg", "jpeg", "png", "webp"];

/// Imagen propia de un álbum o artista guardada en `covers/`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PackCover {
    pub name: String,
    pub file: String,
}

/// Manifiesto del paquete.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackManifest {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub exported_at: i64,
    pub tracks_meta: BTreeMap<String, BackupTrackMeta>,
    pub playlists: Vec<BackupPlaylist>,
    pub album_covers: Vec<PackCover>,
    pub artist_covers: Vec<PackCover>,
}

/// Resumen de una exportación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackExportSummary {
    pub files: usize,
    pub album_covers: usize,
    pub artist_covers: usize,
}

/// Resumen de una importación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackImportSummary {
    pub root_id: i64,
    pub root_path: String,
    pub updated_tracks: usize,
    pub imported_playlists: usize,
    pub album_covers: usize,
    pub artist_covers: usize,
}

/// Limita la frecuencia de las notificaciones de progreso (máx. ~10 Hz) y siempre notifica el final.
struct Throttle {
    last: Instant,
}

impl Throttle {
    fn new() -> Self {
        Self {
            last: Instant::now() - Duration::from_secs(1),
        }
    }

    fn ready(&mut self, force: bool) -> bool {
        if force || self.last.elapsed() >= Duration::from_millis(100) {
            self.last = Instant::now();
            true
        } else {
            false
        }
    }
}

fn zip_err(e: zip::result::ZipError) -> AppError {
    AppError::Io(format!("Error de ZIP: {e}"))
}

/// Ruta de `path` relativa a `root` (ambas normalizadas con `/`), o `None` si no está dentro.
fn relative_to_root(path: &str, root: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let root = root.replace('\\', "/");
    let root = root.trim_end_matches('/');
    let rest = path.strip_prefix(root)?.strip_prefix('/')?;
    Some(rest.to_string())
}

fn is_packable(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|ext| {
            SUPPORTED_AUDIO_EXTENSIONS.contains(&ext.as_str())
                || SIDECAR_EXTENSIONS.contains(&ext.as_str())
        })
}

/// Copia `reader` a `writer` en bloques notificando los bytes copiados.
fn copy_with_progress<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    mut on_bytes: impl FnMut(u64),
) -> std::io::Result<()> {
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        writer.write_all(&buf[..n])?;
        on_bytes(n as u64);
    }
}

/// Exporta la raíz `root_id` a un ZIP en `target`.
///
/// `progress(done_bytes, total_bytes, archivo_actual)` se invoca con frecuencia limitada.
pub fn export_pack(
    db: &Db,
    root_id: i64,
    target: &Path,
    progress: &dyn Fn(u64, u64, &str),
) -> AppResult<PackExportSummary> {
    let roots = db.read(repo_tracks::list_roots)?;
    let root = roots
        .into_iter()
        .find(|r| r.id == root_id)
        .ok_or_else(|| AppError::NotFound(format!("Root with id {root_id} not found")))?;
    let root_dir = PathBuf::from(&root.path);
    if !root_dir.is_dir() {
        return Err(AppError::NotFound(format!(
            "La carpeta {} no existe",
            root.path
        )));
    }

    // 1. Metadatos de usuario de las pistas de esa raíz, con rutas relativas.
    let doc: BackupDocument = db.read(|c| backup::build_backup_document(c, Some(root_id)))?;
    let mut tracks_meta = BTreeMap::new();
    for (path, meta) in doc.tracks_meta {
        if let Some(rel) = relative_to_root(&path, &root.path) {
            tracks_meta.insert(rel, meta);
        }
    }
    let mut playlists = Vec::new();
    for mut pl in doc.playlists {
        let is_smart = pl.rules_json.is_some();
        pl.track_paths = pl
            .track_paths
            .iter()
            .filter_map(|p| relative_to_root(p, &root.path))
            .collect();
        if is_smart || !pl.track_paths.is_empty() {
            playlists.push(pl);
        }
    }

    // 2. Imágenes propias de álbumes y artistas.
    let album_rows = db.read(|c| repo_tracks::list_album_covers_for_root(c, root_id))?;
    let artist_rows = db.read(|c| repo_tracks::list_artist_covers_for_root(c, root_id))?;
    let mut cover_files: Vec<(String, PathBuf)> = Vec::new();
    let mut album_covers = Vec::new();
    for (i, (name, cache_path)) in album_rows.into_iter().enumerate() {
        let file = format!("album_{i}.jpg");
        cover_files.push((file.clone(), PathBuf::from(cache_path)));
        album_covers.push(PackCover { name, file });
    }
    let mut artist_covers = Vec::new();
    for (i, (name, cache_path)) in artist_rows.into_iter().enumerate() {
        let file = format!("artist_{i}.jpg");
        cover_files.push((file.clone(), PathBuf::from(cache_path)));
        artist_covers.push(PackCover { name, file });
    }

    // 3. Archivos a empaquetar.
    let mut files: Vec<(PathBuf, String, u64)> = Vec::new();
    for entry in WalkDir::new(&root_dir).follow_links(false) {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_file() || !is_packable(entry.path()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(&root_dir) else {
            continue;
        };
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        files.push((entry.path().to_path_buf(), normalize_path(rel), size));
    }
    let total: u64 = files.iter().map(|f| f.2).sum::<u64>().max(1);

    let manifest = PackManifest {
        format: PACK_FORMAT.to_string(),
        version: PACK_VERSION,
        name: root_dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Biblioteca".to_string()),
        exported_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
        tracks_meta,
        playlists,
        album_covers,
        artist_covers,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| AppError::Internal(format!("No se pudo serializar el manifiesto: {e}")))?;

    // 4. Escritura del ZIP (audio sin recomprimir: ya está comprimido).
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let mut zip = ZipWriter::new(File::create(target)?);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file(MANIFEST_NAME, deflated).map_err(zip_err)?;
    zip.write_all(&manifest_json)?;

    let mut done: u64 = 0;
    let mut throttle = Throttle::new();
    for (path, rel, size) in &files {
        let options = stored.large_file(*size >= u64::from(u32::MAX));
        zip.start_file(format!("{MUSIC_DIR}/{rel}"), options)
            .map_err(zip_err)?;
        let mut input = File::open(path)?;
        copy_with_progress(&mut input, &mut zip, |n| {
            done += n;
            if throttle.ready(false) {
                progress(done, total, rel);
            }
        })?;
    }

    for (file, cache_path) in &cover_files {
        if let Ok(bytes) = fs::read(cache_path) {
            zip.start_file(format!("{COVERS_DIR}/{file}"), stored)
                .map_err(zip_err)?;
            zip.write_all(&bytes)?;
        }
    }

    zip.finish().map_err(zip_err)?;
    progress(total, total, "");

    Ok(PackExportSummary {
        files: files.len(),
        album_covers: manifest.album_covers.len(),
        artist_covers: manifest.artist_covers.len(),
    })
}

/// Lee y valida el manifiesto de un paquete sin extraerlo.
pub fn read_manifest(pack_path: &Path) -> AppResult<PackManifest> {
    let mut archive = ZipArchive::new(File::open(pack_path)?).map_err(zip_err)?;
    let mut entry = archive.by_name(MANIFEST_NAME).map_err(|_| {
        AppError::InvalidInput("El archivo no es un paquete de biblioteca de CX Player".into())
    })?;
    let mut raw = String::new();
    entry.read_to_string(&mut raw)?;
    let manifest: PackManifest = serde_json::from_str(&raw)
        .map_err(|e| AppError::InvalidInput(format!("Manifiesto inválido: {e}")))?;
    if manifest.format != PACK_FORMAT || manifest.version > PACK_VERSION {
        return Err(AppError::InvalidInput(
            "Formato o versión de paquete no compatible".into(),
        ));
    }
    Ok(manifest)
}

/// Importa `pack_path` extrayéndolo en `dest_dir`, registra `dest_dir/music` como biblioteca local,
/// la escanea y restaura metadatos de usuario e imágenes de álbumes y artistas.
///
/// `progress(done_bytes, total_bytes, archivo_actual)` cubre la extracción;
/// `on_scan` recibe los eventos del escáner.
pub fn import_pack(
    db: &Db,
    pack_path: &Path,
    dest_dir: &Path,
    cache_dir: &Path,
    cancel: Arc<AtomicBool>,
    progress: &dyn Fn(u64, u64, &str),
    on_scan: impl Fn(LibraryScanEvent) + Send + Sync + 'static,
) -> AppResult<PackImportSummary> {
    let manifest = read_manifest(pack_path)?;
    let mut archive = ZipArchive::new(File::open(pack_path)?).map_err(zip_err)?;

    // 1. Extracción segura (sin salir de `dest_dir`) y reanudable (omite archivos ya completos).
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        if let Ok(e) = archive.by_index_raw(i) {
            total += e.size();
        }
    }
    let total = total.max(1);
    let mut done: u64 = 0;
    let mut throttle = Throttle::new();
    fs::create_dir_all(dest_dir)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(zip_err)?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let is_music = rel.starts_with(MUSIC_DIR);
        let is_cover = rel.starts_with(COVERS_DIR);
        if entry.is_dir() || !(is_music || is_cover) {
            continue;
        }
        let out_path = dest_dir.join(&rel);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let label = rel.to_string_lossy().to_string();
        let size = entry.size();
        if out_path
            .metadata()
            .map(|m| m.len() == size)
            .unwrap_or(false)
        {
            done += size;
            continue;
        }
        let mut out = File::create(&out_path)?;
        copy_with_progress(&mut entry, &mut out, |n| {
            done += n;
            if throttle.ready(false) {
                progress(done, total, &label);
            }
        })?;
    }
    progress(total, total, "");

    // 2. Registro y escaneo de la carpeta de música.
    let music_dir = dest_dir.join(MUSIC_DIR);
    let music_path = music_dir.to_string_lossy().to_string();
    let existing = db.read(repo_tracks::list_roots)?;
    let root = match existing
        .into_iter()
        .find(|r| normalize_path(Path::new(&r.path)) == normalize_path(&music_dir))
    {
        Some(root) => root,
        None => db.write(|c| repo_tracks::add_root(c, &music_path, RootKind::Local))?,
    };
    scanner::scan_root(db, &root, cache_dir, cancel, on_scan)?;

    // 3. Metadatos de usuario y playlists, con rutas absolutas de la nueva ubicación.
    let root_norm = normalize_path(&music_dir);
    let abs = |rel: &str| format!("{}/{}", root_norm.trim_end_matches('/'), rel);
    let doc = BackupDocument {
        version: 2,
        exported_at: manifest.exported_at,
        settings: Settings::default(),
        roots: Vec::new(),
        tracks_meta: manifest
            .tracks_meta
            .iter()
            .map(|(rel, meta)| (abs(rel), meta.clone()))
            .collect(),
        playlists: manifest
            .playlists
            .iter()
            .map(|pl| BackupPlaylist {
                track_paths: pl.track_paths.iter().map(|p| abs(p)).collect(),
                ..pl.clone()
            })
            .collect(),
    };
    let restored = db.write(|c| backup::apply_backup_document(c, &doc, false))?;

    // 4. Imágenes propias de álbumes y artistas.
    let covers_dir = dest_dir.join(COVERS_DIR);
    let mut album_count = 0;
    for cover in &manifest.album_covers {
        if let Some(id) = ingest_cover_file(db, &covers_dir.join(&cover.file), cache_dir) {
            db.write(|c| repo_tracks::set_album_cover(c, &cover.name, id))?;
            album_count += 1;
        }
    }
    let mut artist_count = 0;
    for cover in &manifest.artist_covers {
        if let Some(id) = ingest_cover_file(db, &covers_dir.join(&cover.file), cache_dir) {
            db.write(|c| repo_tracks::set_artist_cover(c, &cover.name, id))?;
            artist_count += 1;
        }
    }
    let _ = fs::remove_dir_all(&covers_dir);

    Ok(PackImportSummary {
        root_id: root.id,
        root_path: music_path,
        updated_tracks: restored.updated_tracks,
        imported_playlists: restored.imported_playlists,
        album_covers: album_count,
        artist_covers: artist_count,
    })
}

/// Procesa una imagen extraída y la registra en `artwork`, devolviendo su id.
fn ingest_cover_file(db: &Db, path: &Path, cache_dir: &Path) -> Option<i64> {
    let bytes = fs::read(path).ok()?;
    let processed = process_cover_image(&bytes, cache_dir).ok()?;
    db.write(|c| {
        repo_tracks::upsert_artwork(
            c,
            &processed.hash,
            &processed.cache_path,
            processed.dominant_color.as_deref(),
        )
    })
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::repo_playlists;
    use crate::state::TracksQueryParams;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cx_pack_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn scan(db: &Db, root: &crate::state::Root, cache: &Path) {
        scanner::scan_root(db, root, cache, Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
    }

    #[test]
    fn export_then_import_restores_music_metadata_and_own_covers() {
        // --- Biblioteca de origen con dos FLAC (uno con portada incrustada) y una letra .lrc ---
        let src = temp_dir("src");
        let music = src.join("Mi Musica").join("Album Uno");
        fs::create_dir_all(&music).unwrap();
        fs::copy(fixtures().join("tagged.flac"), music.join("Tema FLAC.flac")).unwrap();
        fs::copy(fixtures().join("tone.flac"), music.join("tone.flac")).unwrap();
        fs::write(music.join("tone.lrc"), "[00:00.50] hola").unwrap();
        let cache_a = temp_dir("cache_a");

        let db_a = Db::open_in_memory().unwrap();
        let root_a = db_a
            .write(|c| {
                repo_tracks::add_root(c, &src.join("Mi Musica").to_string_lossy(), RootKind::Local)
            })
            .unwrap();
        scan(&db_a, &root_a, &cache_a);

        let tracks = db_a
            .read(|c| {
                repo_tracks::tracks_query(
                    c,
                    &TracksQueryParams {
                        offset: 0,
                        limit: 10,
                        ..Default::default()
                    },
                )
            })
            .unwrap()
            .items;
        assert_eq!(tracks.len(), 2);
        let fav = tracks
            .iter()
            .find(|t| t.title.as_deref() == Some("Tema FLAC"))
            .unwrap();

        // Metadatos de usuario: favorito, playlist, portada de álbum y de artista propias.
        db_a.write(|c| repo_tracks::set_track_favorite(c, fav.id, true))
            .unwrap();
        db_a.write(|c| {
            let pl = repo_playlists::create_playlist(c, "Mi lista", None)?;
            repo_playlists::add_tracks_to_playlist(c, pl.id, &[fav.id])
        })
        .unwrap();
        let cover_png = fixtures().join("tagged.flac"); // se usa su portada incrustada vía tags
        let meta = crate::library::tags::read_audio_metadata(&cover_png).unwrap();
        let processed = process_cover_image(&meta.embedded_picture.unwrap(), &cache_a).unwrap();
        let art_id = db_a
            .write(|c| repo_tracks::upsert_artwork(c, &processed.hash, &processed.cache_path, None))
            .unwrap();
        db_a.write(|c| repo_tracks::set_album_cover(c, "CX's Originals", art_id))
            .unwrap();
        db_a.write(|c| repo_tracks::set_artist_cover(c, "MauCX", art_id))
            .unwrap();

        // --- Exportación ---
        let zip_path = src.join("paquete.cxpack");
        let summary = export_pack(&db_a, root_a.id, &zip_path, &|_, _, _| {}).unwrap();
        assert_eq!(summary.files, 3, "2 FLAC + 1 .lrc");
        assert_eq!(summary.album_covers, 1);
        assert_eq!(summary.artist_covers, 1);
        let manifest = read_manifest(&zip_path).unwrap();
        assert!(manifest
            .tracks_meta
            .keys()
            .all(|k| !k.contains(':') && !k.starts_with('/')));

        // --- Importación en una base de datos y carpeta nuevas ---
        let dest = temp_dir("dest");
        let cache_b = temp_dir("cache_b");
        let db_b = Db::open_in_memory().unwrap();
        let result = import_pack(
            &db_b,
            &zip_path,
            &dest,
            &cache_b,
            Arc::new(AtomicBool::new(false)),
            &|_, _, _| {},
            |_| {},
        )
        .unwrap();
        assert_eq!(result.album_covers, 1);
        assert_eq!(result.artist_covers, 1);
        assert!(dest
            .join("music")
            .join("Album Uno")
            .join("tone.lrc")
            .is_file());

        let imported = db_b
            .read(|c| {
                repo_tracks::tracks_query(
                    c,
                    &TracksQueryParams {
                        offset: 0,
                        limit: 10,
                        ..Default::default()
                    },
                )
            })
            .unwrap()
            .items;
        assert_eq!(imported.len(), 2);
        let fav_b = imported
            .iter()
            .find(|t| t.title.as_deref() == Some("Tema FLAC"))
            .unwrap();
        assert!(fav_b.favorite, "el favorito debe restaurarse");

        let playlists = db_b.read(repo_playlists::list_playlists).unwrap();
        assert_eq!(playlists.len(), 1);
        assert_eq!(playlists[0].name, "Mi lista");

        let albums = db_b.read(repo_tracks::list_albums).unwrap();
        let album = albums.iter().find(|a| a.album == "CX's Originals").unwrap();
        assert!(album.artwork_path.is_some());
        let artists = db_b.read(repo_tracks::list_artists).unwrap();
        let artist = artists.iter().find(|a| a.artist == "MauCX").unwrap();
        assert!(
            artist.artwork_path.is_some(),
            "la imagen del artista viaja en el paquete"
        );

        // Un archivo que no es paquete se rechaza con un error claro.
        assert!(read_manifest(&fixtures().join("tone.flac")).is_err());

        for d in [&src, &dest, &cache_a, &cache_b] {
            let _ = fs::remove_dir_all(d);
        }
    }
}
