//! Lectura y extracción de metadatos de audio con lofty.

use lofty::config::WriteOptions;
use std::path::Path;

use lofty::file::FileType;
use lofty::picture::PictureType;
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::ItemKey;

use crate::error::{AppError, AppResult};
use crate::state::{TrackLink, TrackPatch};

/// Extensiones de audio soportadas por el reproductor.
pub const SUPPORTED_AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "flac", "ogg", "opus", "m4a", "aac", "alac", "aiff", "aif",
];

/// Comprueba si la ruta corresponde a una extensión de audio soportada.
pub fn is_supported_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_AUDIO_EXTENSIONS.iter().any(|&e| e == lower)
        })
        .unwrap_or(false)
}

/// Metadatos extraídos de un archivo de audio.
#[derive(Debug, Clone, Default)]
pub struct AudioMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<i32>,
    pub disc_no: Option<i32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub duration_ms: Option<i64>,
    pub sample_rate: Option<i32>,
    pub bitrate: Option<i32>,
    pub codec: Option<String>,
    pub replaygain_db: Option<f64>,
    pub embedded_picture: Option<Vec<u8>>,
    pub links: Vec<TrackLink>,
    /// Etiquetas de ordenación (`TSOT`/`TITLESORT`, `TSOP`, `TSOA`, `TSO2`, `soaa`…).
    pub title_sort: Option<String>,
    pub artist_sort: Option<String>,
    pub album_sort: Option<String>,
    pub album_artist_sort: Option<String>,
}

/// Claves de lofty de las cuatro etiquetas de ordenación, en el orden
/// título, artista, álbum, artista del álbum.
const SORT_KEYS: [ItemKey; 4] = [
    ItemKey::TrackTitleSortOrder,
    ItemKey::TrackArtistSortOrder,
    ItemKey::AlbumTitleSortOrder,
    ItemKey::AlbumArtistSortOrder,
];

/// Lee una etiqueta de texto recortada y no vacía.
fn trimmed_text(tag: &lofty::tag::Tag, key: &ItemKey) -> Option<String> {
    tag.get_string(key)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn parse_replaygain_db(raw: &str) -> Option<f64> {
    let cleaned = raw
        .trim()
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, 'd' | 'D' | 'b' | 'B'))
        .trim()
        .trim_start_matches('+');
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_r128_gain_db(raw: &str) -> Option<f64> {
    // RFC 7845 §5.2.1: R128_TRACK_GAIN es un entero Q7.8 (1/256 dB) relativo a -23 LUFS.
    // +5.0 dB alinea la referencia EBU R128 (-23 LUFS) con ReplayGain (-18 LUFS).
    let trimmed = raw.trim();
    if let Ok(q78) = trimmed.parse::<i16>() {
        return Some(f64::from(q78) / 256.0 + 5.0);
    }
    parse_replaygain_db(trimmed)
}

fn read_replaygain_from_tag(tag: &lofty::tag::Tag) -> Option<f64> {
    tag.get_string(&ItemKey::ReplayGainTrackGain)
        .or_else(|| tag.get_string(&ItemKey::Unknown("REPLAYGAIN_TRACK_GAIN".to_string())))
        .or_else(|| tag.get_string(&ItemKey::Unknown("replaygain_track_gain".to_string())))
        .and_then(parse_replaygain_db)
        .or_else(|| {
            tag.get_string(&ItemKey::Unknown("R128_TRACK_GAIN".to_string()))
                .and_then(parse_r128_gain_db)
        })
}

