use std::time::{Duration, Instant};

use crate::db::backup;
use crate::db::repo_playlists;
use crate::db::repo_tracks::{self, TrackUpsert};
use crate::db::Db;
use crate::state::{
    RootKind, Settings, SmartPlaylistRules, SmartRule, SmartRuleField, SmartRuleOp, SortDir,
    SortKey, ThemeMode, TrackLink, TrackPatch, TracksQueryParams, UiStyle, VisualizerMode,
};

#[test]
fn test_upsert_by_path() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let track_data = TrackUpsert {
        root_id: root.id,
        path: "C:/Music/song1.mp3".to_string(),
        size: 5_000_000,
        mtime: 1_700_000_000,
        ctime: None,
        title: Some("Original Title".to_string()),
        artist: Some("Original Artist".to_string()),
        album: Some("Original Album".to_string()),
        album_artist: Some("Original Artist".to_string()),
        track_no: Some(1),
        disc_no: Some(1),
        year: Some(2023),
        genre: Some("Rock".to_string()),
        duration_ms: Some(210_000),
        sample_rate: Some(44100),
        bitrate: Some(320),
        codec: Some("mp3".to_string()),
        artwork_id: None,
        replaygain_db: Some(-1.5),
        waveform: None,
    };

    let id1 = db
        .write(|conn| repo_tracks::upsert_track(conn, &track_data))
        .unwrap();
    db.write(|conn| repo_tracks::set_track_favorite(conn, id1, true))
        .unwrap();
    db.write(|conn| repo_tracks::set_track_missing(conn, id1, true))
        .unwrap();

    let mut updated_data = track_data.clone();
    updated_data.title = Some("New Title".to_string());
    updated_data.album = Some("New Album".to_string());
    updated_data.size = 5_100_000;

    let id2 = db
        .write(|conn| repo_tracks::upsert_track(conn, &updated_data))
        .unwrap();
    assert_eq!(id1, id2, "Upsert must preserve existing track ID");

    let detail = db
        .read(|conn| repo_tracks::get_track_detail(conn, id1))
        .unwrap();
    assert_eq!(detail.title.as_deref(), Some("New Title"));
    assert_eq!(detail.album.as_deref(), Some("New Album"));
    assert_eq!(detail.size, 5_100_000);
    assert!(detail.favorite, "Favorite must not be reset on upsert");
    assert!(!detail.missing, "Missing must be reset to false on upsert");
}

#[test]
fn test_search_without_accents() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let track1 = TrackUpsert {
        root_id: root.id,
        path: "C:/Music/cancion.mp3".to_string(),
        size: 1000,
        mtime: 1000,
        ctime: None,
        title: Some("Canción del Verano".to_string()),
        artist: Some("José & María".to_string()),
        album: Some("Álbum Mágico".to_string()),
        album_artist: Some("José & María".to_string()),
        track_no: Some(1),
        disc_no: Some(1),
        year: Some(2024),
        genre: Some("Pop Español".to_string()),
        duration_ms: Some(180_000),
        sample_rate: Some(44100),
        bitrate: Some(320),
        codec: Some("mp3".to_string()),
        artwork_id: None,
        replaygain_db: None,
        waveform: None,
    };
    db.write(|conn| repo_tracks::upsert_track(conn, &track1))
        .unwrap();

    let q1 = TracksQueryParams {
        search: Some("cancion".to_string()),
        limit: 10,
        ..Default::default()
    };
    let res1 = db
        .read(|conn| repo_tracks::tracks_query(conn, &q1))
        .unwrap();
    assert_eq!(res1.total, 1);
    assert_eq!(res1.items[0].title.as_deref(), Some("Canción del Verano"));

    let q2 = TracksQueryParams {
        search: Some("jose".to_string()),
        ..q1.clone()
    };
    let res2 = db
        .read(|conn| repo_tracks::tracks_query(conn, &q2))
        .unwrap();
    assert_eq!(res2.total, 1);

    let q3 = TracksQueryParams {
        search: Some("maria".to_string()),
        ..q1.clone()
    };
    let res3 = db
        .read(|conn| repo_tracks::tracks_query(conn, &q3))
        .unwrap();
    assert_eq!(res3.total, 1);

    let q4 = TracksQueryParams {
        search: Some("album magico".to_string()),
        ..q1.clone()
    };
    let res4 = db
        .read(|conn| repo_tracks::tracks_query(conn, &q4))
        .unwrap();
    assert_eq!(res4.total, 1);

    let q5 = TracksQueryParams {
        search: Some("canción".to_string()),
        ..q1
    };
    let res5 = db
        .read(|conn| repo_tracks::tracks_query(conn, &q5))
        .unwrap();
    assert_eq!(res5.total, 1);
}

#[test]
fn test_pagination() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let mut tracks = Vec::new();
    for i in 0..25 {
        tracks.push(TrackUpsert {
            root_id: root.id,
            path: format!("C:/Music/track_{i:02}.mp3"),
            size: 1000,
            mtime: 1000 + i,
            ctime: None,
            title: Some(format!("Track {i:02}")),
            artist: Some("Test Artist".to_string()),
            album: Some("Test Album".to_string()),
            album_artist: Some("Test Artist".to_string()),
            track_no: Some(i as i32 + 1),
            disc_no: Some(1),
            year: Some(2020),
            genre: Some("Rock".to_string()),
            duration_ms: Some(200_000),
            sample_rate: Some(44100),
            bitrate: Some(320),
            codec: Some("mp3".to_string()),
            artwork_id: None,
            replaygain_db: None,
            waveform: None,
        });
    }
    db.write(|conn| repo_tracks::upsert_tracks_batch(conn, &tracks))
        .unwrap();

    let q1 = TracksQueryParams {
        sort: Some(SortKey::Title),
        dir: Some(SortDir::Asc),
        limit: 10,
        ..Default::default()
    };
    let res1 = db
        .read(|conn| repo_tracks::tracks_query(conn, &q1))
        .unwrap();
    assert_eq!(res1.total, 25);
    assert_eq!(res1.items.len(), 10);
    assert_eq!(res1.items[0].title.as_deref(), Some("Track 00"));

    let q2 = TracksQueryParams {
        offset: 10,
        ..q1.clone()
    };
    let res2 = db
        .read(|conn| repo_tracks::tracks_query(conn, &q2))
        .unwrap();
    assert_eq!(res2.total, 25);
    assert_eq!(res2.items.len(), 10);
    assert_eq!(res2.items[0].title.as_deref(), Some("Track 10"));

    let q3 = TracksQueryParams {
        offset: 20,
        ..q1.clone()
    };
    let res3 = db
        .read(|conn| repo_tracks::tracks_query(conn, &q3))
        .unwrap();
    assert_eq!(res3.total, 25);
    assert_eq!(res3.items.len(), 5);

    let q4 = TracksQueryParams { offset: 30, ..q1 };
    let res4 = db
        .read(|conn| repo_tracks::tracks_query(conn, &q4))
        .unwrap();
    assert_eq!(res4.total, 25);
    assert_eq!(res4.items.len(), 0);
}

