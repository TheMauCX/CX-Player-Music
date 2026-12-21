//! Extracción y caché de portadas de álbumes.

use std::fs;
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

use crate::error::{AppError, AppResult};

/// Resultado del procesamiento y deduplicación de una portada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessedCover {
    pub hash: String,
    pub cache_path: String,
    pub dominant_color: Option<String>,
}

/// Nombres estándar de archivos de portada en el directorio del álbum.
const COVER_FILENAMES: &[&str] = &[
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "cover.webp",
    "folder.jpg",
    "folder.jpeg",
    "folder.png",
    "folder.webp",
    "front.jpg",
    "front.jpeg",
    "front.png",
    "front.webp",
];

/// Busca un archivo de portada externo (`cover`, `folder` o `front`; `.jpg`/`.jpeg`/`.png`/`.webp`,
/// sin distinguir mayúsculas) en el directorio especificado.
pub fn find_external_cover(dir: &Path) -> Option<PathBuf> {
    // 1. Comprobación directa rápida
    for name in COVER_FILENAMES {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    // 2. Comprobación insensible a mayúsculas/minúsculas para sistemas de archivos case-sensitive
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(ft) = entry.file_type() {
                if ft.is_file() {
                    let fname = entry.file_name().to_string_lossy().to_lowercase();
                    if COVER_FILENAMES.contains(&fname.as_str()) {
                        return Some(entry.path());
                    }
                }
            }
        }
    }

    None
}

/// Calcula el hash SHA-1 de un buffer de bytes en formato hexadecimal minúscula (40 caracteres).
pub fn compute_sha1(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Calcula el color dominante medio `#RRGGBB` de una imagen.
pub fn calculate_dominant_color(img: &image::DynamicImage) -> Option<String> {
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let count = (w as u64) * (h as u64);
    if count == 0 {
        return None;
    }

    let mut r_total: u64 = 0;
    let mut g_total: u64 = 0;
    let mut b_total: u64 = 0;

    for pixel in rgb.pixels() {
        r_total += pixel[0] as u64;
        g_total += pixel[1] as u64;
        b_total += pixel[2] as u64;
    }

    let r_avg = (r_total / count) as u8;
    let g_avg = (g_total / count) as u8;
    let b_avg = (b_total / count) as u8;

    Some(format!("#{r_avg:02X}{g_avg:02X}{b_avg:02X}"))
}

/// Procesa una imagen de portada: deduplica por hash SHA-1, genera miniatura de 256px
/// en la carpeta de caché y calcula el color dominante medio en formato hexadecimal.
pub fn process_cover_image(raw_bytes: &[u8], cache_dir: &Path) -> AppResult<ProcessedCover> {
    if raw_bytes.is_empty() {
        return Err(AppError::InvalidInput(
            "Cover image bytes are empty".to_string(),
        ));
    }

    let hash = compute_sha1(raw_bytes);
    let thumb_filename = format!("{hash}.jpg");
    let thumb_path = cache_dir.join(&thumb_filename);

    if thumb_path.is_file() {
        // La miniatura ya existe en la caché. Calculamos el color dominante desde ella.
        let dominant_color = image::open(&thumb_path)
            .ok()
            .and_then(|img| calculate_dominant_color(&img));

        return Ok(ProcessedCover {
            hash,
            cache_path: thumb_path.to_string_lossy().to_string(),
            dominant_color,
        });
    }

    // Decodificar imagen desde memoria
    let img = image::load_from_memory(raw_bytes)
        .map_err(|e| AppError::Tag(format!("Failed to decode cover image: {e}")))?;

    // Generar portada nítida preservando relación de aspecto (máximo 1000x1000 para modo inmersivo)
    let thumb = img.thumbnail(1000, 1000);
    let dominant_color = calculate_dominant_color(&thumb);

    // Asegurar directorio de caché
    fs::create_dir_all(cache_dir)?;

    // Guardado atómico con archivo temporal para evitar colisiones entre hilos
    let pid = std::process::id();
    let thread_str: String = format!("{:?}", std::thread::current().id())
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let tmp_path = cache_dir.join(format!("{hash}.{pid}.{thread_str}.tmp.jpg"));

    thumb
        .save_with_format(&tmp_path, image::ImageFormat::Jpeg)
        .map_err(|e| AppError::Io(format!("Failed to save thumbnail: {e}")))?;

    if fs::rename(&tmp_path, &thumb_path).is_err() {
        // Si el archivo ya existía (creado concurrentemente por otro hilo), eliminamos el temporal
        let _ = fs::remove_file(&tmp_path);
    }

    Ok(ProcessedCover {
        hash,
        cache_path: thumb_path.to_string_lossy().to_string(),
        dominant_color,
    })
}

/// Clave en `kv` que marca que la reparación de portadas de pistas ya se ejecutó.
const COVER_REPAIR_KEY: &str = "cover_repair_v1";

/// Restaura la portada de cada pista local desde la imagen incrustada en su archivo cuando difiere
/// de la guardada en la base de datos. Devuelve cuántas pistas se corrigieron.
///
/// Repara el efecto de haber aplicado una portada de álbum/artista a todas sus pistas: cada pista
/// recupera su propia portada. Las pistas sin imagen incrustada no se tocan.
pub fn repair_track_covers(db: &crate::db::Db, cache_dir: &Path) -> AppResult<usize> {
    use crate::db::repo_tracks;

    let rows: Vec<(i64, String, Option<String>)> = db.read(|conn| {
        let mut stmt = conn.prepare(
            r#"
            SELECT t.id, t.path, a.hash
            FROM track t
            JOIN root r ON r.id = t.root_id
            LEFT JOIN artwork a ON a.id = t.artwork_id
            WHERE t.missing = 0 AND r.kind = 'local';
            "#,
        )?;
        let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(row?);
        }
        Ok(out)
    })?;

    let mut fixes: Vec<(i64, ProcessedCover)> = Vec::new();
    for (id, path, current_hash) in rows {
        let Ok(meta) = crate::library::tags::read_audio_metadata(Path::new(&path)) else {
            continue;
        };
        let Some(bytes) = meta.embedded_picture else {
            continue;
        };
        if current_hash.as_deref() == Some(compute_sha1(&bytes).as_str()) {
            continue;
        }
        if let Ok(processed) = process_cover_image(&bytes, cache_dir) {
            fixes.push((id, processed));
        }
    }

    let count = fixes.len();
    if count > 0 {
        db.write(|conn| {
            for (id, processed) in &fixes {
                let artwork_id = repo_tracks::upsert_artwork(
                    conn,
                    &processed.hash,
                    &processed.cache_path,
                    processed.dominant_color.as_deref(),
                )?;
                repo_tracks::set_track_artwork(conn, *id, Some(artwork_id))?;
            }
            Ok(())
        })?;
    }
    Ok(count)
}

