//! Resolución de letras sincronizadas (`.lrc`) y estáticas (`.txt` / etiquetas incrustadas).

use std::fs;
use std::path::Path;

use lofty::prelude::*;
use lofty::tag::ItemKey;

use crate::error::{AppError, AppResult};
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

// ---------------------------------------------------------------------------
// LRC extendido (marcas `<mm:ss.xx>` por palabra), TTML y SRT (WP47)
// ---------------------------------------------------------------------------

/// Palabra con marca de tiempo propia dentro de una línea de LRC extendido.
///
/// `text` conserva los espacios finales para que serializar y volver a leer sea idempotente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LrcWord {
    pub time_ms: u64,
    pub text: String,
}

/// Línea de LRC extendido. `words` está vacío si la línea solo tiene marca de línea.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtendedLrcLine {
    pub time_ms: u64,
    pub text: String,
    pub words: Vec<LrcWord>,
}

/// Tamaño máximo (bytes) de un archivo de letras importable o de una respuesta de LRCLIB.
pub const MAX_LYRICS_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Añade `buffer` como palabra (o como espacios de la palabra anterior) y lo vacía.
fn flush_word(words: &mut Vec<LrcWord>, time_ms: u64, buffer: &mut String) {
    if buffer.is_empty() {
        return;
    }
    if !buffer.trim().is_empty() {
        words.push(LrcWord {
            time_ms,
            text: std::mem::take(buffer),
        });
    } else {
        if let Some(last) = words.last_mut() {
            last.text.push_str(buffer);
        }
        buffer.clear();
    }
}