#[test]
fn test_favorites() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let track1 = TrackUpsert {
        root_id: root.id,
        path: "C:/Music/fav.mp3".to_string(),
        size: 1000,
        mtime: 1000,
        ctime: None,
        title: Some("Fav Track".to_string()),
        artist: None,
        album: None,
        album_artist: None,
        track_no: None,
        disc_no: None,
        year: None,
        genre: None,
        duration_ms: None,
        sample_rate: None,
        bitrate: None,
        codec: None,
        artwork_id: None,
        replaygain_db: None,
        waveform: None,
    };
    let id = db
        .write(|conn| repo_tracks::upsert_track(conn, &track1))
        .unwrap();

    let q = TracksQueryParams {
        limit: 10,
        favorites_only: Some(true),
        ..Default::default()
    };
    let res0 = db.read(|conn| repo_tracks::tracks_query(conn, &q)).unwrap();
    assert_eq!(res0.total, 0);

    db.write(|conn| repo_tracks::set_track_favorite(conn, id, true))
        .unwrap();
    let res1 = db.read(|conn| repo_tracks::tracks_query(conn, &q)).unwrap();
    assert_eq!(res1.total, 1);
    assert_eq!(res1.items[0].id, id);

    db.write(|conn| repo_tracks::set_track_favorite(conn, id, false))
        .unwrap();
    let res2 = db.read(|conn| repo_tracks::tracks_query(conn, &q)).unwrap();
    assert_eq!(res2.total, 0);
}

#[test]
fn test_playlist_fractional_reordering() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let t1 = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Music/t1.mp3".to_string(),
                    size: 100,
                    mtime: 100,
                    ctime: None,
                    title: Some("Track 1".to_string()),
                    artist: None,
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: None,
                    duration_ms: None,
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    let t2 = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Music/t2.mp3".to_string(),
                    size: 100,
                    mtime: 100,
                    ctime: None,
                    title: Some("Track 2".to_string()),
                    artist: None,
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: None,
                    duration_ms: None,
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    let t3 = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Music/t3.mp3".to_string(),
                    size: 100,
                    mtime: 100,
                    ctime: None,
                    title: Some("Track 3".to_string()),
                    artist: None,
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: None,
                    duration_ms: None,
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    let pl = db
        .write(|conn| repo_playlists::create_playlist(conn, "My Playlist", None))
        .unwrap();
    db.write(|conn| repo_playlists::add_tracks_to_playlist(conn, pl.id, &[t1, t2, t3]))
        .unwrap();

    let q = TracksQueryParams {
        limit: 10,
        playlist_id: Some(pl.id),
        ..Default::default()
    };
    let res = db.read(|conn| repo_tracks::tracks_query(conn, &q)).unwrap();
    assert_eq!(res.items.len(), 3);
    assert_eq!(res.items[0].id, t1);
    assert_eq!(res.items[1].id, t2);
    assert_eq!(res.items[2].id, t3);

    // Mover t3 entre t1 y t2 (posición fraccionaria = 1.5)
    let new_pos = db
        .write(|conn| repo_playlists::reorder_track_between(conn, pl.id, t3, Some(1.0), Some(2.0)))
        .unwrap();
    assert_eq!(new_pos, 1.5);

    let res_reordered = db.read(|conn| repo_tracks::tracks_query(conn, &q)).unwrap();
    assert_eq!(res_reordered.items[0].id, t1);
    assert_eq!(res_reordered.items[1].id, t3);
    assert_eq!(res_reordered.items[2].id, t2);

    // Mover t2 antes de t1 (posición fraccionaria = 0.5)
    let first_pos = db
        .write(|conn| repo_playlists::reorder_track_between(conn, pl.id, t2, None, Some(1.0)))
        .unwrap();
    assert_eq!(first_pos, 0.5);

    let res_first = db.read(|conn| repo_tracks::tracks_query(conn, &q)).unwrap();
    assert_eq!(res_first.items[0].id, t2);
    assert_eq!(res_first.items[0].id, t2);
    assert_eq!(res_first.items[1].id, t1);
    assert_eq!(res_first.items[2].id, t3);

    // Rebalancear a enteros
    db.write(|conn| repo_playlists::rebalance_playlist_tracks(conn, pl.id))
        .unwrap();
    let res_balanced = db.read(|conn| repo_tracks::tracks_query(conn, &q)).unwrap();
    assert_eq!(res_balanced.items[0].id, t2);
    assert_eq!(res_balanced.items[1].id, t1);
    assert_eq!(res_balanced.items[2].id, t3);
}

#[test]
fn test_performance_10k_rows() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let mut tracks = Vec::with_capacity(10_000);
    for i in 0..10_000i32 {
        tracks.push(TrackUpsert {
            root_id: root.id,
            path: format!("C:/Music/track_{i:05}.mp3"),
            size: 4_000_000 + (i as i64 * 100),
            mtime: 1_700_000_000 + i as i64,
            ctime: None,
            title: Some(format!("Track Title {i}")),
            artist: Some(format!("Artist {}", i % 100)),
            album: Some(format!("Album {}", i % 500)),
            album_artist: Some(format!("Artist {}", i % 100)),
            track_no: Some((i % 20) + 1),
            disc_no: Some(1),
            year: Some(2000 + (i % 25)),
            genre: Some("Rock".to_string()),
            duration_ms: Some(180_000 + (i as i64 * 10)),
            sample_rate: Some(44100),
            bitrate: Some(320),
            codec: Some("mp3".to_string()),
            artwork_id: None,
            replaygain_db: None,
            waveform: None,
        });
    }

    db.write(|conn| repo_tracks::upsert_tracks_batch(conn, &tracks))
        .unwrap();

    let q_sort = TracksQueryParams {
        sort: Some(SortKey::Artist),
        dir: Some(SortDir::Asc),
        offset: 500,
        limit: 50,
        ..Default::default()
    };

    let start_sort = Instant::now();
    let res_sort = db
        .read(|conn| repo_tracks::tracks_query(conn, &q_sort))
        .unwrap();
    let elapsed_sort = start_sort.elapsed();

    assert_eq!(res_sort.total, 10_000);
    assert_eq!(res_sort.items.len(), 50);
    assert!(
        elapsed_sort < Duration::from_millis(30),
        "tracks_query with sort took {elapsed_sort:?}, expected < 30ms"
    );

    let q_search = TracksQueryParams {
        search: Some("Track Title 99".to_string()),
        limit: 50,
        ..Default::default()
    };

    let start_search = Instant::now();
    let res_search = db
        .read(|conn| repo_tracks::tracks_query(conn, &q_search))
        .unwrap();
    let elapsed_search = start_search.elapsed();

    assert!(res_search.total >= 1);
    eprintln!(
        "[PERF] 10k rows -> sort query: {elapsed_sort:?}, FTS5 search query: {elapsed_search:?}"
    );
    assert!(
        elapsed_search < Duration::from_millis(30),
        "tracks_query with FTS5 search took {elapsed_search:?}, expected < 30ms"
    );
}