/// Ejecuta `repair_track_covers` una sola vez por base de datos (marcada en `kv`).
pub fn repair_track_covers_once(db: &crate::db::Db, cache_dir: &Path) {
    use crate::db::repo_tracks;

    let already_done = db
        .read(|conn| repo_tracks::kv_get(conn, COVER_REPAIR_KEY))
        .ok()
        .flatten()
        .is_some();
    if already_done {
        return;
    }
    if repair_track_covers(db, cache_dir).is_ok() {
        let _ = db.write(|conn| repo_tracks::kv_set(conn, COVER_REPAIR_KEY, "1"));
    }
}

#[cfg(test)]
mod repair_tests {
    use super::*;
    use crate::db::{repo_tracks, Db};
    use crate::state::RootKind;

    #[test]
    fn repair_restores_embedded_cover_over_a_wrong_one() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("tagged.flac");
        let cache = std::env::temp_dir().join(format!("cx_repair_{}", std::process::id()));
        fs::create_dir_all(&cache).unwrap();

        let db = Db::open_in_memory().unwrap();
        let root = db
            .write(|c| repo_tracks::add_root(c, "C:/Music", RootKind::Local))
            .unwrap();
        let wrong = db
            .write(|c| repo_tracks::upsert_artwork(c, "wrong", "C:/wrong.jpg", None))
            .unwrap();
        let id = db
            .write(|c| {
                repo_tracks::upsert_track(
                    c,
                    &repo_tracks::TrackUpsert {
                        root_id: root.id,
                        path: fixture.to_string_lossy().to_string(),
                        size: 1,
                        mtime: 1,
                        ctime: None,
                        title: Some("T".into()),
                        artist: None,
                        album: None,
                        album_artist: None,
                        track_no: None,
                        disc_no: None,
                        year: None,
                        genre: None,
                        duration_ms: Some(1000),
                        sample_rate: None,
                        bitrate: None,
                        codec: None,
                        artwork_id: Some(wrong),
                        replaygain_db: None,
                        waveform: None,
                    },
                )
            })
            .unwrap();

        let fixed = repair_track_covers(&db, &cache).unwrap();
        assert_eq!(fixed, 1);
        let detail = db.read(|c| repo_tracks::get_track_detail(c, id)).unwrap();
        assert_ne!(detail.artwork_path.as_deref(), Some("C:/wrong.jpg"));
        assert!(detail.artwork_path.is_some());

        // Segunda pasada: ya coincide, no hay nada que corregir.
        assert_eq!(repair_track_covers(&db, &cache).unwrap(), 0);
        let _ = fs::remove_dir_all(&cache);
    }
}