/// Separa de `body` los marcadores `<mm:ss.xx>` y devuelve las palabras resultantes.
/// El texto previo al primer marcador se asocia al instante de la línea.
fn parse_word_markers(line_ms: u64, body: &str) -> Vec<LrcWord> {
    let mut words: Vec<LrcWord> = Vec::new();
    let mut current_time = line_ms;
    let mut buffer = String::new();
    let mut rest = body;

    while let Some(open) = rest.find('<') {
        let after = &rest[open + 1..];
        let marker = after
            .find('>')
            .and_then(|close| parse_lrc_timestamp(&after[..close]).map(|ms| (ms, close)));
        match marker {
            Some((ms, close)) => {
                buffer.push_str(&rest[..open]);
                flush_word(&mut words, current_time, &mut buffer);
                current_time = ms;
                rest = &after[close + 1..];
            }
            None => {
                // `<` que no es un marcador: texto literal.
                buffer.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    buffer.push_str(rest);
    flush_word(&mut words, current_time, &mut buffer);
    words
}

/// Parsea LRC extendido: líneas `[mm:ss.xx]` con marcas `<mm:ss.xx>` opcionales por palabra.
/// Las líneas con varias marcas de línea se duplican; el resultado queda ordenado por tiempo.
pub fn parse_extended_lrc(lrc: &str) -> Vec<ExtendedLrcLine> {
    let mut out: Vec<ExtendedLrcLine> = Vec::new();

    for raw in lrc.lines() {
        let mut cursor = raw.trim().trim_start_matches('\u{feff}');
        let mut stamps = Vec::new();
        while let Some(after_open) = cursor.strip_prefix('[') {
            let Some(close) = after_open.find(']') else {
                break;
            };
            match parse_lrc_timestamp(&after_open[..close]) {
                Some(ms) => {
                    stamps.push(ms);
                    cursor = after_open[close + 1..].trim_start();
                }
                None => break,
            }
        }
        if stamps.is_empty() {
            continue;
        }

        for &line_ms in &stamps {
            let words = parse_word_markers(line_ms, cursor);
            let has_markers =
                words.len() > 1 || words.first().is_some_and(|w| w.time_ms != line_ms);
            if has_markers {
                let joined: String = words.iter().map(|w| w.text.as_str()).collect();
                out.push(ExtendedLrcLine {
                    time_ms: line_ms,
                    text: joined.trim().to_string(),
                    words,
                });
            } else {
                // Línea simple (o con un único marcador coincidente con la marca de línea).
                let text = words
                    .first()
                    .map(|w| w.text.trim().to_string())
                    .unwrap_or_default();
                out.push(ExtendedLrcLine {
                    time_ms: line_ms,
                    text,
                    words: Vec::new(),
                });
            }
        }
    }

    out.sort_by_key(|l| l.time_ms);
    out
}

/// Formatea milisegundos como `mm:ss.xx` (centésimas, truncadas).
fn format_lrc_time(ms: u64) -> String {
    let total_cs = ms / 10;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    format!("{:02}:{:02}.{:02}", total_s / 60, total_s % 60, cs)
}

/// Serializa líneas a LRC extendido (`[mm:ss.xx]<mm:ss.xx>palabra <mm:ss.xx>otra`).
pub fn serialize_extended_lrc(lines: &[ExtendedLrcLine]) -> String {
    let mut out = String::new();
    for line in lines {
        out.push('[');
        out.push_str(&format_lrc_time(line.time_ms));
        out.push(']');
        if line.words.is_empty() {
            out.push_str(&line.text);
        } else {
            for word in &line.words {
                out.push('<');
                out.push_str(&format_lrc_time(word.time_ms));
                out.push('>');
                out.push_str(&word.text);
            }
        }
        out.push('\n');
    }
    out
}

/// Texto plano (sin marcas) de unas letras en LRC / LRC extendido.
pub fn plain_text_from_lrc(lrc: &str) -> String {
    parse_extended_lrc(lrc)
        .into_iter()
        .map(|l| l.text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Elimina etiquetas `<...>` y estilos `{\an8}` de un texto de subtítulo.
fn strip_markup(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut depth_angle = 0_u32;
    let mut depth_brace = 0_u32;
    for ch in line.chars() {
        match ch {
            '<' => depth_angle += 1,
            '>' if depth_angle > 0 => depth_angle -= 1,
            '{' => depth_brace += 1,
            '}' if depth_brace > 0 => depth_brace -= 1,
            _ if depth_angle == 0 && depth_brace == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Tiempo de reloj `HH:MM:SS,mmm` / `HH:MM:SS.mmm` / `MM:SS.mmm` a milisegundos.
fn parse_clock_time(raw: &str) -> Option<u64> {
    let normalized = raw.trim().replace(',', ".");
    let parts: Vec<&str> = normalized.split(':').collect();
    let (h, m, s) = match parts.as_slice() {
        [h, m, s] => (*h, *m, *s),
        [m, s] => ("0", *m, *s),
        _ => return None,
    };
    let hours: u64 = h.trim().parse().ok()?;
    let minutes: u64 = m.trim().parse().ok()?;
    let seconds: f64 = s.trim().parse().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let whole = hours
        .saturating_mul(3600)
        .saturating_add(minutes.saturating_mul(60));
    Some(((whole as f64 + seconds) * 1000.0).round() as u64)
}

/// Tiempo TTML: reloj (`HH:MM:SS.fff`) o desplazamiento (`12.5s`, `1500ms`, `2m`, `1h`).
fn parse_ttml_time(raw: &str) -> Option<u64> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if t.contains(':') {
        return parse_clock_time(t);
    }
    let (num, factor) = if let Some(n) = t.strip_suffix("ms") {
        (n, 1.0)
    } else if let Some(n) = t.strip_suffix('s') {
        (n, 1_000.0)
    } else if let Some(n) = t.strip_suffix('m') {
        (n, 60_000.0)
    } else {
        (t.strip_suffix('h')?, 3_600_000.0)
    };
    let value: f64 = num.trim().parse().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    Some((value * factor).round() as u64)
}

/// Convierte SRT a LRC (una marca de línea por cuadro; las líneas del cuadro se unen con espacio).
pub fn srt_to_lrc(srt: &str) -> String {
    let normalized = srt.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut lines: Vec<ExtendedLrcLine> = Vec::new();

    for block in normalized.split("\n\n") {
        let mut start_ms: Option<u64> = None;
        let mut timing_seen = false;
        let mut text_parts: Vec<String> = Vec::new();
        for raw in block.lines() {
            let line = raw.trim();
            if !timing_seen {
                if let Some((from, _)) = line.split_once("-->") {
                    timing_seen = true;
                    start_ms = parse_clock_time(from.trim());
                }
                continue;
            }
            let cleaned = strip_markup(line);
            let cleaned = cleaned.trim();
            if !cleaned.is_empty() {
                text_parts.push(cleaned.to_string());
            }
        }
        if let Some(time_ms) = start_ms {
            if !text_parts.is_empty() {
                lines.push(ExtendedLrcLine {
                    time_ms,
                    text: text_parts.join(" "),
                    words: Vec::new(),
                });
            }
        }
    }

    lines.sort_by_key(|l| l.time_ms);
    serialize_extended_lrc(&lines)
}

/// Decodifica entidades XML básicas y numéricas (`&amp;`, `&#233;`, `&#xE9;`).
fn decode_xml_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let decoded = after
            .find(';')
            .filter(|&semi| semi <= 10)
            .and_then(|semi| decode_entity(&after[..semi]).map(|c| (c, semi)));
        match decoded {
            Some((ch, semi)) => {
                out.push(ch);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn decode_entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let code =
                if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                    u32::from_str_radix(hex, 16).ok()?
                } else {
                    name.strip_prefix('#')?.parse().ok()?
                };
            char::from_u32(code)
        }
    }
}

/// Valor del atributo `name` (ignorando el prefijo de espacio de nombres) en el texto de una etiqueta.
fn xml_attr(attrs: &str, name: &str) -> Option<String> {
    let mut rest = attrs;
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].split_whitespace().last().unwrap_or("");
        let after = rest[eq + 1..].trim_start();
        let quote = after.chars().next()?;
        if quote != '"' && quote != '\'' {
            rest = after;
            continue;
        }
        let value_area = &after[1..];
        let end = value_area.find(quote)?;
        let local = key.rsplit(':').next().unwrap_or(key);
        if local == name {
            return Some(decode_xml_entities(&value_area[..end]));
        }
        rest = &value_area[end + 1..];
    }
    None
}

/// Reduce cualquier secuencia de espacios en blanco (incluidos saltos de línea) a un espacio.
fn collapse_ws(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out
}

/// Elemento abierto durante la lectura de TTML.
struct TtmlFrame {
    name: String,
    /// Traducciones y transliteraciones: su texto se ignora.
    skip: bool,
    /// Instante de la palabra si el `<span>` trae `begin`.
    span_time: Option<u64>,
}

/// Línea (`<p>`) en construcción.
#[derive(Default)]
struct TtmlLine {
    begin_ms: Option<u64>,
    words: Vec<LrcWord>,
    prefix: String,
}

impl TtmlLine {
    fn push_text(&mut self, text: &str, span_time: Option<u64>) {
        if text.is_empty() {
            return;
        }
        match span_time {
            Some(t) => self.words.push(LrcWord {
                time_ms: t,
                text: text.to_string(),
            }),
            None => match self.words.last_mut() {
                Some(last) => last.text.push_str(text),
                None => self.prefix.push_str(text),
            },
        }
    }

    fn finish(self) -> Option<ExtendedLrcLine> {
        let line_ms = self
            .begin_ms
            .or_else(|| self.words.first().map(|w| w.time_ms))?;
        let mut words = self.words;
        let prefix = collapse_ws(&self.prefix);
        if !prefix.trim().is_empty() {
            words.insert(
                0,
                LrcWord {
                    time_ms: line_ms,
                    text: format!("{} ", prefix.trim()),
                },
            );
        }
        for w in &mut words {
            w.text = collapse_ws(&w.text);
        }
        words.retain(|w| !w.text.trim().is_empty());
        if let Some(first) = words.first_mut() {
            first.text = first.text.trim_start().to_string();
        }
        if let Some(last) = words.last_mut() {
            last.text = last.text.trim_end().to_string();
        }
        if words.is_empty() {
            return None;
        }
        let text: String = words.iter().map(|w| w.text.as_str()).collect();
        let text = text.trim().to_string();
        if words.len() == 1 {
            words.clear();
        }
        Some(ExtendedLrcLine {
            time_ms: line_ms,
            text,
            words,
        })
    }
}

/// Aplica un fragmento de texto a la línea actual, salvo que esté dentro de una traducción.
fn apply_ttml_text(text: &str, stack: &[TtmlFrame], current: &mut Option<TtmlLine>) {
    let Some(line) = current.as_mut() else {
        return;
    };
    if text.is_empty() || stack.iter().any(|f| f.skip) {
        return;
    }
    let span_time = stack.last().and_then(|f| f.span_time);
    line.push_text(text, span_time);
}

/// Convierte TTML (`<p begin end>` con `<span begin end>` por palabra) a LRC extendido.
///
/// Los `begin` de los `<span>` se interpretan como absolutos; si son menores que el `begin` del
/// `<p>` se consideran relativos a él (semántica de la especificación TTML). Se ignoran las
/// traducciones y transliteraciones (`ttm:role="x-translation"` / `"x-roman"`).
pub fn ttml_to_lrc(ttml: &str) -> AppResult<String> {
    let src = ttml.trim_start_matches('\u{feff}');
    if !src.contains('<') {
        return Err(AppError::InvalidInput("TTML no válido".into()));
    }

    let mut stack: Vec<TtmlFrame> = Vec::new();
    let mut current: Option<TtmlLine> = None;
    let mut lines: Vec<ExtendedLrcLine> = Vec::new();
    let mut rest = src;

    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            apply_ttml_text(&decode_xml_entities(rest), &stack, &mut current);
            break;
        };
        apply_ttml_text(&decode_xml_entities(&rest[..open]), &stack, &mut current);
        let after = &rest[open..];

        if let Some(body) = after.strip_prefix("<!--") {
            let Some(end) = body.find("-->") else { break };
            rest = &body[end + 3..];
            continue;
        }
        if let Some(body) = after.strip_prefix("<![CDATA[") {
            let Some(end) = body.find("]]>") else { break };
            apply_ttml_text(&body[..end], &stack, &mut current);
            rest = &body[end + 3..];
            continue;
        }
        let Some(close) = after.find('>') else { break };
        let inner = &after[1..close];
        rest = &after[close + 1..];

        if inner.starts_with('?') || inner.starts_with('!') {
            continue;
        }
        if let Some(name) = inner.strip_prefix('/') {
            let local = name.trim().rsplit(':').next().unwrap_or("");
            if let Some(pos) = stack.iter().rposition(|f| f.name == local) {
                stack.truncate(pos);
            }
            if local == "p" {
                if let Some(line) = current.take().and_then(TtmlLine::finish) {
                    lines.push(line);
                }
            }
            continue;
        }

        let self_closing = inner.ends_with('/');
        let inner = inner.trim_end_matches('/');
        let name_end = inner
            .find(|c: char| c.is_whitespace())
            .unwrap_or(inner.len());
        let full_name = &inner[..name_end];
        let attrs = &inner[name_end..];
        let local = full_name.rsplit(':').next().unwrap_or(full_name);

        match local {
            "br" => {
                if current.is_some() {
                    apply_ttml_text(" ", &stack, &mut current);
                }
            }
            _ if self_closing => {}
            "p" => {
                current = Some(TtmlLine {
                    begin_ms: xml_attr(attrs, "begin").and_then(|b| parse_ttml_time(&b)),
                    ..TtmlLine::default()
                });
                stack.push(TtmlFrame {
                    name: "p".into(),
                    skip: false,
                    span_time: None,
                });
            }
            "span" => {
                let role = xml_attr(attrs, "role").unwrap_or_default();
                let p_begin = current.as_ref().and_then(|l| l.begin_ms);
                let span_time = xml_attr(attrs, "begin")
                    .and_then(|b| parse_ttml_time(&b))
                    .map(|t| match p_begin {
                        Some(pb) if t < pb => pb + t,
                        _ => t,
                    });
                stack.push(TtmlFrame {
                    name: "span".into(),
                    skip: role == "x-translation" || role == "x-roman",
                    span_time,
                });
            }
            other => stack.push(TtmlFrame {
                name: other.to_string(),
                skip: false,
                span_time: None,
            }),
        }
    }

    if let Some(line) = current.take().and_then(TtmlLine::finish) {
        lines.push(line);
    }
    if lines.is_empty() {
        return Err(AppError::InvalidInput(
            "El TTML no contiene líneas con tiempo".into(),
        ));
    }
    lines.sort_by_key(|l| l.time_ms);
    Ok(serialize_extended_lrc(&lines))
}

/// Convierte el contenido de un archivo de letras (`lrc`, `ttml`/`xml`/`dfxp` o `srt`) a
/// LRC / LRC extendido. Devuelve `INVALID_INPUT` si el formato no se reconoce o no hay tiempos.
pub fn convert_lyrics_to_lrc(extension: &str, content: &str) -> AppResult<String> {
    let content = content.trim_start_matches('\u{feff}');
    let lrc = match extension.to_ascii_lowercase().as_str() {
        "lrc" => serialize_extended_lrc(&parse_extended_lrc(content)),
        "ttml" | "xml" | "dfxp" => ttml_to_lrc(content)?,
        "srt" => srt_to_lrc(content),
        other => {
            return Err(AppError::InvalidInput(format!(
                "Formato de letras no admitido: .{other} (usa .lrc, .ttml o .srt)"
            )))
        }
    };
    if parse_extended_lrc(&lrc).is_empty() {
        return Err(AppError::InvalidInput(
            "El archivo no contiene letras con tiempo".into(),
        ));
    }
    Ok(lrc)
}

/// Lee un archivo de letras del disco (límite [`MAX_LYRICS_FILE_BYTES`]) y lo convierte a LRC.
pub fn import_lyrics_file(path: &Path) -> AppResult<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_string();
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_LYRICS_FILE_BYTES {
        return Err(AppError::InvalidInput(
            "El archivo de letras supera los 2 MB".into(),
        ));
    }
    let bytes = fs::read(path)?;
    let content = String::from_utf8_lossy(&bytes);
    convert_lyrics_to_lrc(&ext, &content)
}