#[test]
fn test_kv_and_settings() {
    let db = Db::open_in_memory().unwrap();
    let settings_default = db.read(repo_tracks::get_settings).unwrap();
    assert_eq!(settings_default.theme, ThemeMode::Dark);
    assert_eq!(settings_default.ui_style, UiStyle::Neumorphic);

    let updated = Settings {
        ui_style: UiStyle::RetroJp,
        theme: ThemeMode::Light,
        high_contrast: true,
        close_to_tray: false,
        maucx_halo: false,
        visualizer_mode: VisualizerMode::SmileCurve,
        rescan_interval_minutes: 15,
        ..Default::default()
    };
    db.write(|conn| repo_tracks::set_settings(conn, &updated))
        .unwrap();

    let read_back = db.read(repo_tracks::get_settings).unwrap();
    assert_eq!(read_back, updated);
    assert_eq!(read_back.ui_style, UiStyle::RetroJp);

    // Verificar serialización kebab-case en JSON almacenado en kv
    let raw_json = db
        .read(|conn| repo_tracks::kv_get(conn, "settings"))
        .unwrap()
        .expect("settings key must exist in kv");
    assert!(raw_json.contains(r#""uiStyle":"retro-jp""#));
}

#[test]
fn test_settings_ui_style_bw_persistence_and_serde() {
    let db = Db::open_in_memory().unwrap();

    // Serialización y deserialización directa de UiStyle::Bw -> "bw"
    assert_eq!(serde_json::to_string(&UiStyle::Bw).unwrap(), r#""bw""#);
    assert_eq!(
        serde_json::from_str::<UiStyle>(r#""bw""#).unwrap(),
        UiStyle::Bw
    );

    // Persistencia en SQLite (kv) con polaridad oscura y clara
    for theme in [ThemeMode::Dark, ThemeMode::Light] {
        let bw_settings = Settings {
            ui_style: UiStyle::Bw,
            theme,
            ..Default::default()
        };
        db.write(|conn| repo_tracks::set_settings(conn, &bw_settings))
            .unwrap();

        let loaded = db.read(repo_tracks::get_settings).unwrap();
        assert_eq!(loaded.ui_style, UiStyle::Bw);
        assert_eq!(loaded.theme, theme);

        let raw_json = db
            .read(|conn| repo_tracks::kv_get(conn, "settings"))
            .unwrap()
            .expect("settings key must exist in kv");
        assert!(raw_json.contains(r#""uiStyle":"bw""#));
    }

    // Deserialización explícita desde JSON externo
    let bw_json = r#"{
        "uiStyle": "bw",
        "theme": "light",
        "highContrast": true,
        "closeToTray": true,
        "maucxHalo": false,
        "visualizerMode": "bars",
        "rescanIntervalMinutes": 30
    }"#;
    let parsed: Settings = serde_json::from_str(bw_json).unwrap();
    assert_eq!(parsed.ui_style, UiStyle::Bw);
    assert_eq!(parsed.theme, ThemeMode::Light);
    assert!(parsed.high_contrast);
}

#[test]
fn test_settings_ui_style_legacy_json_fallback() {
    let db = Db::open_in_memory().unwrap();
    // JSON legado anterior a WP25 (sin el campo `uiStyle`)
    let legacy_json = r#"{
        "theme": "light",
        "highContrast": true,
        "closeToTray": false,
        "maucxHalo": false,
        "visualizerMode": "off",
        "rescanIntervalMinutes": 60
    }"#;

    // Deserialización directa debe asignar UiStyle::Neumorphic sin error
    let parsed: Settings = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(parsed.ui_style, UiStyle::Neumorphic);
    assert_eq!(parsed.theme, ThemeMode::Light);
    assert!(parsed.high_contrast);

    // Persistencia en tabla kv y lectura mediante get_settings
    db.write(|conn| repo_tracks::kv_set(conn, "settings", legacy_json))
        .unwrap();
    let loaded = db.read(repo_tracks::get_settings).unwrap();
    assert_eq!(loaded.ui_style, UiStyle::Neumorphic);
    assert_eq!(loaded.theme, ThemeMode::Light);
    assert!(loaded.high_contrast);
    assert!(!loaded.close_to_tray);
    assert_eq!(loaded.visualizer_mode, VisualizerMode::Off);
    assert_eq!(loaded.rescan_interval_minutes, 60);
    assert!(loaded.auto_check_updates);
}

#[test]
fn test_settings_auto_check_updates_legacy_and_persistence() {
    let db = Db::open_in_memory().unwrap();

    // JSON anterior al actualizador automático (sin `autoCheckUpdates`) debe resolver a `true`
    let legacy_json = r#"{
        "uiStyle": "neumorphic",
        "theme": "dark",
        "highContrast": false,
        "closeToTray": true,
        "maucxHalo": true,
        "visualizerMode": "bars",
        "rescanIntervalMinutes": 30
    }"#;
    let parsed: Settings = serde_json::from_str(legacy_json).unwrap();
    assert!(parsed.auto_check_updates);

    db.write(|conn| repo_tracks::kv_set(conn, "settings", legacy_json))
        .unwrap();
    let loaded_legacy = db.read(repo_tracks::get_settings).unwrap();
    assert!(loaded_legacy.auto_check_updates);

    // Persistencia explícita con `auto_check_updates = false`
    let disabled = Settings {
        auto_check_updates: false,
        ..Default::default()
    };
    db.write(|conn| repo_tracks::set_settings(conn, &disabled))
        .unwrap();
    let loaded_disabled = db.read(repo_tracks::get_settings).unwrap();
    assert!(!loaded_disabled.auto_check_updates);

    let raw_json = db
        .read(|conn| repo_tracks::kv_get(conn, "settings"))
        .unwrap()
        .expect("settings key must exist in kv");
    assert!(raw_json.contains(r#""autoCheckUpdates":false"#));
}

#[test]
fn test_settings_catalog_legacy_and_persistence() {
    let db = Db::open_in_memory().unwrap();

    // JSON anterior a WP36 (sin catalogUrl, catalogAutoSync, catalogDestDir)
    let legacy_json = r#"{
        "uiStyle": "neumorphic",
        "theme": "dark",
        "highContrast": false,
        "closeToTray": true,
        "maucxHalo": true,
        "visualizerMode": "bars",
        "rescanIntervalMinutes": 30
    }"#;
    let parsed: Settings = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(parsed.catalog_url, None);
    assert!(parsed.catalog_auto_sync);
    assert_eq!(parsed.catalog_dest_dir, None);

    db.write(|conn| repo_tracks::kv_set(conn, "settings", legacy_json))
        .unwrap();
    let loaded_legacy = db.read(repo_tracks::get_settings).unwrap();
    assert_eq!(loaded_legacy.catalog_url, None);
    assert!(loaded_legacy.catalog_auto_sync);
    assert_eq!(loaded_legacy.catalog_dest_dir, None);

    // Persistencia con valores personalizados y camelCase
    let custom = Settings {
        catalog_url: Some("https://example.com/catalog.json".to_string()),
        catalog_auto_sync: false,
        catalog_dest_dir: Some("D:/Music/Catalog".to_string()),
        ..Default::default()
    };
    db.write(|conn| repo_tracks::set_settings(conn, &custom))
        .unwrap();
    let loaded_custom = db.read(repo_tracks::get_settings).unwrap();
    assert_eq!(loaded_custom, custom);

    let raw_json = db
        .read(|conn| repo_tracks::kv_get(conn, "settings"))
        .unwrap()
        .expect("settings key must exist in kv");
    assert!(raw_json.contains(r#""catalogUrl":"https://example.com/catalog.json""#));
    assert!(raw_json.contains(r#""catalogAutoSync":false"#));
    assert!(raw_json.contains(r#""catalogDestDir":"D:/Music/Catalog""#));
}

#[test]
fn test_track_patch_and_metadata() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let t_id = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Music/patch_test.mp3".to_string(),
                    size: 100,
                    mtime: 100,
                    ctime: None,
                    title: Some("Old Title".to_string()),
                    artist: Some("Old Artist".to_string()),
                    album: Some("Old Album".to_string()),
                    album_artist: None,
                    track_no: Some(1),
                    disc_no: None,
                    year: Some(2021),
                    genre: None,
                    duration_ms: Some(120_000),
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    let patch = TrackPatch {
        title: Some(Some("Patched Title".to_string())),
        artist: Some(Some("Patched Artist".to_string())),
        track_no: Some(Some(5)),
        genre: Some(Some("Electronic".to_string())),
        ..Default::default()
    };

    let updated = db
        .write(|conn| repo_tracks::update_track_metadata(conn, t_id, &patch))
        .unwrap();
    assert_eq!(updated.title.as_deref(), Some("Patched Title"));
    assert_eq!(updated.artist.as_deref(), Some("Patched Artist"));
    assert_eq!(updated.album.as_deref(), Some("Old Album"));
    assert_eq!(updated.track_no, Some(5));
    assert_eq!(updated.genre.as_deref(), Some("Electronic"));

    let q = TracksQueryParams {
        search: Some("Patched".to_string()),
        limit: 10,
        ..Default::default()
    };
    let search_res = db.read(|conn| repo_tracks::tracks_query(conn, &q)).unwrap();
    assert_eq!(search_res.total, 1);
    assert_eq!(search_res.items[0].id, t_id);
}

#[test]
fn test_migration_v1_to_v2() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();

    // Crear esquema v1 simulado
    conn.execute_batch(
        r#"
        CREATE TABLE root (
            id INTEGER PRIMARY KEY,
            path TEXT NOT NULL UNIQUE,
            kind TEXT NOT NULL,
            added_at INTEGER NOT NULL
        );
        CREATE TABLE track (
            id INTEGER PRIMARY KEY,
            root_id INTEGER NOT NULL REFERENCES root(id),
            path TEXT NOT NULL UNIQUE,
            size INTEGER NOT NULL,
            mtime INTEGER NOT NULL,
            title TEXT,
            artist TEXT,
            album TEXT,
            album_artist TEXT,
            track_no INTEGER,
            disc_no INTEGER,
            year INTEGER,
            genre TEXT,
            duration_ms INTEGER,
            sample_rate INTEGER,
            bitrate INTEGER,
            codec TEXT,
            artwork_id INTEGER,
            favorite INTEGER NOT NULL DEFAULT 0,
            replaygain_db REAL,
            waveform BLOB,
            play_count INTEGER NOT NULL DEFAULT 0,
            last_played_at INTEGER,
            added_at INTEGER NOT NULL,
            missing INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE playlist (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            rules_json TEXT,
            created_at INTEGER NOT NULL,
            position REAL NOT NULL
        );
        PRAGMA user_version = 1;
        "#,
    )
    .unwrap();

    let v_initial: i32 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v_initial, 1);

    // Aplicar migraciones v1 -> v2
    super::apply_migrations(&conn).unwrap();

    let v_migrated: i32 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v_migrated, 4);

    // Verificar que las nuevas columnas existen consultándolas
    conn.execute(
        "SELECT notes, custom_tags, resume_pos_ms, lyrics_txt, lyrics_lrc FROM track LIMIT 0;",
        [],
    )
    .unwrap();
    conn.execute("SELECT folder_name FROM playlist LIMIT 0;", [])
        .unwrap();

    // Idempotencia: ejecutar de nuevo sin errores
    super::apply_migrations(&conn).unwrap();
    let v_second: i32 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v_second, 4);
}

#[test]
fn test_views_album_artist_folder() {
    let db = Db::open_in_memory().unwrap();
    let r1 = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();
    let r2 = db
        .write(|conn| repo_tracks::add_root(conn, "G:/Drive/Music", RootKind::Drive))
        .unwrap();

    let t1 = TrackUpsert {
        root_id: r1.id,
        path: "C:/Music/Rock/track1.mp3".to_string(),
        size: 1000,
        mtime: 1000,
        ctime: None,
        title: Some("Song One".to_string()),
        artist: Some("The Rockers".to_string()),
        album: Some("Rock Album".to_string()),
        album_artist: Some("The Rockers".to_string()),
        track_no: Some(1),
        disc_no: Some(1),
        year: Some(2020),
        genre: Some("Rock".to_string()),
        duration_ms: Some(200_000),
        sample_rate: Some(44100),
        bitrate: Some(320),
        codec: Some("mp3".to_string()),
        artwork_id: None,
        replaygain_db: None,
        waveform: None,
    };

    let t2 = TrackUpsert {
        root_id: r1.id,
        path: "C:/Music/Rock/track2.mp3".to_string(),
        size: 1000,
        mtime: 1000,
        ctime: None,
        title: Some("Song Two".to_string()),
        artist: Some("The Rockers".to_string()),
        album: Some("Rock Album".to_string()),
        album_artist: Some("The Rockers".to_string()),
        track_no: Some(2),
        disc_no: Some(1),
        year: Some(2020),
        genre: Some("Rock".to_string()),
        duration_ms: Some(150_000),
        sample_rate: Some(44100),
        bitrate: Some(320),
        codec: Some("mp3".to_string()),
        artwork_id: None,
        replaygain_db: None,
        waveform: None,
    };

    let t3 = TrackUpsert {
        root_id: r2.id,
        path: "G:/Drive/Music/Jazz/track3.flac".to_string(),
        size: 2000,
        mtime: 2000,
        ctime: None,
        title: Some("Jazz Tune".to_string()),
        artist: Some("Miles".to_string()),
        album: Some("Kind of Blue".to_string()),
        album_artist: Some("Miles".to_string()),
        track_no: Some(1),
        disc_no: Some(1),
        year: Some(1959),
        genre: Some("Jazz".to_string()),
        duration_ms: Some(300_000),
        sample_rate: Some(96000),
        bitrate: Some(1400),
        codec: Some("flac".to_string()),
        artwork_id: None,
        replaygain_db: None,
        waveform: None,
    };

    let t_unknown = TrackUpsert {
        root_id: r1.id,
        path: "C:/Music/Loose/unknown.mp3".to_string(),
        size: 500,
        mtime: 500,
        ctime: None,
        title: Some("Mystery".to_string()),
        artist: Some("   ".to_string()),
        album: None,
        album_artist: None,
        track_no: None,
        disc_no: None,
        year: None,
        genre: None,
        duration_ms: Some(100_000),
        sample_rate: None,
        bitrate: None,
        codec: None,
        artwork_id: None,
        replaygain_db: None,
        waveform: None,
    };

    db.write(|conn| {
        repo_tracks::upsert_track(conn, &t1)?;
        repo_tracks::upsert_track(conn, &t2)?;
        repo_tracks::upsert_track(conn, &t3)?;
        repo_tracks::upsert_track(conn, &t_unknown)?;
        Ok(())
    })
    .unwrap();

    // 1. Probar list_albums
    let albums = db.read(repo_tracks::list_albums).unwrap();
    assert_eq!(albums.len(), 3);
    assert_eq!(albums[0].album, "Kind of Blue");
    assert_eq!(albums[0].track_count, 1);
    assert_eq!(albums[0].duration_ms, 300_000);

    assert_eq!(albums[1].album, "Rock Album");
    assert_eq!(albums[1].track_count, 2);
    assert_eq!(albums[1].duration_ms, 350_000);

    assert_eq!(albums[2].album, "Álbum desconocido");
    assert_eq!(albums[2].track_count, 1);
    assert_eq!(albums[2].duration_ms, 100_000);

    // 2. Probar list_artists
    let artists = db.read(repo_tracks::list_artists).unwrap();
    assert_eq!(artists.len(), 3);
    assert_eq!(artists[0].artist, "Artista desconocido");
    assert_eq!(artists[1].artist, "Miles");
    assert_eq!(artists[2].artist, "The Rockers");
    assert_eq!(artists[2].track_count, 2);
    assert_eq!(artists[2].album_count, 1);

    // 3. Probar list_folders
    let folders = db.read(repo_tracks::list_folders).unwrap();
    assert_eq!(folders.len(), 3);
    assert_eq!(folders[0].path, "C:/Music/Loose");
    assert_eq!(folders[0].name, "Loose");
    assert_eq!(folders[0].root_kind, RootKind::Local);
    assert_eq!(folders[0].track_count, 1);

    assert_eq!(folders[1].path, "C:/Music/Rock");
    assert_eq!(folders[1].name, "Rock");
    assert_eq!(folders[1].track_count, 2);

    assert_eq!(folders[2].path, "G:/Drive/Music/Jazz");
    assert_eq!(folders[2].name, "Jazz");
    assert_eq!(folders[2].root_kind, RootKind::Drive);
    assert_eq!(folders[2].track_count, 1);

    // 4. Probar tracks_query con filtros de vista
    let q_alb = TracksQueryParams {
        album: Some("Rock Album".to_string()),
        limit: 10,
        ..Default::default()
    };
    let res_alb = db
        .read(|conn| repo_tracks::tracks_query(conn, &q_alb))
        .unwrap();
    assert_eq!(res_alb.total, 2);

    let q_art = TracksQueryParams {
        artist: Some("Miles".to_string()),
        limit: 10,
        ..Default::default()
    };
    let res_art = db
        .read(|conn| repo_tracks::tracks_query(conn, &q_art))
        .unwrap();
    assert_eq!(res_art.total, 1);
    assert_eq!(res_art.items[0].title.as_deref(), Some("Jazz Tune"));

    let q_folder = TracksQueryParams {
        folder_prefix: Some("C:/Music/Rock".to_string()),
        limit: 10,
        ..Default::default()
    };
    let res_folder = db
        .read(|conn| repo_tracks::tracks_query(conn, &q_folder))
        .unwrap();
    assert_eq!(res_folder.total, 2);
}

#[test]
fn test_smart_playlist_rules_and_evaluation() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let t1 = TrackUpsert {
        root_id: root.id,
        path: "C:/Music/t1.mp3".to_string(),
        size: 1000,
        mtime: 1000,
        ctime: None,
        title: Some("Electric Feel".to_string()),
        artist: Some("MGMT".to_string()),
        album: Some("Oracular Spectacular".to_string()),
        album_artist: Some("MGMT".to_string()),
        track_no: Some(1),
        disc_no: Some(1),
        year: Some(2007),
        genre: Some("Indie Rock".to_string()),
        duration_ms: Some(230_000),
        sample_rate: Some(44100),
        bitrate: Some(320),
        codec: Some("mp3".to_string()),
        artwork_id: None,
        replaygain_db: None,
        waveform: None,
    };

    let t2 = TrackUpsert {
        root_id: root.id,
        path: "C:/Music/t2.mp3".to_string(),
        size: 1000,
        mtime: 1000,
        ctime: None,
        title: Some("Time to Pretend".to_string()),
        artist: Some("MGMT".to_string()),
        album: Some("Oracular Spectacular".to_string()),
        album_artist: Some("MGMT".to_string()),
        track_no: Some(2),
        disc_no: Some(1),
        year: Some(2007),
        genre: Some("Indie Rock".to_string()),
        duration_ms: Some(260_000),
        sample_rate: Some(44100),
        bitrate: Some(320),
        codec: Some("mp3".to_string()),
        artwork_id: None,
        replaygain_db: None,
        waveform: None,
    };

    let t3 = TrackUpsert {
        root_id: root.id,
        path: "C:/Music/t3.mp3".to_string(),
        size: 1000,
        mtime: 1000,
        ctime: None,
        title: Some("Old Song".to_string()),
        artist: Some("Classic Band".to_string()),
        album: Some("Old Album".to_string()),
        album_artist: Some("Classic Band".to_string()),
        track_no: Some(1),
        disc_no: Some(1),
        year: Some(1980),
        genre: Some("Classic Rock".to_string()),
        duration_ms: Some(200_000),
        sample_rate: Some(44100),
        bitrate: Some(320),
        codec: Some("mp3".to_string()),
        artwork_id: None,
        replaygain_db: None,
        waveform: None,
    };

    let id1 = db
        .write(|conn| repo_tracks::upsert_track(conn, &t1))
        .unwrap();
    let id2 = db
        .write(|conn| repo_tracks::upsert_track(conn, &t2))
        .unwrap();
    let _id3 = db
        .write(|conn| repo_tracks::upsert_track(conn, &t3))
        .unwrap();

    // Actualizar favoritos y tags en t1 y t2
    db.write(|conn| {
        repo_tracks::set_track_favorite(conn, id1, true)?;
        repo_tracks::update_track_metadata(
            conn,
            id1,
            &TrackPatch {
                custom_tags: Some(Some(vec!["workout".to_string(), "upbeat".to_string()])),
                ..Default::default()
            },
        )?;
        repo_tracks::update_track_metadata(
            conn,
            id2,
            &TrackPatch {
                custom_tags: Some(Some(vec!["chill".to_string()])),
                ..Default::default()
            },
        )?;
        Ok(())
    })
    .unwrap();

    // Regla 1: match_all con Artist contiene MGMT y Year >= 2000
    let rules1 = SmartPlaylistRules {
        match_all: true,
        rules: vec![
            SmartRule {
                field: SmartRuleField::Artist,
                op: SmartRuleOp::Contains,
                value: "MGMT".to_string(),
            },
            SmartRule {
                field: SmartRuleField::Year,
                op: SmartRuleOp::Gte,
                value: "2000".to_string(),
            },
        ],
        limit: None,
    };

    let count1 = db
        .read(|conn| repo_tracks::count_smart_playlist_tracks(conn, &rules1))
        .unwrap();
    assert_eq!(count1, 2);

    let sp_tracks = db
        .read(|conn| repo_tracks::evaluate_smart_playlist_tracks(conn, &rules1))
        .unwrap();
    assert_eq!(sp_tracks.len(), 2);

    // Regla 2: con límite de 1 pista
    let rules_limited = SmartPlaylistRules {
        limit: Some(1),
        ..rules1.clone()
    };
    let count_lim = db
        .read(|conn| repo_tracks::count_smart_playlist_tracks(conn, &rules_limited))
        .unwrap();
    assert_eq!(count_lim, 1);
    let tracks_lim = db
        .read(|conn| repo_tracks::evaluate_smart_playlist_tracks(conn, &rules_limited))
        .unwrap();
    assert_eq!(tracks_lim.len(), 1);

    // Crear Smart Playlist en DB
    let smart_pl = db
        .write(|conn| {
            repo_playlists::create_smart_playlist(
                conn,
                "MGMT Post-2000",
                &rules1,
                Some("Smart Folders"),
            )
        })
        .unwrap();
    assert_eq!(smart_pl.track_count, 2);
    assert_eq!(smart_pl.folder_name.as_deref(), Some("Smart Folders"));

    // Probar tracks_query consultando por smart_pl.id
    let q_sp = TracksQueryParams {
        playlist_id: Some(smart_pl.id),
        limit: 10,
        ..Default::default()
    };
    let res_sp = db
        .read(|conn| repo_tracks::tracks_query(conn, &q_sp))
        .unwrap();
    assert_eq!(res_sp.total, 2);
    assert_eq!(res_sp.items.len(), 2);

    // Probar actualización de smart playlist
    let updated_rules = SmartPlaylistRules {
        match_all: true,
        rules: vec![SmartRule {
            field: SmartRuleField::CustomTags,
            op: SmartRuleOp::Contains,
            value: "workout".to_string(),
        }],
        limit: None,
    };
    let updated_pl = db
        .write(|conn| {
            repo_playlists::update_smart_playlist(
                conn,
                smart_pl.id,
                "Workout Hits",
                &updated_rules,
                Some("Fitness"),
            )
        })
        .unwrap();
    assert_eq!(updated_pl.name, "Workout Hits");
    assert_eq!(updated_pl.track_count, 1);
    assert_eq!(updated_pl.folder_name.as_deref(), Some("Fitness"));

    // Probar set_playlist_folder
    let folder_pl = db
        .write(|conn| repo_playlists::set_playlist_folder(conn, smart_pl.id, None))
        .unwrap();
    assert_eq!(folder_pl.folder_name, None);
}

#[test]
fn test_batch_update_tracks() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let t1 = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Music/b1.mp3".to_string(),
                    size: 100,
                    mtime: 100,
                    ctime: None,
                    title: Some("Song 1".to_string()),
                    artist: Some("Old Artist".to_string()),
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: None,
                    duration_ms: None,
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    let t2 = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Music/b2.mp3".to_string(),
                    size: 100,
                    mtime: 100,
                    ctime: None,
                    title: Some("Song 2".to_string()),
                    artist: Some("Old Artist".to_string()),
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: None,
                    duration_ms: None,
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    let t3 = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Music/b3.mp3".to_string(),
                    size: 100,
                    mtime: 100,
                    ctime: None,
                    title: Some("Song 3".to_string()),
                    artist: Some("Other Artist".to_string()),
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: None,
                    duration_ms: None,
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    let patch = TrackPatch {
        genre: Some(Some("Synthwave".to_string())),
        notes: Some(Some("Remastered 2026".to_string())),
        custom_tags: Some(Some(vec!["retro".to_string(), "synth".to_string()])),
        replaygain_db: Some(Some(-3.2)),
        ..Default::default()
    };

    let updated_count = db
        .write(|conn| repo_tracks::batch_update_tracks(conn, &[t1, t2], &patch))
        .unwrap();
    assert_eq!(updated_count, 2);

    let d1 = db
        .read(|conn| repo_tracks::get_track_detail(conn, t1))
        .unwrap();
    assert_eq!(d1.genre.as_deref(), Some("Synthwave"));
    assert_eq!(d1.notes.as_deref(), Some("Remastered 2026"));
    assert_eq!(d1.custom_tags, vec!["retro", "synth"]);
    assert_eq!(d1.replaygain_db, Some(-3.2));

    let d2 = db
        .read(|conn| repo_tracks::get_track_detail(conn, t2))
        .unwrap();
    assert_eq!(d2.genre.as_deref(), Some("Synthwave"));

    let d3 = db
        .read(|conn| repo_tracks::get_track_detail(conn, t3))
        .unwrap();
    assert_eq!(d3.genre, None);
    assert_eq!(d3.notes, None);
}

#[test]
fn test_waveform_resume_pos_lyrics() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Podcasts", RootKind::Local))
        .unwrap();

    let t_id = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Podcasts/long_episode.mp3".to_string(),
                    size: 50_000_000,
                    mtime: 1_700_000_000,
                    ctime: None,
                    title: Some("Episode 42".to_string()),
                    artist: Some("Host".to_string()),
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: None,
                    duration_ms: Some(1_800_000), // 30 min
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    // 1. Resume position
    db.write(|conn| repo_tracks::set_track_resume_pos(conn, t_id, Some(754_000)))
        .unwrap();
    let detail = db
        .read(|conn| repo_tracks::get_track_detail(conn, t_id))
        .unwrap();
    assert_eq!(detail.resume_pos_ms, Some(754_000));

    db.write(|conn| repo_tracks::set_track_resume_pos(conn, t_id, None))
        .unwrap();
    let detail2 = db
        .read(|conn| repo_tracks::get_track_detail(conn, t_id))
        .unwrap();
    assert_eq!(detail2.resume_pos_ms, None);

    // 2. Waveform
    let peaks_u8 = vec![0u8, 64, 128, 255];
    db.write(|conn| repo_tracks::set_track_waveform(conn, t_id, &peaks_u8))
        .unwrap();

    let wf = db
        .read(|conn| repo_tracks::get_track_waveform(conn, t_id))
        .unwrap()
        .unwrap();
    assert_eq!(wf.len(), 4);
    assert!((wf[0] - 0.0).abs() < 1e-4);
    assert!((wf[1] - (64.0 / 255.0)).abs() < 1e-4);
    assert!((wf[2] - (128.0 / 255.0)).abs() < 1e-4);
    assert!((wf[3] - 1.0).abs() < 1e-4);

    // 3. Lyrics
    db.write(|conn| {
        repo_tracks::save_track_lyrics(
            conn,
            t_id,
            Some("[00:10.00]Hello world"),
            Some("Hello world"),
        )
    })
    .unwrap();

    let (lrc, txt) = db
        .read(|conn| repo_tracks::get_track_lyrics_db(conn, t_id))
        .unwrap();
    assert_eq!(lrc.as_deref(), Some("[00:10.00]Hello world"));
    assert_eq!(txt.as_deref(), Some("Hello world"));
}

#[test]
fn test_m3u8_export_and_import() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let t1 = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Music/Rock/song1.mp3".to_string(),
                    size: 1000,
                    mtime: 1000,
                    ctime: None,
                    title: Some("Song One".to_string()),
                    artist: Some("Band A".to_string()),
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: None,
                    duration_ms: Some(180_000),
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    let t2 = db
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: "C:/Music/Rock/song2.mp3".to_string(),
                    size: 1000,
                    mtime: 1000,
                    ctime: None,
                    title: Some("Song Two".to_string()),
                    artist: Some("Band B".to_string()),
                    album: None,
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: None,
                    genre: None,
                    duration_ms: Some(240_000),
                    sample_rate: None,
                    bitrate: None,
                    codec: None,
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    let pl = db
        .write(|conn| repo_playlists::create_playlist(conn, "Test Export M3U8", None))
        .unwrap();
    db.write(|conn| repo_playlists::add_tracks_to_playlist(conn, pl.id, &[t1, t2]))
        .unwrap();

    let tmp_dir = std::env::temp_dir().join("cx_test_m3u8");
    let target_file = tmp_dir.join("playlist.m3u8");

    let exported_path = db
        .read(|conn| repo_playlists::export_playlist_m3u8(conn, pl.id, &target_file))
        .unwrap();
    assert_eq!(exported_path, target_file.to_string_lossy().to_string());

    let file_content = std::fs::read_to_string(&target_file).unwrap();
    assert!(file_content.contains("#EXTM3U"));
    assert!(file_content.contains("#PLAYLIST:Test Export M3U8"));
    assert!(file_content.contains("#EXTINF:180,Band A - Song One"));
    assert!(file_content.contains("C:/Music/Rock/song1.mp3"));

    // Probar importación desde el archivo generado
    let imported_pl = db
        .write(|conn| {
            repo_playlists::import_playlist_m3u8(conn, &target_file, Some("Imported From File"))
        })
        .unwrap();
    assert_eq!(imported_pl.name, "Imported From File");
    assert_eq!(imported_pl.track_count, 2);

    // Probar importación con nombre derivado de #PLAYLIST:
    let imported_auto = db
        .write(|conn| repo_playlists::import_playlist_m3u8(conn, &target_file, None))
        .unwrap();
    assert_eq!(imported_auto.name, "Test Export M3U8");
    assert_eq!(imported_auto.track_count, 2);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_backup_json_roundtrip() {
    let db1 = Db::open_in_memory().unwrap();
    let r1 = db1
        .write(|conn| repo_tracks::add_root(conn, "C:/Library", RootKind::Local))
        .unwrap();

    let t1 = db1
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: r1.id,
                    path: "C:/Library/song_a.mp3".to_string(),
                    size: 1000,
                    mtime: 1000,
                    ctime: None,
                    title: Some("Song A".to_string()),
                    artist: Some("Artist A".to_string()),
                    album: Some("Album A".to_string()),
                    album_artist: Some("Artist A".to_string()),
                    track_no: Some(1),
                    disc_no: Some(1),
                    year: Some(2022),
                    genre: Some("Rock".to_string()),
                    duration_ms: Some(180_000),
                    sample_rate: Some(44100),
                    bitrate: Some(320),
                    codec: Some("mp3".to_string()),
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    // Metadatos de usuario
    db1.write(|conn| {
        repo_tracks::set_track_favorite(conn, t1, true)?;
        repo_tracks::set_track_links(
            conn,
            t1,
            &[TrackLink {
                platform: "spotify".to_string(),
                url: "https://spotify.com/track/123".to_string(),
            }],
        )?;
        repo_tracks::update_track_metadata(
            conn,
            t1,
            &TrackPatch {
                notes: Some(Some("Personal favorite".to_string())),
                custom_tags: Some(Some(vec!["favorites".to_string(), "90s".to_string()])),
                ..Default::default()
            },
        )?;
        repo_tracks::save_track_lyrics(
            conn,
            t1,
            Some("[00:01.00]Song A lyrics"),
            Some("Song A lyrics"),
        )?;
        Ok(())
    })
    .unwrap();

    // Playlists
    let manual_pl = db1
        .write(|conn| repo_playlists::create_playlist(conn, "My Classics", None))
        .unwrap();
    db1.write(|conn| repo_playlists::add_tracks_to_playlist(conn, manual_pl.id, &[t1]))
        .unwrap();

    let smart_rules = SmartPlaylistRules {
        match_all: true,
        rules: vec![SmartRule {
            field: SmartRuleField::Favorite,
            op: SmartRuleOp::Equals,
            value: "true".to_string(),
        }],
        limit: Some(10),
    };
    db1.write(|conn| {
        repo_playlists::create_smart_playlist(conn, "Smart Favorites", &smart_rules, Some("Auto"))
    })
    .unwrap();

    // Exportar backup
    let tmp_dir = std::env::temp_dir().join("cx_test_backup");
    let backup_file = tmp_dir.join("cx_backup.json");
    let exported_path = db1
        .read(|conn| backup::export_backup_json(conn, &backup_file))
        .unwrap();
    assert_eq!(exported_path, backup_file.to_string_lossy().to_string());

    // Crear segunda base de datos e insertar la misma pista pero vacía de metadatos de usuario
    let db2 = Db::open_in_memory().unwrap();
    let r2 = db2
        .write(|conn| repo_tracks::add_root(conn, "C:/Library", RootKind::Local))
        .unwrap();
    let t2 = db2
        .write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: r2.id,
                    path: "C:/Library/song_a.mp3".to_string(),
                    size: 1000,
                    mtime: 1000,
                    ctime: None,
                    title: Some("Song A".to_string()),
                    artist: Some("Artist A".to_string()),
                    album: Some("Album A".to_string()),
                    album_artist: Some("Artist A".to_string()),
                    track_no: Some(1),
                    disc_no: Some(1),
                    year: Some(2022),
                    genre: Some("Rock".to_string()),
                    duration_ms: Some(180_000),
                    sample_rate: Some(44100),
                    bitrate: Some(320),
                    codec: Some("mp3".to_string()),
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();

    // Importar backup a db2
    let res = db2
        .write(|conn| backup::import_backup_json(conn, &backup_file))
        .unwrap();
    assert_eq!(res.updated_tracks, 1);
    assert_eq!(res.imported_playlists, 2);

    // Verificar que los metadatos se restauraron correctamente
    let detail = db2
        .read(|conn| repo_tracks::get_track_detail(conn, t2))
        .unwrap();
    assert!(detail.favorite);
    assert_eq!(detail.notes.as_deref(), Some("Personal favorite"));
    assert_eq!(detail.custom_tags, vec!["favorites", "90s"]);
    assert_eq!(detail.links.len(), 1);
    assert_eq!(detail.links[0].url, "https://spotify.com/track/123");

    let (lrc, txt) = db2
        .read(|conn| repo_tracks::get_track_lyrics_db(conn, t2))
        .unwrap();
    assert_eq!(lrc.as_deref(), Some("[00:01.00]Song A lyrics"));
    assert_eq!(txt.as_deref(), Some("Song A lyrics"));

    // Verificar playlists en db2
    let playlists = db2.read(repo_playlists::list_playlists).unwrap();
    assert_eq!(playlists.len(), 2);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_album_and_artist_covers_are_independent_from_track_covers() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    let (track_art, album_art, artist_art) = db
        .write(|conn| {
            Ok((
                repo_tracks::upsert_artwork(conn, "h_track", "C:/c/track.jpg", None)?,
                repo_tracks::upsert_artwork(conn, "h_album", "C:/c/album.jpg", Some("#112233"))?,
                repo_tracks::upsert_artwork(conn, "h_artist", "C:/c/artist.jpg", None)?,
            ))
        })
        .unwrap();

    let track = |path: &str| TrackUpsert {
        root_id: root.id,
        path: path.to_string(),
        size: 1,
        mtime: 1,
        ctime: None,
        title: Some("T".to_string()),
        artist: Some("Mau".to_string()),
        album: Some("Alb".to_string()),
        album_artist: None,
        track_no: None,
        disc_no: None,
        year: None,
        genre: None,
        duration_ms: Some(1000),
        sample_rate: None,
        bitrate: None,
        codec: None,
        artwork_id: Some(track_art),
        replaygain_db: None,
        waveform: None,
    };
    db.write(|conn| repo_tracks::upsert_track(conn, &track("C:/Music/a.flac")))
        .unwrap();

    // Sin portada propia: el álbum muestra la de sus pistas y el artista ninguna.
    let albums = db.read(repo_tracks::list_albums).unwrap();
    assert_eq!(albums[0].artwork_path.as_deref(), Some("C:/c/track.jpg"));
    let artists = db.read(repo_tracks::list_artists).unwrap();
    assert_eq!(artists[0].artwork_path, None);

    db.write(|conn| repo_tracks::set_album_cover(conn, "Alb", album_art))
        .unwrap();
    db.write(|conn| repo_tracks::set_artist_cover(conn, "Mau", artist_art))
        .unwrap();

    let albums = db.read(repo_tracks::list_albums).unwrap();
    assert_eq!(albums[0].artwork_path.as_deref(), Some("C:/c/album.jpg"));
    assert_eq!(albums[0].dominant_color.as_deref(), Some("#112233"));
    let artists = db.read(repo_tracks::list_artists).unwrap();
    assert_eq!(artists[0].artwork_path.as_deref(), Some("C:/c/artist.jpg"));

    // La portada de la pista permanece intacta.
    let page = db
        .read(|conn| {
            repo_tracks::tracks_query(
                conn,
                &crate::state::TracksQueryParams {
                    offset: 0,
                    limit: 10,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    assert_eq!(
        page.items[0].artwork_path.as_deref(),
        Some("C:/c/track.jpg")
    );
}

#[test]
fn test_sort_and_filter_tracks_by_modified_and_created_dates() {
    use crate::state::{DateField, SortDir, SortKey};

    let db = Db::open_in_memory().unwrap();
    let root = db
        .write(|conn| repo_tracks::add_root(conn, "C:/Music", RootKind::Local))
        .unwrap();

    // (nombre, mtime, ctime): el orden por modificación y por creación es distinto a propósito.
    let fixtures = [
        ("a", 3_000, Some(1_000)),
        ("b", 1_000, Some(3_000)),
        ("c", 2_000, Some(2_000)),
        ("d", 4_000, None), // sin ctime: se usa mtime como respaldo
    ];
    for (name, mtime, ctime) in fixtures {
        db.write(|conn| {
            repo_tracks::upsert_track(
                conn,
                &TrackUpsert {
                    root_id: root.id,
                    path: format!("C:/Music/{name}.flac"),
                    size: 1,
                    mtime,
                    ctime,
                    title: Some(name.to_string()),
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
                    artwork_id: None,
                    replaygain_db: None,
                    waveform: None,
                },
            )
        })
        .unwrap();
    }

    let titles = |params: TracksQueryParams| -> Vec<String> {
        db.read(|conn| repo_tracks::tracks_query(conn, &params))
            .unwrap()
            .items
            .into_iter()
            .map(|t| t.title.unwrap())
            .collect()
    };
    let base = TracksQueryParams {
        offset: 0,
        limit: 10,
        ..Default::default()
    };

    // Orden por fecha de modificación (descendente) y por creación (ascendente).
    assert_eq!(
        titles(TracksQueryParams {
            sort: Some(SortKey::Mtime),
            dir: Some(SortDir::Desc),
            ..base.clone()
        }),
        ["d", "a", "c", "b"]
    );
    assert_eq!(
        titles(TracksQueryParams {
            sort: Some(SortKey::Ctime),
            dir: Some(SortDir::Asc),
            ..base.clone()
        }),
        ["a", "c", "b", "d"]
    );

    // Filtro por rango: [2000, 4000) sobre mtime -> a (3000) y c (2000).
    let mut in_range = titles(TracksQueryParams {
        date_field: Some(DateField::Mtime),
        date_from: Some(2_000),
        date_to: Some(4_000),
        sort: Some(SortKey::Title),
        dir: Some(SortDir::Asc),
        ..base.clone()
    });
    in_range.sort();
    assert_eq!(in_range, ["a", "c"]);

    // Solo límite inferior sobre ctime: b (3000) y d (mtime 4000 como respaldo).
    let mut created_after = titles(TracksQueryParams {
        date_field: Some(DateField::Ctime),
        date_from: Some(3_000),
        sort: Some(SortKey::Title),
        dir: Some(SortDir::Asc),
        ..base
    });
    created_after.sort();
    assert_eq!(created_after, ["b", "d"]);
}