/// Lee las propiedades y etiquetas de audio usando `lofty`.
pub fn read_audio_metadata(path: &Path) -> AppResult<AudioMetadata> {
    let tagged_file = Probe::open(path)
        .map_err(|e| AppError::Tag(format!("Failed to open {}: {e}", path.display())))?
        .read()
        .map_err(|e| AppError::Tag(format!("Failed to read tags from {}: {e}", path.display())))?;

    let props = tagged_file.properties();
    let duration_ms = {
        let ms = props.duration().as_millis() as i64;
        if ms > 0 {
            Some(ms)
        } else {
            None
        }
    };
    let sample_rate = props
        .sample_rate()
        .filter(|&sr| sr > 0)
        .map(|sr| sr as i32)
        .or_else(|| (tagged_file.file_type() == FileType::Opus).then_some(48_000));
    let bitrate = props.audio_bitrate().map(|br| br as i32);

    let codec = match tagged_file.file_type() {
        FileType::Mpeg => Some("mp3".to_string()),
        FileType::Flac => Some("flac".to_string()),
        FileType::Wav => Some("wav".to_string()),
        FileType::Vorbis => Some("ogg".to_string()),
        FileType::Opus => Some("opus".to_string()),
        FileType::Mp4 => Some("m4a".to_string()),
        FileType::Aac => Some("aac".to_string()),
        FileType::Aiff => Some("aiff".to_string()),
        _ => path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase()),
    };

    let mut metadata = AudioMetadata {
        title: None,
        artist: None,
        album: None,
        album_artist: None,
        track_no: None,
        disc_no: None,
        year: None,
        genre: None,
        duration_ms,
        sample_rate,
        bitrate,
        codec,
        replaygain_db: None,
        embedded_picture: None,
        links: Vec::new(),
        title_sort: None,
        artist_sort: None,
        album_sort: None,
        album_artist_sort: None,
    };

    if let Some(tag) = tagged_file
        .tag(lofty::tag::TagType::Id3v2)
        .or_else(|| tagged_file.primary_tag())
        .or_else(|| tagged_file.first_tag())
    {
        metadata.title = tag
            .title()
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        metadata.artist = tag
            .artist()
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        metadata.album = tag
            .album()
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        metadata.album_artist = tag
            .get_string(&ItemKey::AlbumArtist)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        metadata.track_no = tag.track().map(|n| n as i32);
        metadata.disc_no = tag.disk().map(|n| n as i32);
        metadata.year = tag.year().map(|y| y as i32);

        metadata.genre = tag
            .genre()
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        metadata.replaygain_db = read_replaygain_from_tag(tag);

        metadata.embedded_picture = tag
            .pictures()
            .iter()
            .find(|p| p.pic_type() == PictureType::CoverFront)
            .or_else(|| tag.pictures().first())
            .map(|p| p.data().to_vec());

        if let Some(links_str) = tag.get_string(&ItemKey::Unknown("LINKS".to_string())) {
            metadata.links = deserialize_links(links_str);
        }
    }

    if metadata.embedded_picture.is_none() {
        for tag in tagged_file.tags() {
            if let Some(pic) = tag
                .pictures()
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| tag.pictures().first())
            {
                metadata.embedded_picture = Some(pic.data().to_vec());
                break;
            }
        }
    }

    // Etiquetas de ordenación: se toma la primera etiqueta del archivo que tenga cada una.
    let mut sort_values: [Option<String>; 4] = [None, None, None, None];
    let ordered_tags = tagged_file
        .tag(lofty::tag::TagType::Id3v2)
        .into_iter()
        .chain(tagged_file.primary_tag())
        .chain(tagged_file.tags());
    for tag in ordered_tags {
        for (slot, key) in sort_values.iter_mut().zip(SORT_KEYS.iter()) {
            if slot.is_none() {
                *slot = trimmed_text(tag, key);
            }
        }
        if sort_values.iter().all(Option::is_some) {
            break;
        }
    }
    let [title_sort, artist_sort, album_sort, album_artist_sort] = sort_values;
    metadata.title_sort = title_sort;
    metadata.artist_sort = artist_sort;
    metadata.album_sort = album_sort;
    metadata.album_artist_sort = album_artist_sort;

    if metadata.replaygain_db.is_none() {
        for tag in tagged_file.tags() {
            if let Some(rg) = read_replaygain_from_tag(tag) {
                metadata.replaygain_db = Some(rg);
                break;
            }
        }
    }

    if metadata.links.is_empty() {
        for tag in tagged_file.tags() {
            if let Some(links_str) = tag.get_string(&ItemKey::Unknown("LINKS".to_string())) {
                let parsed = deserialize_links(links_str);
                if !parsed.is_empty() {
                    metadata.links = parsed;
                    break;
                }
            }
        }
    }

    Ok(metadata)
}