// ---------------------------------------------------------------------------
// LRCLIB (descarga opcional de letras)
// ---------------------------------------------------------------------------

/// Endpoint de LRCLIB para búsqueda exacta por artista, título, álbum y duración.
pub const LRCLIB_GET_URL: &str = "https://lrclib.net/api/get";

/// Letras devueltas por LRCLIB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LrclibLyrics {
    pub synced_lrc: Option<String>,
    pub plain_text: Option<String>,
}

#[derive(serde::Deserialize)]
struct LrclibResponse {
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(default)]
    instrumental: bool,
}

/// Consulta LRCLIB. `Ok(None)` si no hay letras (404, instrumental o respuesta vacía).
/// Cualquier fallo de red o respuesta HTTP no válida devuelve `NETWORK_ERROR`.
///
/// La petición solo incluye artista, título, álbum y duración de la pista (sin datos personales).
pub async fn fetch_lrclib(
    endpoint: &str,
    artist: &str,
    title: &str,
    album: Option<&str>,
    duration_s: Option<u64>,
) -> AppResult<Option<LrclibLyrics>> {
    let artist = artist.trim();
    let title = title.trim();
    if artist.is_empty() || title.is_empty() {
        return Ok(None);
    }
    let mut url = reqwest::Url::parse(endpoint)
        .map_err(|e| AppError::Internal(format!("URL de LRCLIB no válida: {e}")))?;
    if !super::cover_fetch::is_allowed_url(&url) {
        return Err(AppError::Network("LRCLIB requiere HTTPS".into()));
    }
    {
        let mut query = url.query_pairs_mut();
        query.append_pair("artist_name", artist);
        query.append_pair("track_name", title);
        if let Some(album) = album.map(str::trim).filter(|a| !a.is_empty()) {
            query.append_pair("album_name", album);
        }
        if let Some(duration) = duration_s.filter(|d| *d > 0) {
            query.append_pair("duration", &duration.to_string());
        }
    }

    let client = super::cover_fetch::build_http_client(std::time::Duration::from_secs(15))?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Network(format!("No se pudo consultar LRCLIB: {e}")))?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(AppError::Network(format!("LRCLIB respondió HTTP {status}")));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AppError::Network(format!("Respuesta de LRCLIB incompleta: {e}")))?;
    if bytes.len() as u64 > MAX_LYRICS_FILE_BYTES {
        return Err(AppError::Network(
            "Respuesta de LRCLIB demasiado grande".into(),
        ));
    }
    let parsed: LrclibResponse = serde_json::from_slice(&bytes)
        .map_err(|e| AppError::Network(format!("Respuesta de LRCLIB no válida: {e}")))?;
    if parsed.instrumental {
        return Ok(None);
    }
    let synced = non_empty_string(parsed.synced_lyrics).filter(|s| looks_like_synced_lrc(s));
    let plain = non_empty_string(parsed.plain_lyrics);
    if synced.is_none() && plain.is_none() {
        return Ok(None);
    }
    Ok(Some(LrclibLyrics {
        synced_lrc: synced,
        plain_text: plain,
    }))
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

    // --- WP47: LRC extendido, TTML y SRT ---

    #[test]
    fn test_extended_lrc_parses_word_markers() {
        let raw = "[00:12.00]<00:12.00>Hello <00:12.50>big <00:13.20>world\n[00:20.00]Plain line";
        let lines = parse_extended_lrc(raw);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 12_000);
        assert_eq!(lines[0].text, "Hello big world");
        assert_eq!(
            lines[0].words,
            vec![
                LrcWord {
                    time_ms: 12_000,
                    text: "Hello ".into()
                },
                LrcWord {
                    time_ms: 12_500,
                    text: "big ".into()
                },
                LrcWord {
                    time_ms: 13_200,
                    text: "world".into()
                },
            ]
        );
        assert!(lines[1].words.is_empty());
        assert_eq!(lines[1].text, "Plain line");
    }

    #[test]
    fn test_extended_lrc_edge_cases() {
        // Texto antes del primer marcador, marcador de cierre vacío, `<` literal y espacios.
        let lines = parse_extended_lrc("[00:01.00]Oh <00:01.50>yeah <00:02.00>");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].words.len(), 2);
        assert_eq!(lines[0].words[0].time_ms, 1_000);
        assert_eq!(lines[0].words[0].text, "Oh ");
        assert_eq!(lines[0].words[1].text, "yeah ");
        assert_eq!(lines[0].text, "Oh yeah");

        let lines = parse_extended_lrc("[00:03.00]I <3 you");
        assert_eq!(lines[0].text, "I <3 you");
        assert!(lines[0].words.is_empty());

        // Varias marcas de línea, líneas sin tiempo, metadatos y línea vacía con tiempo.
        let lines = parse_extended_lrc(
            "[ti:Canción]\nsin tiempo\n[00:10.00][00:30.00]<00:10.00>Eco <00:10.40>eco\n[00:05.00]",
        );
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].time_ms, 5_000);
        assert_eq!(lines[0].text, "");
        assert_eq!(lines[1].time_ms, 10_000);
        assert_eq!(lines[2].time_ms, 30_000);
        assert_eq!(lines[2].words.len(), 2);

        // Un único marcador que coincide con la línea es una línea simple.
        let lines = parse_extended_lrc("[00:04.00]<00:04.00>Solo");
        assert!(lines[0].words.is_empty());
        assert_eq!(lines[0].text, "Solo");

        assert!(parse_extended_lrc("").is_empty());
        assert!(parse_extended_lrc("<00:01.00>sin marca de línea").is_empty());
    }

    #[test]
    fn test_extended_lrc_roundtrip_is_idempotent() {
        let raw = "[00:12.00]<00:12.00>Hello <00:12.50>world\n[01:02.30]Línea simple\n";
        let once = serialize_extended_lrc(&parse_extended_lrc(raw));
        assert_eq!(once, raw);
        let twice = serialize_extended_lrc(&parse_extended_lrc(&once));
        assert_eq!(once, twice);
        assert_eq!(plain_text_from_lrc(raw), "Hello world\nLínea simple");
    }

    #[test]
    fn test_lrc_time_formatting_edge_cases() {
        assert_eq!(format_lrc_time(0), "00:00.00");
        assert_eq!(format_lrc_time(59_999), "00:59.99");
        assert_eq!(format_lrc_time(60_000), "01:00.00");
        assert_eq!(format_lrc_time(6_000_000), "100:00.00");
    }

    #[test]
    fn test_ttml_word_level_conversion() {
        let ttml = r#"<?xml version="1.0" encoding="UTF-8"?>
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
  <!-- comentario -->
  <body><div>
    <p begin="00:00:12.340" end="00:00:15.000">
      <span begin="00:00:12.340" end="00:00:12.900">Tom</span>
      <span begin="00:00:12.900" end="00:00:13.500">&amp; Jerry</span><br/>
      <span begin="00:00:13.500" end="00:00:15.000">&#233;pico</span>
    </p>
    <p begin="2.5s" end="4s"><span begin="0.5s" end="1s">rel</span> <span begin="1s">ativo</span></p>
    <p begin="20.5s" end="22s">Sin spans   <b>con</b>
       saltos</p>
    <p begin="30s"><span ttm:role="x-translation" xml:lang="en">Hidden</span><span begin="30s">Visible</span></p>
  </div></body>
</tt>"#;
        let lrc = ttml_to_lrc(ttml).expect("ttml");
        let lines = parse_extended_lrc(&lrc);
        assert_eq!(lines.len(), 4);

        // Relativos al `begin` del <p> cuando son menores que él.
        assert_eq!(lines[0].time_ms, 2_500);
        assert_eq!(lines[0].text, "rel ativo");
        assert_eq!(lines[0].words[0].time_ms, 3_000);
        assert_eq!(lines[0].words[1].time_ms, 3_500);

        assert_eq!(lines[1].time_ms, 12_340);
        assert_eq!(lines[1].text, "Tom & Jerry épico");
        assert_eq!(lines[1].words.len(), 3);
        assert_eq!(lines[1].words[1].time_ms, 12_900);
        assert_eq!(lines[1].words[1].text, "& Jerry ");

        // Sin spans: línea simple con espacios colapsados.
        assert_eq!(lines[2].time_ms, 20_500);
        assert!(lines[2].words.is_empty());
        assert_eq!(lines[2].text, "Sin spans con saltos");

        // La traducción se ignora.
        assert_eq!(lines[3].text, "Visible");
    }

    #[test]
    fn test_ttml_invalid_inputs_are_rejected() {
        assert!(ttml_to_lrc("esto no es xml").is_err());
        assert!(ttml_to_lrc("<tt><body><div><p>sin tiempo</p></div></body></tt>").is_err());
        assert!(ttml_to_lrc("<tt><body><div><p begin=\"zzz\"></p></div></body></tt>").is_err());
        // Documento truncado: no entra en pánico.
        let _ = ttml_to_lrc("<tt><body><p begin=\"1s\"><span begin=\"1s\">hola");
    }

    #[test]
    fn test_ttml_time_formats() {
        assert_eq!(parse_ttml_time("00:01:02.500"), Some(62_500));
        assert_eq!(parse_ttml_time("01:02.5"), Some(62_500));
        assert_eq!(parse_ttml_time("12.5s"), Some(12_500));
        assert_eq!(parse_ttml_time("1500ms"), Some(1_500));
        assert_eq!(parse_ttml_time("2m"), Some(120_000));
        assert_eq!(parse_ttml_time("1h"), Some(3_600_000));
        assert_eq!(parse_ttml_time(""), None);
        assert_eq!(parse_ttml_time("abc"), None);
        assert_eq!(parse_ttml_time("-3s"), None);
    }

    #[test]
    fn test_srt_conversion_edge_cases() {
        let srt = "\u{feff}1\r\n00:00:05,000 --> 00:00:07,000\r\n<i>Primera</i> {\\an8}línea\r\nsegunda línea\r\n\r\n\
                   2\r\n00:01:02,340 --> 00:01:04,000\r\nTercera\r\n\r\n\
                   3\r\n00:00:01.5 --> 00:00:02.0\r\n\r\n\r\n\
                   4\r\nsin tiempos\r\nreales\r\n\r\n\
                   5\r\n01:00:00,000 --> 01:00:01,000\r\nUna hora";
        let lrc = srt_to_lrc(srt);
        let lines = parse_extended_lrc(&lrc);
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            ExtendedLrcLine {
                time_ms: 5_000,
                text: "Primera línea segunda línea".into(),
                words: Vec::new(),
            }
        );
        assert_eq!(lines[1].time_ms, 62_340);
        assert_eq!(lines[2].time_ms, 3_600_000);
        assert_eq!(lines[2].text, "Una hora");
        assert_eq!(srt_to_lrc(""), "");
    }

    #[test]
    fn test_convert_lyrics_to_lrc_dispatches_by_extension() {
        let lrc = convert_lyrics_to_lrc("LRC", "\u{feff}[00:01.00]Hola").expect("lrc");
        assert_eq!(lrc, "[00:01.00]Hola\n");
        assert!(convert_lyrics_to_lrc("lrc", "sin tiempos").is_err());
        assert!(convert_lyrics_to_lrc("srt", "nada").is_err());
        let err = convert_lyrics_to_lrc("docx", "x").expect_err("extension");
        assert_eq!(err.code().as_str(), "INVALID_INPUT");
    }

    #[test]
    fn test_import_lyrics_file_enforces_size_limit() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("cx_lyrics_import_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        let big = dir.join("big.lrc");
        let mut content = String::from("[00:01.00]x\n");
        content.push_str(&"a".repeat(MAX_LYRICS_FILE_BYTES as usize));
        fs::write(&big, content).expect("write");
        let err = import_lyrics_file(&big).expect_err("limit");
        assert_eq!(err.code().as_str(), "INVALID_INPUT");
        let _ = fs::remove_dir_all(&dir);
    }
}
