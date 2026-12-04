//! Servidor HTTP/1.1 mínimo para la API Subsonic (sin dependencias nuevas).
//!
//! Solo admite lo que necesita la API: `GET`, `HEAD`, `POST` con formulario
//! `application/x-www-form-urlencoded` y `OPTIONS` (CORS). Aplica límites estrictos:
//! cabeceras de [`MAX_HEADER_BYTES`] como máximo, [`MAX_HEADERS`] líneas, cuerpo de
//! [`MAX_BODY_BYTES`] y un plazo total para recibir cada petición. `Transfer-Encoding` no se
//! admite (`501`).

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// Tamaño máximo de la línea de petición más las cabeceras.
pub const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Número máximo de líneas de cabecera.
pub const MAX_HEADERS: usize = 64;
/// Tamaño máximo del cuerpo (solo formularios de la API).
pub const MAX_BODY_BYTES: usize = 64 * 1024;
/// Plazo total para recibir una petición completa (evita clientes que envían byte a byte).
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
    Post,
    Options,
}

/// Parámetros de la petición (consulta y formulario) ya decodificados; admite repetidos.
#[derive(Debug, Clone, Default)]
pub struct Params(pub Vec<(String, String)>);

impl Params {
    /// Primer valor de `key`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Todos los valores de `key`, en orden.
    pub fn all(&self, key: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    pub method: Method,
    /// Ruta sin consulta, tal como llegó (sin decodificar).
    pub path: String,
    pub params: Params,
    pub range: Option<String>,
    pub keep_alive: bool,
}

#[derive(Debug)]
pub enum ReadOutcome {
    Request(Request),
    /// Conexión cerrada, inactiva o con *timeout*: se cierra sin responder.
    Closed,
    /// Petición inválida: se responde con este estado y se cierra.
    Bad(u16),
}

/// Conexión con *buffer* propio (admite varias peticiones por conexión).
pub struct Conn {
    pub stream: TcpStream,
    buf: Vec<u8>,
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decodifica `application/x-www-form-urlencoded` (`+` es espacio; `%XX` inválido se conserva).
pub fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => match (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h * 16 + l);
                    i += 3;
                }
                _ => {
                    out.push(b'%');
                    i += 1;
                }
            },
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Añade a `params` los pares `clave=valor` de una consulta o formulario.
pub fn parse_query(raw: &str, params: &mut Params) {
    for pair in raw.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        params.0.push((percent_decode(k), percent_decode(v)));
    }
}

impl Conn {
    pub fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            buf: Vec::new(),
        }
    }

    /// Lee hasta tener `n` bytes en el *buffer* o hasta el plazo; `false` si no se consiguió.
    fn fill_to(&mut self, n: usize, deadline: Instant) -> bool {
        let mut chunk = [0u8; 8192];
        while self.buf.len() < n {
            if Instant::now() > deadline {
                return false;
            }
            match self.stream.read(&mut chunk) {
                Ok(0) | Err(_) => return false,
                Ok(read) => self.buf.extend_from_slice(&chunk[..read]),
            }
        }
        true
    }

    /// Lee la siguiente petición de la conexión.
    pub fn read_request(&mut self) -> ReadOutcome {
        let deadline = Instant::now() + REQUEST_DEADLINE;
        let mut chunk = [0u8; 4096];
        let header_end = loop {
            if let Some(pos) = find_header_end(&self.buf) {
                if pos > MAX_HEADER_BYTES {
                    return ReadOutcome::Bad(431);
                }
                break pos;
            }
            if self.buf.len() > MAX_HEADER_BYTES {
                return ReadOutcome::Bad(431);
            }
            if Instant::now() > deadline {
                return ReadOutcome::Closed;
            }
            match self.stream.read(&mut chunk) {
                Ok(0) | Err(_) => return ReadOutcome::Closed,
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
            }
        };

        let Ok(head) = std::str::from_utf8(&self.buf[..header_end]) else {
            return ReadOutcome::Bad(400);
        };
        let mut lines = head.split("\r\n");
        let request_line = lines.next().unwrap_or_default();
        let mut parts = request_line.split(' ');
        let (Some(method), Some(target), Some(version), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return ReadOutcome::Bad(400);
        };
        let method = match method {
            "GET" => Method::Get,
            "HEAD" => Method::Head,
            "POST" => Method::Post,
            "OPTIONS" => Method::Options,
            _ => return ReadOutcome::Bad(405),
        };
        let http11 = match version {
            "HTTP/1.1" => true,
            "HTTP/1.0" => false,
            _ => return ReadOutcome::Bad(400),
        };
        if !target.starts_with('/') {
            return ReadOutcome::Bad(400);
        }
        let target = target.to_string();

        let mut content_length: usize = 0;
        let mut range = None;
        let mut connection: Option<String> = None;
        let mut form = false;
        let mut count = 0usize;
        for line in lines {
            count += 1;
            if count > MAX_HEADERS {
                return ReadOutcome::Bad(431);
            }
            let Some((name, value)) = line.split_once(':') else {
                return ReadOutcome::Bad(400);
            };
            let value = value.trim();
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => match value.parse::<usize>() {
                    Ok(n) if n <= MAX_BODY_BYTES => content_length = n,
                    Ok(_) => return ReadOutcome::Bad(413),
                    Err(_) => return ReadOutcome::Bad(400),
                },
                "transfer-encoding" => return ReadOutcome::Bad(501),
                "range" => range = Some(value.to_string()),
                "connection" => connection = Some(value.to_ascii_lowercase()),
                "content-type" => {
                    form = value
                        .to_ascii_lowercase()
                        .starts_with("application/x-www-form-urlencoded");
                }
                _ => {}
            }
        }

        let body_start = header_end + 4;
        if !self.fill_to(body_start + content_length, deadline) {
            return ReadOutcome::Closed;
        }
        let body: Vec<u8> = self.buf[body_start..body_start + content_length].to_vec();
        let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
        let path = path.to_string();
        let mut params = Params::default();
        parse_query(query, &mut params);
        if method == Method::Post && form {
            parse_query(&String::from_utf8_lossy(&body), &mut params);
        }
        let keep_alive = match connection.as_deref() {
            Some(c) if c.contains("close") => false,
            Some(c) if c.contains("keep-alive") => true,
            _ => http11,
        };
        self.buf.drain(..body_start + content_length);

        ReadOutcome::Request(Request {
            method,
            path,
            params,
            range,
            keep_alive,
        })
    }
}

pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        206 => "Partial Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}

/// Escribe la línea de estado y las cabeceras comunes.
pub fn write_head(
    w: &mut impl Write,
    status: u16,
    content_type: &str,
    content_length: u64,
    keep_alive: bool,
    extra: &[(&str, String)],
) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {content_length}\r\n\
         Connection: {}\r\nX-Content-Type-Options: nosniff\r\nAccess-Control-Allow-Origin: *\r\n",
        reason(status),
        if keep_alive { "keep-alive" } else { "close" },
    );
    for (name, value) in extra {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    w.write_all(head.as_bytes())
}

/// Respuesta completa con cuerpo en memoria (sin cuerpo si `head_only`).
pub fn write_full(
    w: &mut impl Write,
    status: u16,
    content_type: &str,
    body: &[u8],
    keep_alive: bool,
    head_only: bool,
    extra: &[(&str, String)],
) -> io::Result<()> {
    write_head(
        w,
        status,
        content_type,
        body.len() as u64,
        keep_alive,
        extra,
    )?;
    if !head_only {
        w.write_all(body)?;
    }
    w.flush()
}

/// Rango pedido por `Range` tras validarlo contra la longitud del archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeSpec {
    /// Sin `Range` (o con uno que se ignora): archivo completo, `200`.
    Full,
    /// Rango inclusivo `start..=end`, `206`.
    Partial { start: u64, end: u64 },
    /// Fuera de rango: `416`.
    Unsatisfiable,
}

/// Interpreta una cabecera `Range` de un solo rango de bytes (RFC 9110 §14).
///
/// Las cabeceras mal formadas o con varios rangos se ignoran (se sirve el archivo completo).
pub fn parse_range(header: Option<&str>, len: u64) -> RangeSpec {
    let Some(header) = header else {
        return RangeSpec::Full;
    };
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return RangeSpec::Full;
    };
    if spec.contains(',') {
        return RangeSpec::Full;
    }
    let Some((a, b)) = spec.trim().split_once('-') else {
        return RangeSpec::Full;
    };
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() {
        // Sufijo: últimos `n` bytes.
        let Ok(n) = b.parse::<u64>() else {
            return RangeSpec::Full;
        };
        if n == 0 || len == 0 {
            return RangeSpec::Unsatisfiable;
        }
        let n = n.min(len);
        return RangeSpec::Partial {
            start: len - n,
            end: len - 1,
        };
    }
    let Ok(start) = a.parse::<u64>() else {
        return RangeSpec::Full;
    };
    let end = if b.is_empty() {
        None
    } else {
        match b.parse::<u64>() {
            Ok(e) => Some(e),
            Err(_) => return RangeSpec::Full,
        }
    };
    if let Some(e) = end {
        if e < start {
            return RangeSpec::Full;
        }
    }
    if start >= len {
        return RangeSpec::Unsatisfiable;
    }
    let end = end.map_or(len - 1, |e| e.min(len - 1));
    RangeSpec::Partial { start, end }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_and_plus() {
        assert_eq!(percent_decode("a+b%20c%2F"), "a b c/");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
        assert_eq!(percent_decode("%C3%A1"), "á");
        let mut p = Params::default();
        parse_query("id=1&id=2&u=cx&flag", &mut p);
        assert_eq!(p.all("id"), vec!["1", "2"]);
        assert_eq!(p.get("u"), Some("cx"));
        assert_eq!(p.get("flag"), Some(""));
    }

    #[test]
    fn range_parsing() {
        assert_eq!(parse_range(None, 10), RangeSpec::Full);
        assert_eq!(
            parse_range(Some("bytes=2-5"), 10),
            RangeSpec::Partial { start: 2, end: 5 }
        );
        assert_eq!(
            parse_range(Some("bytes=2-"), 10),
            RangeSpec::Partial { start: 2, end: 9 }
        );
        assert_eq!(
            parse_range(Some("bytes=2-500"), 10),
            RangeSpec::Partial { start: 2, end: 9 }
        );
        assert_eq!(
            parse_range(Some("bytes=-3"), 10),
            RangeSpec::Partial { start: 7, end: 9 }
        );
        assert_eq!(
            parse_range(Some("bytes=-30"), 10),
            RangeSpec::Partial { start: 0, end: 9 }
        );
        assert_eq!(parse_range(Some("bytes=10-"), 10), RangeSpec::Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=-0"), 10), RangeSpec::Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=0-"), 0), RangeSpec::Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=5-2"), 10), RangeSpec::Full);
        assert_eq!(parse_range(Some("bytes=0-1,3-4"), 10), RangeSpec::Full);
        assert_eq!(parse_range(Some("items=0-1"), 10), RangeSpec::Full);
        assert_eq!(parse_range(Some("bytes=x-1"), 10), RangeSpec::Full);
    }
}