/// Serializa la lista de enlaces como cadena JSON compacta.
pub fn serialize_links(links: &[TrackLink]) -> String {
    serde_json::to_string(links).unwrap_or_default()
}

/// Deserializa la lista de enlaces desde JSON o desde líneas `platform|url`.
pub fn deserialize_links(raw: &str) -> Vec<TrackLink> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') {
        if let Ok(links) = serde_json::from_str::<Vec<TrackLink>>(trimmed) {
            return links;
        }
    }
    trimmed
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(2, '|');
            let platform = parts.next()?.trim().to_string();
            let url = parts.next()?.trim().to_string();
            if url.is_empty() {
                None
            } else {
                Some(TrackLink { platform, url })
            }
        })
        .collect()
}

fn get_or_create_writable_tag(tagged_file: &mut lofty::file::TaggedFile) -> &mut lofty::tag::Tag {
    if tagged_file.file_type() == FileType::Wav {
        if tagged_file.tag_mut(lofty::tag::TagType::Id3v2).is_none() {
            tagged_file.insert_tag(lofty::tag::Tag::new(lofty::tag::TagType::Id3v2));
        }
        return tagged_file.tag_mut(lofty::tag::TagType::Id3v2).unwrap();
    }

    if tagged_file.primary_tag().is_some() {
        tagged_file.primary_tag_mut().unwrap()
    } else if tagged_file.first_tag().is_some() {
        tagged_file.first_tag_mut().unwrap()
    } else {
        let tag_type = tagged_file.primary_tag_type();
        tagged_file.insert_tag(lofty::tag::Tag::new(tag_type));
        tagged_file.primary_tag_mut().unwrap()
    }
}

