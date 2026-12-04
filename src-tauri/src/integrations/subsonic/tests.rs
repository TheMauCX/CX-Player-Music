//! Tests de integración del servidor Subsonic: puerto aleatorio en `127.0.0.1`, base de datos en
//! memoria y almacén de secretos en memoria (nunca la red real ni el Credential Manager).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::auth::{token_for, Credentials};
use super::*;
use crate::db::Db;
use crate::error::ErrorCode;
use crate::integrations::secrets::MemoryStore;

const COVER_HASH: &str = "0123456789abcdef0123456789abcdef01234567";
const PASSWORD: &str = "sesame";

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    core: Arc<SubsonicCore>,
    db: Arc<Db>,
    addr: SocketAddr,
    audio: Vec<u8>,
    dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.core.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_dir() -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "cx-subsonic-test-{}-{n}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn setup_core(store: Arc<MemoryStore>) -> (Arc<SubsonicCore>, Arc<Db>, Vec<u8>, PathBuf) {
    let dir = temp_dir();
    let music = dir.join("music");
    let covers = dir.join("covers");
    std::fs::create_dir_all(&music).unwrap();
    std::fs::create_dir_all(&covers).unwrap();

    let audio: Vec<u8> = (0..200u32).map(|i| (i % 251) as u8).collect();
    let song = music.join("song.mp3");
    std::fs::write(&song, &audio).unwrap();
    std::fs::write(music.join("song.lrc"), "[00:01.00]Hola mundo\n").unwrap();
    std::fs::write(dir.join("secret.txt"), "TOP-SECRET").unwrap();
    let outside = dir.join("outside.mp3");
    std::fs::write(&outside, "OUTSIDE-AUDIO").unwrap();
    let cover = covers.join(format!("{COVER_HASH}.jpg"));
    std::fs::write(&cover, "JPEGDATA").unwrap();

    let db = Arc::new(Db::open_in_memory().unwrap());
    let (music_s, song_s, outside_s, cover_s) = (
        music.to_string_lossy().to_string(),
        song.to_string_lossy().to_string(),
        outside.to_string_lossy().to_string(),
        cover.to_string_lossy().to_string(),
    );
    db.write(|conn| {
        conn.execute(
            "INSERT INTO root (id, path, kind, added_at) VALUES (1, ?1, 'local', 0);",
            [&music_s],
        )?;
        conn.execute(
            "INSERT INTO artwork (id, hash, cache_path) VALUES (1, ?1, ?2);",
            [COVER_HASH, cover_s.as_str()],
        )?;
        conn.execute(
            "INSERT INTO track (id, root_id, path, size, mtime, title, artist, album, year,
                                duration_ms, artwork_id, added_at)
             VALUES (1, 1, ?1, 200, 0, 'Canción', 'Artista', 'Disco', 2020, 1000, 1, 100);",
            [&song_s],
        )?;
        // Pista registrada fuera de su raíz: nunca debe servirse.
        conn.execute(
            "INSERT INTO track (id, root_id, path, size, mtime, title, artist, album, added_at)
             VALUES (2, 1, ?1, 13, 0, 'Fuera', 'Otro', 'Fuera', 50);",
            [&outside_s],
        )?;
        Ok(())
    })
    .unwrap();

    let core = SubsonicCore::new(Arc::clone(&db), covers, store, Box::new(|_| {}));
    (core, db, audio, dir)
}

fn setup() -> Fixture {
    setup_with_guard(guard::GuardConfig::default())
}

fn setup_with_guard(guard_config: guard::GuardConfig) -> Fixture {
    let store = Arc::new(MemoryStore::new());
    store.set(ACCOUNT_SUBSONIC, PASSWORD).unwrap();
    let (core, db, audio, dir) = setup_core(store);
    core.set_guard_config(guard_config);
    core.start_on(
        "127.0.0.1:0".parse().unwrap(),
        SubsonicServerConfig {
            enabled: true,
            ..SubsonicServerConfig::default()
        },
        Credentials {
            username: "cx".to_string(),
            password: PASSWORD.to_string(),
        },
    )
    .unwrap();
    let addr = core.local_addr().unwrap();
    assert!(addr.ip().is_loopback());
    Fixture {
        core,
        db,
        addr,
        audio,
        dir,
    }
}

