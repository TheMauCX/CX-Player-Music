//! Árbol de respuesta de la API Subsonic serializable a XML (por defecto) y a JSON (`f=json`).
//!
//! En JSON los hijos repetidos (`album`, `song`, `artist`…) se emiten **siempre** como arrays,
//! aunque solo haya uno, y el texto de un elemento (letras) va en la clave `value`, como hace el
//! servidor de referencia.

use serde_json::{Map, Value};

/// Versión de la API Subsonic que se anuncia.
pub const API_VERSION: &str = "1.16.1";
const XMLNS: &str = "http://subsonic.org/restapi";

/// Formato de salida pedido por el cliente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Xml,
    Json,
}

impl Format {
    /// `f=json` (y `jsonp`, que se sirve como JSON sin *callback*) o XML por defecto.
    pub fn from_param(f: Option<&str>) -> Self {
        match f {
            Some(v) if v.eq_ignore_ascii_case("json") || v.eq_ignore_ascii_case("jsonp") => {
                Self::Json
            }
            _ => Self::Xml,
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Xml => "text/xml; charset=utf-8",
            Self::Json => "application/json; charset=utf-8",
        }
    }
}

#[derive(Debug, Clone)]
enum Attr {
    Str(String),
    Int(i64),
    Bool(bool),
}

#[derive(Debug, Clone)]
enum Child {
    One(Elem),
    Many(Vec<Elem>),
}

/// Elemento de la respuesta: atributos, hijos (simples o listas) y texto opcional.
#[derive(Debug, Clone, Default)]
pub struct Elem {
    attrs: Vec<(&'static str, Attr)>,
    children: Vec<(&'static str, Child)>,
    text: Option<String>,
}

impl Elem {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn str(mut self, key: &'static str, value: impl Into<String>) -> Self {
        self.attrs.push((key, Attr::Str(value.into())));
        self
    }

    pub fn opt_str(self, key: &'static str, value: Option<&str>) -> Self {
        match value {
            Some(v) => self.str(key, v),
            None => self,
        }
    }

    pub fn int(mut self, key: &'static str, value: i64) -> Self {
        self.attrs.push((key, Attr::Int(value)));
        self
    }

    pub fn opt_int(self, key: &'static str, value: Option<i64>) -> Self {
        match value {
            Some(v) => self.int(key, v),
            None => self,
        }
    }

    pub fn bool(mut self, key: &'static str, value: bool) -> Self {
        self.attrs.push((key, Attr::Bool(value)));
        self
    }

    /// Añade un hijo único (en JSON, un objeto).
    pub fn child(mut self, name: &'static str, elem: Elem) -> Self {
        self.children.push((name, Child::One(elem)));
        self
    }

    /// Añade una lista de hijos con el mismo nombre (en JSON, siempre un array).
    pub fn list(mut self, name: &'static str, elems: Vec<Elem>) -> Self {
        self.children.push((name, Child::Many(elems)));
        self
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }
}

fn envelope(status: &str) -> Elem {
    Elem::new()
        .str("status", status)
        .str("version", API_VERSION)
        .str("type", "cxplayer")
        .str("serverVersion", env!("CARGO_PKG_VERSION"))
}

/// Respuesta correcta con un elemento de cuerpo opcional.
pub fn ok(body: Option<(&'static str, Elem)>) -> Elem {
    let root = envelope("ok");
    match body {
        Some((name, elem)) => root.child(name, elem),
        None => root,
    }
}

/// Respuesta de error de la API (códigos de la especificación Subsonic).
pub fn failed(code: i64, message: &str) -> Elem {
    envelope("failed").child(
        "error",
        Elem::new().int("code", code).str("message", message),
    )
}

/// Serializa la respuesta completa (`subsonic-response`) en el formato pedido.
pub fn render(root: &Elem, format: Format) -> Vec<u8> {
    match format {
        Format::Xml => to_xml(root).into_bytes(),
        Format::Json => {
            let mut outer = Map::new();
            outer.insert("subsonic-response".to_string(), to_json(root));
            serde_json::to_vec(&Value::Object(outer)).unwrap_or_default()
        }
    }
}

fn to_xml(root: &Elem) -> String {
    let mut out = String::from(r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    write_xml(&mut out, "subsonic-response", root, true);
    out
}

fn push_escaped(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 no admite la mayoría de caracteres de control: se descartan.
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
}

fn write_xml(out: &mut String, name: &str, elem: &Elem, is_root: bool) {
    out.push('<');
    out.push_str(name);
    if is_root {
        out.push_str(" xmlns=\"");
        out.push_str(XMLNS);
        out.push('"');
    }
    for (key, value) in &elem.attrs {
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        match value {
            Attr::Str(s) => push_escaped(out, s),
            Attr::Int(i) => out.push_str(&i.to_string()),
            Attr::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        }
        out.push('"');
    }
    if elem.children.is_empty() && elem.text.is_none() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    if let Some(text) = &elem.text {
        push_escaped(out, text);
    }
    for (child_name, child) in &elem.children {
        match child {
            Child::One(e) => write_xml(out, child_name, e, false),
            Child::Many(list) => {
                for e in list {
                    write_xml(out, child_name, e, false);
                }
            }
        }
    }
    out.push_str("</");
    out.push_str(name);
    out.push('>');
}

fn to_json(elem: &Elem) -> Value {
    let mut map = Map::new();
    for (key, value) in &elem.attrs {
        let v = match value {
            Attr::Str(s) => Value::String(s.clone()),
            Attr::Int(i) => Value::from(*i),
            Attr::Bool(b) => Value::Bool(*b),
        };
        map.insert((*key).to_string(), v);
    }
    for (name, child) in &elem.children {
        let v = match child {
            Child::One(e) => to_json(e),
            Child::Many(list) => Value::Array(list.iter().map(to_json).collect()),
        };
        map.insert((*name).to_string(), v);
    }
    if let Some(text) = &elem.text {
        map.insert("value".to_string(), Value::String(text.clone()));
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escapes_and_lists() {
        let root = ok(Some((
            "albumList2",
            Elem::new().list(
                "album",
                vec![Elem::new()
                    .str("name", "A & <B> \"c\"\u{1}")
                    .int("year", 2000)],
            ),
        )));
        let xml = String::from_utf8(render(&root, Format::Xml)).unwrap();
        assert!(xml.starts_with("<?xml"));
        assert!(xml.contains(r#"xmlns="http://subsonic.org/restapi""#));
        assert!(xml.contains(r#"status="ok""#));
        assert!(xml.contains(r#"<album name="A &amp; &lt;B&gt; &quot;c&quot;" year="2000"/>"#));
    }

    #[test]
    fn json_lists_are_arrays_and_text_is_value() {
        let root = ok(Some((
            "searchResult3",
            Elem::new()
                .list("song", vec![Elem::new().str("id", "tr-1")])
                .child("lyrics", Elem::new().text("la la")),
        )));
        let v: Value = serde_json::from_slice(&render(&root, Format::Json)).unwrap();
        let body = &v["subsonic-response"]["searchResult3"];
        assert!(body["song"].is_array());
        assert_eq!(body["song"][0]["id"], "tr-1");
        assert_eq!(body["lyrics"]["value"], "la la");
        let err: Value = serde_json::from_slice(&render(&failed(40, "x"), Format::Json)).unwrap();
        assert_eq!(err["subsonic-response"]["status"], "failed");
        assert_eq!(err["subsonic-response"]["error"]["code"], 40);
    }
}