/// Escribe metadatos y enlaces opcionales en el archivo físico utilizando `lofty`.
///
/// Modifica título, artista, álbum, artista del álbum, año, género, número de pista, disco y etiquetas de ordenación.
/// Los enlaces se almacenan en el campo `ItemKey::Unknown("LINKS")` que `lofty` traduce a `TXXX:LINKS`
/// en ID3v2 o a comentario `LINKS` en Vorbis/FLAC/Opus.
pub fn write_tags_to_file(
    path: &Path,
    patch: &TrackPatch,
    links: Option<&[TrackLink]>,
) -> AppResult<()> {
    let mut tagged_file = Probe::open(path)
        .map_err(|e| AppError::Tag(format!("Failed to open {}: {e}", path.display())))?
        .read()
        .map_err(|e| AppError::Tag(format!("Failed to read tags from {}: {e}", path.display())))?;

    let tag = get_or_create_writable_tag(&mut tagged_file);

    if let Some(ref title_opt) = patch.title {
        match title_opt {
            Some(t) if !t.trim().is_empty() => tag.set_title(t.clone()),
            _ => tag.remove_title(),
        }
    }

    if let Some(ref artist_opt) = patch.artist {
        match artist_opt {
            Some(a) if !a.trim().is_empty() => tag.set_artist(a.clone()),
            _ => tag.remove_artist(),
        }
    }

    if let Some(ref album_opt) = patch.album {
        match album_opt {
            Some(a) if !a.trim().is_empty() => tag.set_album(a.clone()),
            _ => tag.remove_album(),
        }
    }

    if let Some(ref album_artist_opt) = patch.album_artist {
        match album_artist_opt {
            Some(aa) if !aa.trim().is_empty() => {
                tag.insert_text(ItemKey::AlbumArtist, aa.clone());
            }
            _ => {
                tag.remove_key(&ItemKey::AlbumArtist);
            }
        }
    }

    if let Some(ref genre_opt) = patch.genre {
        match genre_opt {
            Some(g) if !g.trim().is_empty() => tag.set_genre(g.clone()),
            _ => tag.remove_genre(),
        }
    }

    let sort_patches = [
        (&patch.title_sort, &SORT_KEYS[0]),
        (&patch.artist_sort, &SORT_KEYS[1]),
        (&patch.album_sort, &SORT_KEYS[2]),
        (&patch.album_artist_sort, &SORT_KEYS[3]),
    ];
    for (value, key) in sort_patches {
        match value {
            Some(Some(v)) if !v.trim().is_empty() => {
                tag.insert_text(key.clone(), v.trim().to_string());
            }
            Some(_) => {
                tag.remove_key(key);
            }
            None => {}
        }
    }

    if let Some(year_opt) = patch.year {
        match year_opt {
            Some(y) if y > 0 => tag.set_year(y as u32),
            _ => tag.remove_year(),
        }
    }

    if let Some(track_no_opt) = patch.track_no {
        match track_no_opt {
            Some(t) if t > 0 => tag.set_track(t as u32),
            _ => tag.remove_track(),
        }
    }

    if let Some(disc_no_opt) = patch.disc_no {
        match disc_no_opt {
            Some(d) if d > 0 => tag.set_disk(d as u32),
            _ => tag.remove_disk(),
        }
    }

    if let Some(rg_opt) = patch.replaygain_db {
        match rg_opt {
            Some(db) if db.is_finite() => {
                let formatted = format!("{db:.2} dB");
                if !tag.insert_text(ItemKey::ReplayGainTrackGain, formatted.clone()) {
                    tag.insert_unchecked(lofty::tag::TagItem::new(
                        ItemKey::Unknown("REPLAYGAIN_TRACK_GAIN".to_string()),
                        lofty::tag::ItemValue::Text(formatted),
                    ));
                }
            }
            _ => {
                tag.remove_key(&ItemKey::ReplayGainTrackGain);
                tag.remove_key(&ItemKey::Unknown("REPLAYGAIN_TRACK_GAIN".to_string()));
            }
        }
    }

    if let Some(links_slice) = links {
        let key = ItemKey::Unknown("LINKS".to_string());
        if links_slice.is_empty() {
            tag.remove_key(&key);
        } else {
            let val = serialize_links(links_slice);
            tag.insert_unchecked(lofty::tag::TagItem::new(
                key,
                lofty::tag::ItemValue::Text(val),
            ));
        }
    }

    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| AppError::Tag(format!("Failed to write tags to {}: {e}", path.display())))?;

    Ok(())
}

/// Escribe únicamente los enlaces externos en el archivo físico.
pub fn write_links_to_file(path: &Path, links: &[TrackLink]) -> AppResult<()> {
    let empty_patch = TrackPatch::default();
    write_tags_to_file(path, &empty_patch, Some(links))
}