fn auth_query() -> String {
    let salt = "a1b2c3";
    format!(
        "u=cx&t={}&s={salt}&v=1.16.1&c=cx-test",
        token_for(PASSWORD, salt)
    )
}

struct Resp {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn parse_resp(raw: &[u8]) -> Resp {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("respuesta sin cabeceras");
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    Resp {
        status,
        headers,
        body: raw[end + 4..].to_vec(),
    }
}

/// Lee exactamente una respuesta (cabeceras + `Content-Length`) de una conexión persistente.
fn read_one(s: &mut TcpStream, buf: &mut Vec<u8>) -> Resp {
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = parse_resp(&buf[..end + 4]);
            let len: usize = head.header("Content-Length").unwrap().parse().unwrap();
            if buf.len() >= end + 4 + len {
                let resp = parse_resp(&buf[..end + 4 + len]);
                buf.drain(..end + 4 + len);
                return resp;
            }
        }
        let n = s.read(&mut chunk).unwrap();
        assert!(n > 0, "conexión cerrada antes de tiempo");
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn request(addr: SocketAddr, method: &str, target: &str, extra: &[(&str, &str)]) -> Resp {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut req = format!("{method} {target} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n");
    for (k, v) in extra {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    parse_resp(&raw)
}

fn get(addr: SocketAddr, target: &str) -> Resp {
    request(addr, "GET", target, &[])
}

#[test]
fn ping_without_auth_is_ok() {
    let fx = setup();
    let r = get(fx.addr, "/rest/ping.view?v=1.16.1&c=test");
    assert_eq!(r.status, 200);
    assert!(r.text().contains(r#"status="ok""#), "{}", r.text());
    let r = get(fx.addr, "/rest/ping?f=json");
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v["subsonic-response"]["status"], "ok");
    assert_eq!(v["subsonic-response"]["version"], "1.16.1");
}

#[test]
fn auth_is_required_and_checked() {
    let fx = setup();
    let missing = get(fx.addr, "/rest/getAlbumList2?type=newest");
    assert!(missing.text().contains(r#"status="failed""#));
    assert!(missing.text().contains(r#"code="10""#));

    let wrong_token = token_for("otra", "a1b2c3");
    let wrong = get(
        fx.addr,
        &format!("/rest/getAlbumList2?type=newest&u=cx&t={wrong_token}&s=a1b2c3"),
    );
    assert!(wrong.text().contains(r#"code="40""#), "{}", wrong.text());

    let wrong_user = get(
        fx.addr,
        &format!(
            "/rest/getAlbumList2?type=newest&u=root&t={}&s=a1b2c3",
            token_for(PASSWORD, "a1b2c3")
        ),
    );
    assert!(wrong_user.text().contains(r#"code="40""#));

    let ok = get(
        fx.addr,
        &format!("/rest/getAlbumList2?type=newest&{}", auth_query()),
    );
    assert!(ok.text().contains(r#"status="ok""#), "{}", ok.text());
    // La contraseña nunca aparece en las respuestas.
    assert!(!ok.text().contains(PASSWORD));

    // Compatibilidad: `p=enc:<hex>`.
    let enc = get(fx.addr, "/rest/getLicense?u=cx&p=enc:736573616d65");
    assert!(enc.text().contains(r#"valid="true""#), "{}", enc.text());
}

#[test]
fn album_list_browse_and_search() {
    let fx = setup();
    let r = get(
        fx.addr,
        &format!(
            "/rest/getAlbumList2?type=alphabeticalByName&size=10&f=json&{}",
            auth_query()
        ),
    );
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
    let albums = v["subsonic-response"]["albumList2"]["album"]
        .as_array()
        .unwrap();
    assert_eq!(albums.len(), 2);
    assert_eq!(albums[0]["name"], "Disco");
    assert_eq!(albums[0]["coverArt"], albums[0]["id"]);
    let album_id = albums[0]["id"].as_str().unwrap().to_string();
    let artist_id = albums[0]["artistId"].as_str().unwrap().to_string();
    assert!(album_id.starts_with("al-"));

    let r = get(
        fx.addr,
        &format!("/rest/getAlbum?id={album_id}&f=json&{}", auth_query()),
    );
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
    let songs = v["subsonic-response"]["album"]["song"].as_array().unwrap();
    assert_eq!(songs.len(), 1);
    assert_eq!(songs[0]["id"], "tr-1");
    assert_eq!(songs[0]["title"], "Canción");
    assert_eq!(songs[0]["suffix"], "mp3");
    assert!(
        songs[0].get("path").is_none(),
        "no se exponen rutas locales"
    );

    let r = get(
        fx.addr,
        &format!("/rest/getArtist?id={artist_id}&{}", auth_query()),
    );
    assert!(r.text().contains(r#"name="Disco""#), "{}", r.text());

    let r = get(fx.addr, &format!("/rest/getArtists?{}", auth_query()));
    assert!(r.text().contains(r#"<index name="A">"#), "{}", r.text());

    let r = get(
        fx.addr,
        &format!("/rest/search3?query=cancion&f=json&{}", auth_query()),
    );
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v["subsonic-response"]["searchResult3"]["song"][0]["id"],
        "tr-1"
    );

    let r = get(
        fx.addr,
        &format!(
            "/rest/search3?query=%22%22&songCount=10&f=json&{}",
            auth_query()
        ),
    );
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v["subsonic-response"]["searchResult3"]["song"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let r = get(
        fx.addr,
        &format!("/rest/getSong?id=tr-999&{}", auth_query()),
    );
    assert!(r.text().contains(r#"code="70""#));

    let r = get(
        fx.addr,
        &format!(
            "/rest/getLyrics?artist=Artista&title=Canci%C3%B3n&{}",
            auth_query()
        ),
    );
    assert!(r.text().contains("Hola mundo"), "{}", r.text());
}

#[test]
fn stream_serves_full_file_and_ranges() {
    let fx = setup();
    let base = format!("/rest/stream.view?id=tr-1&{}", auth_query());

    let full = get(fx.addr, &base);
    assert_eq!(full.status, 200);
    assert_eq!(full.header("Content-Type"), Some("audio/mpeg"));
    assert_eq!(full.header("Accept-Ranges"), Some("bytes"));
    assert_eq!(full.body, fx.audio);

    let part = request(fx.addr, "GET", &base, &[("Range", "bytes=10-19")]);
    assert_eq!(part.status, 206);
    assert_eq!(part.header("Content-Range"), Some("bytes 10-19/200"));
    assert_eq!(part.header("Content-Length"), Some("10"));
    assert_eq!(part.body, fx.audio[10..20].to_vec());

    let open = request(fx.addr, "GET", &base, &[("Range", "bytes=190-")]);
    assert_eq!(open.status, 206);
    assert_eq!(open.body, fx.audio[190..].to_vec());

    let suffix = request(fx.addr, "GET", &base, &[("Range", "bytes=-5")]);
    assert_eq!(suffix.header("Content-Range"), Some("bytes 195-199/200"));

    let bad = request(fx.addr, "GET", &base, &[("Range", "bytes=500-")]);
    assert_eq!(bad.status, 416);
    assert_eq!(bad.header("Content-Range"), Some("bytes */200"));
    assert!(bad.body.is_empty());

    let head = request(fx.addr, "HEAD", &base, &[]);
    assert_eq!(head.status, 200);
    assert_eq!(head.header("Content-Length"), Some("200"));
    assert!(head.body.is_empty());

    // Al terminar no queda ningún stream activo.
    assert_eq!(fx.core.status().active_streams, 0);
}

#[test]
fn path_traversal_and_foreign_paths_are_rejected() {
    let fx = setup();
    let auth = auth_query();
    let attempts = [
        format!("/rest/stream?id=..%2F..%2Fsecret.txt&{auth}"),
        format!("/rest/stream?id=tr-1%2F..%2F..%2Fsecret.txt&{auth}"),
        format!("/rest/stream?id=C:%5CWindows%5Cwin.ini&{auth}"),
        format!("/rest/stream?path=..%2Fsecret.txt&{auth}"),
        format!("/rest/getCoverArt?id=..%2F..%2Fsecret.txt&{auth}"),
        format!("/rest/getCoverArt?id=al-..%2F..%2Fsecret&{auth}"),
        format!("/rest/../secret.txt?{auth}"),
        format!("/rest/..%2Fsecret.txt?{auth}"),
        // Pista registrada fuera de su raíz.
        format!("/rest/stream?id=tr-2&{auth}"),
    ];
    for target in attempts {
        let r = get(fx.addr, &target);
        let text = r.text();
        assert!(!text.contains("TOP-SECRET"), "{target}: {text}");
        assert!(!text.contains("OUTSIDE-AUDIO"), "{target}: {text}");
        assert!(
            r.status == 404 || text.contains(r#"status="failed""#),
            "{target}: {} {text}",
            r.status
        );
    }
}

#[test]
fn cover_art_comes_from_cache() {
    let fx = setup();
    let r = get(
        fx.addr,
        &format!("/rest/getCoverArt?id=tr-1&{}", auth_query()),
    );
    assert_eq!(r.status, 200);
    assert_eq!(r.header("Content-Type"), Some("image/jpeg"));
    assert_eq!(r.body, b"JPEGDATA");
    let r = get(
        fx.addr,
        &format!("/rest/getCoverArt?id=tr-2&{}", auth_query()),
    );
    assert!(r.text().contains(r#"code="70""#));
}

#[test]
fn scrobble_records_listen_only_on_submission() {
    let fx = setup();
    let plays = || {
        fx.db
            .read(|c| {
                Ok(
                    c.query_row("SELECT play_count FROM track WHERE id = 1;", [], |r| {
                        r.get::<_, i64>(0)
                    })?,
                )
            })
            .unwrap()
    };
    let r = get(
        fx.addr,
        &format!("/rest/scrobble?id=tr-1&submission=false&{}", auth_query()),
    );
    assert!(r.text().contains(r#"status="ok""#));
    assert_eq!(plays(), 0);
    let r = get(
        fx.addr,
        &format!("/rest/scrobble?id=tr-1&time=1700000000000&{}", auth_query()),
    );
    assert!(r.text().contains(r#"status="ok""#), "{}", r.text());
    assert_eq!(plays(), 1);
    let last: i64 = fx
        .db
        .read(|c| {
            Ok(
                c.query_row("SELECT last_played_at FROM track WHERE id = 1;", [], |r| {
                    r.get(0)
                })?,
            )
        })
        .unwrap();
    assert_eq!(last, 1_700_000_000);
}

#[test]
fn keep_alive_and_limits() {
    let fx = setup();
    let mut s = TcpStream::connect(fx.addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let one = "GET /rest/ping HTTP/1.1\r\nHost: t\r\n\r\n";
    s.write_all(format!("{one}{one}").as_bytes()).unwrap();
    let mut buf = Vec::new();
    for _ in 0..2 {
        let r = read_one(&mut s, &mut buf);
        assert_eq!(r.status, 200);
        assert_eq!(r.header("Connection"), Some("keep-alive"));
        assert!(r.text().contains(r#"status="ok""#));
    }

    // Cabeceras demasiado grandes → 431.
    let mut s = TcpStream::connect(fx.addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let big = format!(
        "GET /rest/ping HTTP/1.1\r\nX-Big: {}\r\n\r\n",
        "a".repeat(http::MAX_HEADER_BYTES + 10)
    );
    let _ = s.write_all(big.as_bytes());
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    assert!(String::from_utf8_lossy(&raw).starts_with("HTTP/1.1 431"));

    // Transfer-Encoding no se admite.
    let r = request(
        fx.addr,
        "POST",
        "/rest/ping",
        &[("Transfer-Encoding", "chunked")],
    );
    assert_eq!(r.status, 501);

    // Formulario POST.
    let mut s = TcpStream::connect(fx.addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let body = auth_query();
    let req = format!(
        "POST /rest/getLicense HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    assert!(parse_resp(&raw).text().contains(r#"valid="true""#));
}

#[test]
fn stream_slots_are_bounded() {
    let counter = AtomicU32::new(0);
    for _ in 0..MAX_STREAMS {
        assert!(try_acquire(&counter, MAX_STREAMS));
    }
    assert!(!try_acquire(&counter, MAX_STREAMS));
    counter.fetch_sub(1, Ordering::AcqRel);
    assert!(try_acquire(&counter, MAX_STREAMS));
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn default_settings_open_no_port_and_password_is_required() {
    let store = Arc::new(MemoryStore::new());
    let (core, db, _audio, dir) = setup_core(Arc::clone(&store));

    // Ajustes por defecto: apagado, sin puerto.
    let status = core.apply(&SubsonicServerConfig::default(), false);
    assert!(!status.running);
    assert!(status.address.is_none());
    assert!(core.local_addr().is_none());

    // Activado sin contraseña: no arranca.
    let port = free_port();
    let config = SubsonicServerConfig {
        enabled: true,
        port,
        bind_lan: false,
        username: "cx".to_string(),
    };
    let status = core.apply(&config, false);
    assert!(!status.running);
    assert_eq!(status.error.as_deref(), Some(MISSING_PASSWORD));
    let err = core.configure(config.clone(), None).unwrap_err();
    assert_eq!(err.code(), ErrorCode::AuthError);

    // Puerto fuera de rango.
    let err = core
        .configure(
            SubsonicServerConfig {
                port: 80,
                ..config.clone()
            },
            None,
        )
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::InvalidInput);

    // Con contraseña: arranca solo en 127.0.0.1 y guarda la configuración (no la contraseña).
    let status = core
        .configure(config.clone(), Some("pw-123".to_string()))
        .unwrap();
    assert!(status.running, "{status:?}");
    assert_eq!(status.address, Some(format!("http://127.0.0.1:{port}")));
    assert!(core.local_addr().unwrap().ip().is_loopback());
    assert_eq!(
        store.get(ACCOUNT_SUBSONIC).unwrap().as_deref(),
        Some("pw-123")
    );
    let raw_settings: String = db
        .read(|c| {
            Ok(
                c.query_row("SELECT value FROM kv WHERE key = 'settings';", [], |r| {
                    r.get(0)
                })?,
            )
        })
        .unwrap();
    assert!(!raw_settings.contains("pw-123"));
    let saved = db.read(repo_tracks::get_settings).unwrap();
    assert_eq!(saved.subsonic_server, config);

    // Apagar cierra el puerto.
    let status = core
        .configure(
            SubsonicServerConfig {
                enabled: false,
                ..config
            },
            None,
        )
        .unwrap();
    assert!(!status.running);
    assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());

    core.stop();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn brute_force_blocks_ip_until_expiry_and_success_resets() {
    let fx = setup_with_guard(guard::GuardConfig {
        base_block: Duration::from_millis(300),
        max_block: Duration::from_secs(2),
        ..guard::GuardConfig::default()
    });
    let wrong = format!(
        "/rest/getLicense?u=cx&t={}&s=a1b2c3",
        token_for("incorrecta", "a1b2c3")
    );
    let good = format!("/rest/getLicense?{}", auth_query());

    // Un acceso correcto reinicia el contador: 4 fallos + éxito + 4 fallos no bloquean.
    for _ in 0..4 {
        assert!(get(fx.addr, &wrong).text().contains(r#"code="40""#));
    }
    assert!(get(fx.addr, &good).text().contains(r#"valid="true""#));
    for _ in 0..4 {
        assert!(get(fx.addr, &wrong).text().contains(r#"code="40""#));
    }
    assert!(get(fx.addr, &good).text().contains(r#"valid="true""#));

    // 5 fallos seguidos → la 6.ª petición, aun con credenciales correctas, se rechaza.
    for _ in 0..5 {
        get(fx.addr, &wrong);
    }
    let blocked = get(fx.addr, &good);
    assert!(
        blocked.text().contains(r#"code="40""#),
        "{}",
        blocked.text()
    );
    assert!(blocked.text().contains("Demasiados intentos"));
    let blocked_stream = get(fx.addr, &format!("/rest/stream?id=tr-1&{}", auth_query()));
    assert!(blocked_stream.text().contains(r#"code="40""#));
    // `ping` responde (no evalúa credenciales) pero no levanta el bloqueo.
    let ping = get(fx.addr, &format!("/rest/ping?{}", auth_query()));
    assert!(ping.text().contains(r#"status="ok""#));
    assert!(get(fx.addr, &good).text().contains("Demasiados intentos"));

    // Tras expirar el bloqueo (300 ms en este test) vuelve a funcionar.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let r = get(fx.addr, &good);
        if r.text().contains(r#"valid="true""#) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "el bloqueo no expiró");
    }
}
