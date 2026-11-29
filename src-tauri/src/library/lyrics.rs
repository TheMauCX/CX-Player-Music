//! Resolución de letras sincronizadas (`.lrc`) y estáticas (`.txt` / etiquetas incrustadas).

use std::fs;
use std::path::Path;

use lofty::prelude::*;
use lofty::tag::ItemKey;

use crate::state::{LyricsData, LyricsSource};

fn non_empty_string(opt: Option<String>) -> Option<String> {
    opt.filter(|s| !s.trim().is_empty())
}

/// Parsea una marca de tiempo LRC (`mm:ss.xx`, `mm:ss.xxx`, `mm:ss:xx` o `mm:ss`) a milisegundos.
fn parse_lrc_timestamp(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let mut parts = trimmed.splitn(2, ':');
    let mm_str = parts.next()?.trim();
    let rest = parts.next()?.trim();

    if mm_str.is_empty() || !mm_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let minutes: u64 = mm_str.parse().ok()?;

    let (seconds, millis): (u64, u64) =
        if let Some((sec_str, frac_str)) = rest.split_once('.').or_else(|| rest.split_once(':')) {
            if sec_str.is_empty()
                || frac_str.is_empty()
                || !sec_str.chars().all(|c| c.is_ascii_digit())
                || !frac_str.chars().all(|c| c.is_ascii_digit())
            {
                return None;
            }
            let sec: u64 = sec_str.parse().ok()?;
            let frac_ms = match frac_str.len() {
                1 => frac_str.parse::<u64>().ok()?.saturating_mul(100),
                2 => frac_str.parse::<u64>().ok()?.saturating_mul(10),
                _ => frac_str[..3].parse::<u64>().ok()?,
            };
            (sec, frac_ms)
        } else {
            if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let sec: u64 = rest.parse().ok()?;
            (sec, 0)
        };

    Some(
        minutes
            .saturating_mul(60)
            .saturating_add(seconds)
            .saturating_mul(1_000)
            .saturating_add(millis),
    )
}

/// Parsea líneas en formato `.lrc` (`[mm:ss.xx] texto` o `[mm:ss.xxx] texto`)
/// devolviendo pares `(timestamp_ms, texto)` ordenados cronológicamente.
pub fn parse_lrc_lines(lrc: &str) -> Vec<(u64, String)> {
    let mut parsed = Vec::new();

    for line in lrc.lines() {
        let mut cursor = line.trim();
        let mut timestamps = Vec::new();

        while let Some(after_open) = cursor.strip_prefix('[') {
            let Some(close_idx) = after_open.find(']') else {
                break;
            };
            let inside = &after_open[..close_idx];
            if let Some(ms) = parse_lrc_timestamp(inside) {
                timestamps.push(ms);
                cursor = after_open[close_idx + 1..].trim_start();
            } else {
                break;
            }
        }

        if !timestamps.is_empty() {
            let text = cursor.trim().to_string();
            for ms in timestamps {
                parsed.push((ms, text.clone()));
            }
        }
    }

    parsed.sort_by_key(|(ms, _)| *ms);
    parsed
}

/// Determina si un bloque de texto contiene marcas de tiempo LRC válidas (`[mm:ss`).
fn looks_like_synced_lrc(text: &str) -> bool {
    !parse_lrc_lines(text).is_empty()
}