/// Escribe la portada frontal en el archivo físico utilizando `lofty`.
pub fn write_cover_to_file(path: &Path, image_bytes: &[u8]) -> AppResult<()> {
    if image_bytes.is_empty() {
        return Err(AppError::InvalidInput(
            "Cover image bytes are empty".to_string(),
        ));
    }

    let mut tagged_file = Probe::open(path)
        .map_err(|e| AppError::Tag(format!("Failed to open {}: {e}", path.display())))?
        .read()
        .map_err(|e| AppError::Tag(format!("Failed to read tags from {}: {e}", path.display())))?;

    let tag = get_or_create_writable_tag(&mut tagged_file);

    let mime_type = match image::guess_format(image_bytes) {
        Ok(image::ImageFormat::Png) => lofty::picture::MimeType::Png,
        Ok(image::ImageFormat::WebP) => lofty::picture::MimeType::Unknown("image/webp".to_string()),
        _ => lofty::picture::MimeType::Jpeg,
    };

    let pic = lofty::picture::Picture::new_unchecked(
        PictureType::CoverFront,
        Some(mime_type),
        None,
        image_bytes.to_vec(),
    );

    tag.remove_picture_type(PictureType::CoverFront);
    tag.push_picture(pic);

    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| AppError::Tag(format!("Failed to save cover to {}: {e}", path.display())))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn test_serialize_and_deserialize_links_json() {
        let links = vec![
            TrackLink {
                platform: "youtube".to_string(),
                url: "https://youtube.com/watch?v=123".to_string(),
            },
            TrackLink {
                platform: "soundcloud".to_string(),
                url: "https://soundcloud.com/artist/track".to_string(),
            },
        ];

        let json = serialize_links(&links);
        let parsed = deserialize_links(&json);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].platform, "youtube");
        assert_eq!(parsed[0].url, "https://youtube.com/watch?v=123");
        assert_eq!(parsed[1].platform, "soundcloud");
    }

    #[test]
    fn test_deserialize_links_legacy_lines() {
        let raw =
            "youtube|https://youtube.com/watch?v=abc\nspotify|https://open.spotify.com/track/xyz\n";
        let parsed = deserialize_links(raw);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].platform, "youtube");
        assert_eq!(parsed[0].url, "https://youtube.com/watch?v=abc");
        assert_eq!(parsed[1].platform, "spotify");
    }

    #[test]
    fn test_write_and_read_tags_and_cover() {
        let temp_wav = std::env::temp_dir().join(format!(
            "cx_tag_test_{}_{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        // Crear archivo WAV mínimo con hound
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&temp_wav, spec).unwrap();
        for _ in 0..100 {
            writer.write_sample(0i16).unwrap();
        }
        writer.finalize().unwrap();

        let links = vec![TrackLink {
            platform: "bandcamp".to_string(),
            url: "https://artist.bandcamp.com/track/test".to_string(),
        }];

        let patch = TrackPatch {
            title: Some(Some("Canción de Prueba".to_string())),
            artist: Some(Some("MauCX".to_string())),
            album: Some(Some("Álbum Neumórfico".to_string())),
            album_artist: Some(Some("MauCX".to_string())),
            genre: Some(Some("Ambient".to_string())),
            year: Some(Some(2025)),
            track_no: Some(Some(1)),
            disc_no: Some(Some(1)),
            replaygain_db: Some(Some(-6.42)),
            ..Default::default()
        };

        write_tags_to_file(&temp_wav, &patch, Some(&links)).expect("write_tags_to_file failed");

        let read = read_audio_metadata(&temp_wav).expect("read_audio_metadata failed");
        assert_eq!(read.title.as_deref(), Some("Canción de Prueba"));
        assert_eq!(read.artist.as_deref(), Some("MauCX"));
        assert_eq!(read.album.as_deref(), Some("Álbum Neumórfico"));
        assert_eq!(read.album_artist.as_deref(), Some("MauCX"));
        assert_eq!(read.genre.as_deref(), Some("Ambient"));
        assert_eq!(read.year, Some(2025));
        assert_eq!(read.track_no, Some(1));
        assert_eq!(read.disc_no, Some(1));
        assert!(
            (read.replaygain_db.unwrap_or(0.0) - (-6.42)).abs() < 1e-3,
            "ReplayGain inesperado: {:?}",
            read.replaygain_db
        );
        assert_eq!(read.links.len(), 1);
        assert_eq!(read.links[0].platform, "bandcamp");

        // Crear una imagen PNG en memoria
        let mut img_buf = Vec::new();
        let img = image::RgbImage::new(4, 4);
        img.write_to(&mut Cursor::new(&mut img_buf), image::ImageFormat::Png)
            .unwrap();

        write_cover_to_file(&temp_wav, &img_buf).expect("write_cover_to_file failed");

        let read_after_cover = read_audio_metadata(&temp_wav).unwrap();
        assert!(read_after_cover.embedded_picture.is_some());
        assert!(!read_after_cover.embedded_picture.unwrap().is_empty());

        let _ = std::fs::remove_file(&temp_wav);
    }
}

#[cfg(test)]
mod flac_tests {
    use super::*;