/// Resuelve las letras de una pista siguiendo el orden de prioridad:
/// 1. Caché en base de datos (`cached_lrc` / `cached_txt`) -> `LyricsSource::Local`
/// 2. Archivo `.lrc` o `.txt` junto al archivo de audio -> `LyricsSource::Local`
/// 3. Etiqueta `ItemKey::Lyrics` incrustada en el archivo de audio -> `LyricsSource::Embedded`
/// 4. Sin letras -> `LyricsSource::None`
pub fn resolve_track_lyrics(
    track_id: i64,
    track_path: &Path,
    cached_lrc: Option<String>,
    cached_txt: Option<String>,
) -> LyricsData {
    let cached_lrc = non_empty_string(cached_lrc);
    let cached_txt = non_empty_string(cached_txt);
    if cached_lrc.is_some() || cached_txt.is_some() {
        return LyricsData {
            track_id,
            synced_lrc: cached_lrc,
            plain_text: cached_txt,
            source: LyricsSource::Local,
        };
    }

    let lrc_path = track_path.with_extension("lrc");
    let sidecar_lrc = if lrc_path.is_file() {
        non_empty_string(fs::read_to_string(&lrc_path).ok())
    } else {
        None
    };

    let txt_path = track_path.with_extension("txt");
    let sidecar_txt = if txt_path.is_file() {
        non_empty_string(fs::read_to_string(&txt_path).ok())
    } else {
        None
    };

    if sidecar_lrc.is_some() || sidecar_txt.is_some() {
        return LyricsData {
            track_id,
            synced_lrc: sidecar_lrc,
            plain_text: sidecar_txt,
            source: LyricsSource::Local,
        };
    }

    if let Ok(tagged_file) = lofty::read_from_path(track_path) {
        for tag in tagged_file.tags() {
            let embedded = tag
                .get_string(&ItemKey::Lyrics)
                .or_else(|| tag.get_string(&ItemKey::Unknown("LYRICS".to_string())))
                .or_else(|| tag.get_string(&ItemKey::Unknown("UNSYNCEDLYRICS".to_string())))
                .map(str::trim)
                .filter(|s| !s.is_empty());

            if let Some(raw_lyrics) = embedded {
                if looks_like_synced_lrc(raw_lyrics) {
                    return LyricsData {
                        track_id,
                        synced_lrc: Some(raw_lyrics.to_string()),
                        plain_text: None,
                        source: LyricsSource::Embedded,
                    };
                } else {
                    return LyricsData {
                        track_id,
                        synced_lrc: None,
                        plain_text: Some(raw_lyrics.to_string()),
                        source: LyricsSource::Embedded,
                    };
                }
            }
        }
    }

    LyricsData {
        track_id,
        synced_lrc: None,
        plain_text: None,
        source: LyricsSource::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn test_parse_lrc_lines_orders_and_parses_timestamps() {
        let raw = "\
[ar:MauCX]
[ti:Neumorphic Dreams]
[00:12.34] Segunda línea
[00:05.50] Primera línea
[01:02.345] Tercera línea con milisegundos
[00:20.00][00:40.00] Estribillo repetido
";
        let lines = parse_lrc_lines(raw);
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0], (5_500, "Primera línea".to_string()));
        assert_eq!(lines[1], (12_340, "Segunda línea".to_string()));
        assert_eq!(lines[2], (20_000, "Estribillo repetido".to_string()));
        assert_eq!(lines[3], (40_000, "Estribillo repetido".to_string()));
        assert_eq!(
            lines[4],
            (62_345, "Tercera línea con milisegundos".to_string())
        );
    }

    #[test]
    fn test_resolve_track_lyrics_priority_cached_sidecar_embedded_none() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir: PathBuf =
            std::env::temp_dir().join(format!("cx_lyrics_test_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");

        let wav_path = dir.join("song.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&wav_path, spec).expect("create wav");
        for _ in 0..800 {
            writer.write_sample(0_i16).expect("write sample");
        }
        writer.finalize().expect("finalize wav");

        // 1. Sin caché, sin archivos laterales ni tags -> LyricsSource::None
        let none_res = resolve_track_lyrics(10, &wav_path, None, None);
        assert_eq!(none_res.source, LyricsSource::None);
        assert!(none_res.synced_lrc.is_none());
        assert!(none_res.plain_text.is_none());

        // 2. Incrustar letras en el WAV con lofty -> LyricsSource::Embedded
        let mut tagged = lofty::probe::Probe::open(&wav_path)
            .expect("open wav")
            .read()
            .expect("read wav");
        let mut tag = lofty::tag::Tag::new(lofty::tag::TagType::Id3v2);
        tag.insert_text(ItemKey::Lyrics, "[00:01.00] Embedded synced line".into());
        tagged.insert_tag(tag);
        tagged
            .save_to_path(&wav_path, WriteOptions::default())
            .expect("save embedded lyrics");

        let embedded_res = resolve_track_lyrics(10, &wav_path, None, None);
        assert_eq!(embedded_res.source, LyricsSource::Embedded);
        assert_eq!(
            embedded_res.synced_lrc.as_deref(),
            Some("[00:01.00] Embedded synced line")
        );
        assert!(embedded_res.plain_text.is_none());

        // 3. Archivo lateral .lrc tiene prioridad sobre incrustadas -> LyricsSource::Local
        let lrc_path = wav_path.with_extension("lrc");
        fs::write(&lrc_path, "[00:02.50] Sidecar LRC line").expect("write sidecar lrc");
        let sidecar_res = resolve_track_lyrics(10, &wav_path, None, None);
        assert_eq!(sidecar_res.source, LyricsSource::Local);
        assert_eq!(
            sidecar_res.synced_lrc.as_deref(),
            Some("[00:02.50] Sidecar LRC line")
        );

        // 4. Caché de BD tiene prioridad sobre todo -> LyricsSource::Local
        let cached_res =
            resolve_track_lyrics(10, &wav_path, None, Some("Cached plain lyrics".to_string()));
        assert_eq!(cached_res.source, LyricsSource::Local);
        assert_eq!(
            cached_res.plain_text.as_deref(),
            Some("Cached plain lyrics")
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