    #[test]
    fn reads_title_artist_album_cover_and_duration_from_flac() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("tagged.flac");
        let meta = read_audio_metadata(&path).expect("debe leer el FLAC");
        assert_eq!(meta.title.as_deref(), Some("Tema FLAC"));
        assert_eq!(meta.artist.as_deref(), Some("MauCX"));
        assert_eq!(meta.album.as_deref(), Some("CX's Originals"));
        assert_eq!(meta.codec.as_deref(), Some("flac"));
        assert!(
            meta.embedded_picture.is_some(),
            "debe traer la portada incrustada"
        );
        let ms = meta.duration_ms.expect("debe traer duración");
        assert!((900..=1_100).contains(&ms), "duración {ms} ms");
    }

    #[test]
    fn writes_and_reads_tags_cover_and_links_on_opus() {
        let fixture_opus = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("tone.opus");
        let temp_opus = std::env::temp_dir().join(format!(
            "cx_opus_tag_test_{}_{}.opus",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::copy(&fixture_opus, &temp_opus).expect("copiar fixture opus");

        let links = vec![
            TrackLink {
                platform: "youtube".to_string(),
                url: "https://youtube.com/watch?v=opus123".to_string(),
            },
            TrackLink {
                platform: "bandcamp".to_string(),
                url: "https://maucx.bandcamp.com/track/opus-test".to_string(),
            },
        ];

        let patch = TrackPatch {
            title: Some(Some("Señal Opus".to_string())),
            artist: Some(Some("MauCX".to_string())),
            album: Some(Some("Opus Sessions".to_string())),
            album_artist: Some(Some("MauCX".to_string())),
            genre: Some(Some("Electronic".to_string())),
            year: Some(Some(2026)),
            track_no: Some(Some(3)),
            disc_no: Some(Some(1)),
            replaygain_db: Some(Some(-4.25)),
            ..Default::default()
        };

        write_tags_to_file(&temp_opus, &patch, Some(&links))
            .expect("write_tags_to_file en opus debe funcionar");

        // Crear una imagen PNG mínima para incrustar como portada Vorbis (METADATA_BLOCK_PICTURE).
        let mut img_buf = Vec::new();
        let img = image::RgbImage::new(4, 4);
        img.write_to(
            &mut std::io::Cursor::new(&mut img_buf),
            image::ImageFormat::Png,
        )
        .expect("generar png");
        write_cover_to_file(&temp_opus, &img_buf)
            .expect("write_cover_to_file en opus debe funcionar");

        let read = read_audio_metadata(&temp_opus).expect("read_audio_metadata en opus");
        assert_eq!(read.codec.as_deref(), Some("opus"));
        assert_eq!(read.sample_rate, Some(48_000));
        assert_eq!(read.title.as_deref(), Some("Señal Opus"));
        assert_eq!(read.artist.as_deref(), Some("MauCX"));
        assert_eq!(read.album.as_deref(), Some("Opus Sessions"));
        assert_eq!(read.album_artist.as_deref(), Some("MauCX"));
        assert_eq!(read.genre.as_deref(), Some("Electronic"));
        assert_eq!(read.year, Some(2026));
        assert_eq!(read.track_no, Some(3));
        assert_eq!(read.disc_no, Some(1));
        assert!(
            (read.replaygain_db.unwrap_or(0.0) - (-4.25)).abs() < 1e-2,
            "ReplayGain inesperado: {:?}",
            read.replaygain_db
        );
        assert_eq!(read.links.len(), 2);
        assert_eq!(read.links[0].platform, "youtube");
        assert_eq!(read.links[0].url, "https://youtube.com/watch?v=opus123");
        assert_eq!(read.links[1].platform, "bandcamp");
        assert!(
            read.embedded_picture
                .as_ref()
                .is_some_and(|bytes| !bytes.is_empty()),
            "debe persistir la portada embebida en .opus"
        );
        let dur_ms = read.duration_ms.expect("debe informar duración en .opus");
        assert!((1_850..=2_150).contains(&dur_ms), "duración {dur_ms} ms");

        // El archivo .opus editado debe seguir siendo decodificable tras escribir tags y portada.
        let decoded = crate::audio::source::decode_file(&temp_opus)
            .expect("el .opus modificado debe seguir decodificándose");
        assert_eq!(rodio::Source::sample_rate(&decoded), 48_000);

        let _ = std::fs::remove_file(&temp_opus);
    }
}
