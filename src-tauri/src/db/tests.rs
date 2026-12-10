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

/// WP51: en JSON, campo ausente = sin cambio y `null` = borrar (`ipc.md` §2.2).
#[test]
fn test_track_patch_json_null_clears_and_absent_keeps() {
    let absent: TrackPatch = serde_json::from_str("{}").unwrap();
    assert_eq!(absent, TrackPatch::default());

    let patch: TrackPatch = serde_json::from_str(
        r#"{"title":"Nuevo","album":null,"year":null,"customTags":null,"artistSort":null,"rating":4}"#,
    )
    .unwrap();
    assert_eq!(patch.title, Some(Some("Nuevo".to_string())));
    assert_eq!(patch.album, Some(None));
    assert_eq!(patch.year, Some(None));
    assert_eq!(patch.custom_tags, Some(None));
    assert_eq!(patch.artist_sort, Some(None));
    assert_eq!(patch.rating, Some(Some(4)));
    assert_eq!(patch.artist, None);
    assert_eq!(patch.genre, None);

    // Ida y vuelta: `Some(None)` se serializa como `null` y `None` se omite.
    let json = serde_json::to_value(&patch).unwrap();
    assert!(json.get("album").is_some_and(|v| v.is_null()));
    assert!(json.get("artist").is_none());
    let back: TrackPatch = serde_json::from_value(json).unwrap();
    assert_eq!(back, patch);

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
                    path: "C:/Music/null_patch.mp3".to_string(),
                    size: 100,
                    mtime: 100,
                    ctime: None,
                    title: Some("Viejo".to_string()),
                    artist: Some("Artista".to_string()),
                    album: Some("Album".to_string()),
                    album_artist: None,
                    track_no: None,
                    disc_no: None,
                    year: Some(2020),
                    genre: Some("Pop".to_string()),
                    duration_ms: Some(1_000),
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
    let seeded: TrackPatch = serde_json::from_str(r#"{"artistSort":"Artista, El"}"#).unwrap();
    db.write(|c| repo_tracks::update_track_metadata(c, t_id, &seeded))
        .unwrap();

    let updated = db
        .write(|c| repo_tracks::update_track_metadata(c, t_id, &patch))
        .unwrap();
    assert_eq!(updated.title.as_deref(), Some("Nuevo"));
    assert_eq!(updated.album, None);
    assert_eq!(updated.year, None);
    assert_eq!(updated.artist_sort, None);
    assert_eq!(updated.rating, Some(4));
    // Campos ausentes: sin cambio.
    assert_eq!(updated.artist.as_deref(), Some("Artista"));
    assert_eq!(updated.genre.as_deref(), Some("Pop"));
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
    assert_eq!(v_migrated, 6);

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
    assert_eq!(v_second, 6);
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
        sort_by: None,
        sort_dir: None,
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
        sort_by: None,
        sort_dir: None,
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
        sort_by: None,
        sort_dir: None,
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

// ---------------------------------------------------------------------------
// WP40: capa de datos v5 (Fase 7)
// ---------------------------------------------------------------------------

mod v5 {
    use std::time::{Duration, Instant};

    use crate::db::normalize;
    use crate::db::repo_extras::{self, scrobble_queue};
    use crate::db::repo_stats;
    use crate::db::repo_tracks::{self, TrackUpsert};
    use crate::db::{backup, Db};
    use crate::error::AppError;
    use crate::state::{
        ArtistRole, DuplicateReason, EqBand, EqBandKind, EqPresetInput, EqPresetSource,
        HistoryQueryParams, ReplayGainSource, RootKind, ScrobbleService, Settings,
        SmartPlaylistRules, SmartRule, SmartRuleField, SmartRuleOp, SortDir, SortKey,
        StatsRangeParams, TrackPatch, TracksQueryParams,
    };

    fn upsert(root_id: i64, path: &str, title: &str, artist: Option<&str>) -> TrackUpsert {
        TrackUpsert {
            root_id,
            path: path.to_string(),
            size: 1_000,
            mtime: 1_000,
            ctime: None,
            title: Some(title.to_string()),
            artist: artist.map(str::to_string),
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
        }
    }

    fn new_db() -> (Db, i64) {
        let db = Db::open_in_memory().unwrap();
        let root = db
            .write(|c| repo_tracks::add_root(c, "C:/Music", RootKind::Local))
            .unwrap();
        (db, root.id)
    }

    fn now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("cx_wp40_{tag}_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Esquema v4 real (anterior a WP39/WP40) con datos.
    const SCHEMA_V4: &str = r#"
        CREATE TABLE root (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE,
            kind TEXT NOT NULL CHECK(kind IN ('local', 'drive')), added_at INTEGER NOT NULL);
        CREATE TABLE artwork (id INTEGER PRIMARY KEY, hash TEXT NOT NULL UNIQUE,
            cache_path TEXT NOT NULL, dominant_color TEXT);
        CREATE TABLE track (
          id INTEGER PRIMARY KEY,
          root_id INTEGER NOT NULL REFERENCES root(id) ON DELETE CASCADE,
          path TEXT NOT NULL UNIQUE, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
          title TEXT, artist TEXT, album TEXT, album_artist TEXT, track_no INTEGER,
          disc_no INTEGER, year INTEGER, genre TEXT, duration_ms INTEGER, sample_rate INTEGER,
          bitrate INTEGER, codec TEXT,
          artwork_id INTEGER REFERENCES artwork(id) ON DELETE SET NULL,
          favorite INTEGER NOT NULL DEFAULT 0 CHECK(favorite IN (0, 1)),
          replaygain_db REAL, waveform BLOB, play_count INTEGER NOT NULL DEFAULT 0,
          last_played_at INTEGER, added_at INTEGER NOT NULL,
          missing INTEGER NOT NULL DEFAULT 0 CHECK(missing IN (0, 1)),
          notes TEXT, custom_tags TEXT, resume_pos_ms INTEGER, lyrics_txt TEXT, lyrics_lrc TEXT,
          ctime INTEGER
        );
        CREATE TABLE track_link (track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
            platform TEXT NOT NULL, url TEXT NOT NULL, PRIMARY KEY (track_id, url));
        CREATE TABLE playlist (id INTEGER PRIMARY KEY, name TEXT NOT NULL, rules_json TEXT,
            created_at INTEGER NOT NULL, position REAL NOT NULL, folder_name TEXT);
        CREATE TABLE playlist_track (
            playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
            track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
            position REAL NOT NULL, PRIMARY KEY (playlist_id, track_id));
        CREATE TABLE play_event (id INTEGER PRIMARY KEY,
            track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
            played_at INTEGER NOT NULL, listened_ms INTEGER NOT NULL);
        CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE INDEX idx_track_artist ON track(artist COLLATE NOCASE);
        CREATE VIRTUAL TABLE track_fts USING fts5(title, artist, album, album_artist, genre,
            content='track', content_rowid='id', tokenize="unicode61 remove_diacritics 2",
            prefix='2 3');
        CREATE TRIGGER track_ai AFTER INSERT ON track BEGIN
          INSERT INTO track_fts(rowid, title, artist, album, album_artist, genre)
          VALUES (new.id, new.title, new.artist, new.album, new.album_artist, new.genre);
        END;
        CREATE TABLE album_cover (album TEXT PRIMARY KEY,
            artwork_id INTEGER NOT NULL REFERENCES artwork(id) ON DELETE CASCADE);
        CREATE TABLE artist_cover (artist TEXT PRIMARY KEY,
            artwork_id INTEGER NOT NULL REFERENCES artwork(id) ON DELETE CASCADE);
        INSERT INTO root (id, path, kind, added_at) VALUES (1, 'C:/Music', 'local', 1);
        INSERT INTO track (id, root_id, path, size, mtime, title, artist, album_artist, genre,
            play_count, added_at, replaygain_db)
        VALUES
          (1, 1, 'C:/Music/a.mp3', 10, 1, 'Bohemian Rhapsody', 'Queen', 'Queen', 'Rock; Opera', 2, 1, -3.0),
          (2, 1, 'C:/Music/b.mp3', 10, 1, 'Under Pressure', 'Queen feat. David Bowie', NULL, 'Rock', 0, 1, NULL),
          (3, 1, 'C:/Music/c.mp3', 10, 1, 'Thunderstruck', 'AC/DC', NULL, 'Hard Rock/Metal', 0, 1, NULL);
        INSERT INTO play_event (track_id, played_at, listened_ms) VALUES (1, 100, 1000), (1, 200, 1000);
        INSERT INTO playlist (name, created_at, position) VALUES ('Mi lista', 1, 1.0);
        INSERT INTO playlist_track (playlist_id, track_id, position) VALUES (1, 1, 1.0), (1, 3, 2.0);
        PRAGMA user_version = 4;
    "#;

    #[test]
    fn migration_v4_to_v5_preserves_rows_and_backfills_once() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V4).unwrap();

        crate::db::apply_migrations(&conn).unwrap();

        let version: i32 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 6);
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(count("SELECT COUNT(*) FROM track;"), 3);
        assert_eq!(count("SELECT COUNT(*) FROM play_event;"), 2);
        assert_eq!(count("SELECT COUNT(*) FROM playlist_track;"), 2);
        assert_eq!(count("SELECT play_count FROM track WHERE id = 1;"), 2);
        // Columnas v5 con sus valores por defecto.
        assert_eq!(count("SELECT SUM(skip_count) FROM track;"), 0);
        assert_eq!(count("SELECT SUM(skipped) FROM play_event;"), 0);
        conn.execute(
            "SELECT rating, title_sort, artist_sort, album_sort, album_artist_sort, replaygain_source, loudness_lufs, moodbar, eq_preset_id FROM track LIMIT 0;",
            [],
        )
        .unwrap();
        // CHECK del contrato.
        assert!(conn
            .execute("UPDATE track SET rating = 6 WHERE id = 1;", [])
            .is_err());

        // Backfill de artistas y géneros con los separadores por defecto.
        assert_eq!(
            count("SELECT COUNT(*) FROM track_artist WHERE track_id = 2 AND role = 'feat' AND name = 'David Bowie';"),
            1
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM track_artist WHERE track_id = 3 AND role = 'main' AND name = 'AC/DC';"),
            1
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM track_genre WHERE track_id = 1;"),
            2
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM track_genre WHERE track_id = 3;"),
            2
        );
        // Índice de trigramas reconstruido.
        assert_eq!(
            count("SELECT COUNT(*) FROM track_fts_tri WHERE track_fts_tri MATCH 'hemia';"),
            1
        );
        // Presets builtin sembrados.
        assert_eq!(
            count("SELECT COUNT(*) FROM eq_preset WHERE source = 'builtin';"),
            5
        );

        // Reabrir no repite el backfill.
        conn.execute("DELETE FROM track_artist;", []).unwrap();
        crate::db::apply_migrations(&conn).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM track_artist;"), 0);
        assert_eq!(
            count("SELECT COUNT(*) FROM eq_preset WHERE source = 'builtin';"),
            5
        );
    }

    /// WP51: migración v4→v5 (columnas, backfill de artistas/géneros y trigramas) con 10 000 pistas.
    #[test]
    fn performance_migration_v4_to_v5_10k_rows() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V4).unwrap();
        conn.execute_batch(
            r#"
            WITH RECURSIVE n(i) AS (SELECT 4 UNION ALL SELECT i + 1 FROM n WHERE i < 10000)
            INSERT INTO track (id, root_id, path, size, mtime, title, artist, album, genre, added_at)
            SELECT i, 1, 'C:/Music/t' || i || '.mp3', 10, 1, 'Track Title ' || i,
                   'Artist ' || (i % 500) || ' feat. Guest ' || (i % 37),
                   'Album ' || (i % 800), 'Rock; Pop', 1
            FROM n;
            "#,
        )
        .unwrap();

        let start = Instant::now();
        crate::db::apply_migrations(&conn).unwrap();
        let elapsed = start.elapsed();

        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(count("SELECT COUNT(*) FROM track;"), 10_000);
        assert!(count("SELECT COUNT(*) FROM track_artist WHERE role = 'feat';") >= 9_997);
        assert!(count("SELECT COUNT(*) FROM track_genre;") >= 19_994);
        eprintln!("[PERF] migración v4→v5 con 10k pistas: {elapsed:?}");
        assert!(
            elapsed < Duration::from_secs(30),
            "migración v4→v5 lenta: {elapsed:?}"
        );
    }

    #[test]
    fn migration_v4_file_reopen_with_db() {
        let dir = temp_dir("mig");
        let path = dir.join("lib.db");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA_V4).unwrap();
        }
        {
            let db = Db::open(&path).unwrap();
            let detail = db.read(|c| repo_tracks::get_track_detail(c, 2)).unwrap();
            assert_eq!(detail.artists.len(), 2);
            assert_eq!(detail.artists[0].name, "Queen");
            assert_eq!(detail.artists[1].role, ArtistRole::Feat);
            assert_eq!(detail.genres, vec!["Rock".to_string()]);
        }
        let db = Db::open(&path).unwrap();
        let total = db
            .read(|c| {
                repo_tracks::tracks_query(
                    c,
                    &TracksQueryParams {
                        limit: 10,
                        ..Default::default()
                    },
                )
            })
            .unwrap()
            .total;
        assert_eq!(total, 3);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn separators_split_feat_but_keep_ac_dc() {
        let seps = Settings::default().artist_separators;
        let out = normalize::split_artists(Some("A feat. B"), None, &seps);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].name.as_str(), out[0].role), ("A", ArtistRole::Main));
        assert_eq!((out[1].name.as_str(), out[1].role), ("B", ArtistRole::Feat));

        let out = normalize::split_artists(Some("AC/DC"), Some("AC/DC"), &seps);
        assert_eq!(out.len(), 2);
        assert_eq!(
            (out[0].name.as_str(), out[0].role),
            ("AC/DC", ArtistRole::Main)
        );
        assert_eq!(out[1].role, ArtistRole::Album);

        let out = normalize::split_artists(Some("Simon & Garfunkel"), None, &seps);
        assert_eq!(out.len(), 1);

        let out = normalize::split_artists(Some("X ft. Y; Z"), None, &seps);
        let feats: Vec<_> = out
            .iter()
            .filter(|a| a.role == ArtistRole::Feat)
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(feats, ["Y", "Z"]);

        let out = normalize::split_artists(Some("A; a ;B (Featuring C)"), None, &seps);
        let names: Vec<_> = out.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "C"]);

        let genres = normalize::split_genres(
            Some("Rock; Pop/Indie, rock"),
            &Settings::default().genre_separators,
        );
        assert_eq!(genres, ["Rock", "Pop", "Indie"]);
    }

    #[test]
    fn artists_v3_do_not_create_combined_artist() {
        let (db, root) = new_db();
        db.write(|c| {
            repo_tracks::upsert_track(c, &upsert(root, "C:/Music/1.mp3", "S1", Some("A feat. B")))?;
            repo_tracks::upsert_track(c, &upsert(root, "C:/Music/2.mp3", "S2", Some("A")))?;
            repo_tracks::upsert_track(c, &upsert(root, "C:/Music/3.mp3", "S3", Some("B")))?;
            Ok(())
        })
        .unwrap();

        let artists = db.read(|c| repo_tracks::list_artists_v3(c, false)).unwrap();
        let names: Vec<_> = artists
            .iter()
            .map(|a| (a.artist.as_str(), a.track_count))
            .collect();
        assert_eq!(names, [("A", 2), ("B", 1)]);

        let with_feat = db.read(|c| repo_tracks::list_artists_v3(c, true)).unwrap();
        let names: Vec<_> = with_feat
            .iter()
            .map(|a| (a.artist.as_str(), a.track_count))
            .collect();
        assert_eq!(names, [("A", 2), ("B", 2)]);

        // Grafías distintas del mismo artista (p. ej. artista del álbum traído de Deezer) se
        // agrupan sin duplicar pistas y se muestra la grafía del artista principal.
        db.write(|c| {
            let id =
                repo_tracks::upsert_track(c, &upsert(root, "C:/Music/4.mp3", "S4", Some("bbno$")))?;
            repo_tracks::update_track_metadata(
                c,
                id,
                &TrackPatch {
                    album_artist: Some(Some("Bbno$".to_string())),
                    ..Default::default()
                },
            )?;
            Ok(())
        })
        .unwrap();
        let artists = db.read(|c| repo_tracks::list_artists_v3(c, false)).unwrap();
        let bbno: Vec<_> = artists
            .iter()
            .filter(|a| a.artist.eq_ignore_ascii_case("bbno$"))
            .map(|a| (a.artist.as_str(), a.track_count))
            .collect();
        assert_eq!(bbno, [("bbno$", 1)]);

        // El filtro por artista encuentra la pista del invitado.
        let res = db
            .read(|c| {
                repo_tracks::tracks_query(
                    c,
                    &TracksQueryParams {
                        artist: Some("B".to_string()),
                        limit: 10,
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        assert_eq!(res.total, 2);

        // Editar el artista recalcula la normalización.
        let id = res.items[0].id;
        let detail = db
            .write(|c| {
                repo_tracks::update_track_metadata(
                    c,
                    id,
                    &TrackPatch {
                        artist: Some(Some("C; D".to_string())),
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        let names: Vec<_> = detail.artists.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["C", "D"]);
    }

    fn titles(db: &Db, params: TracksQueryParams) -> Vec<String> {
        db.read(|c| repo_tracks::tracks_query(c, &params))
            .unwrap()
            .items
            .into_iter()
            .map(|t| t.title.unwrap_or_default())
            .collect()
    }

    #[test]
    fn natural_sort_orders_numbers_by_value() {
        let (db, root) = new_db();
        db.write(|c| {
            for (i, t) in ["Track 10", "Track 2", "track 1", "Track 1b"]
                .iter()
                .enumerate()
            {
                repo_tracks::upsert_track(c, &upsert(root, &format!("C:/Music/{i}.mp3"), t, None))?;
            }
            Ok(())
        })
        .unwrap();
        let base = TracksQueryParams {
            sort: Some(SortKey::Title),
            dir: Some(SortDir::Asc),
            limit: 10,
            ..Default::default()
        };
        // Por defecto `Settings.natural_sort = true`.
        assert_eq!(
            titles(&db, base.clone()),
            ["track 1", "Track 1b", "Track 2", "Track 10"]
        );
        assert_eq!(
            titles(
                &db,
                TracksQueryParams {
                    dir: Some(SortDir::Desc),
                    ..base.clone()
                }
            ),
            ["Track 10", "Track 2", "Track 1b", "track 1"]
        );
        assert_eq!(
            titles(
                &db,
                TracksQueryParams {
                    natural_sort: Some(false),
                    ..base.clone()
                }
            ),
            ["track 1", "Track 10", "Track 1b", "Track 2"]
        );
        // `Settings.natural_sort = false` también lo desactiva.
        db.write(|c| {
            let mut s = repo_tracks::get_settings(c)?;
            s.natural_sort = false;
            repo_tracks::set_settings(c, &s)
        })
        .unwrap();
        assert_eq!(
            titles(&db, base),
            ["track 1", "Track 10", "Track 1b", "Track 2"]
        );
    }

    #[test]
    fn fuzzy_search_tolerates_typos() {
        let (db, root) = new_db();
        db.write(|c| {
            repo_tracks::upsert_track(
                c,
                &upsert(root, "C:/Music/q.mp3", "Bohemian Rhapsody", Some("Queen")),
            )?;
            repo_tracks::upsert_track(
                c,
                &upsert(root, "C:/Music/o.mp3", "Other Song", Some("Band")),
            )?;
            Ok(())
        })
        .unwrap();
        let q = |search: &str, fuzzy: bool| {
            db.read(|c| {
                repo_tracks::tracks_query(
                    c,
                    &TracksQueryParams {
                        search: Some(search.to_string()),
                        fuzzy: Some(fuzzy),
                        limit: 10,
                        ..Default::default()
                    },
                )
            })
            .unwrap()
        };
        assert_eq!(q("Bohemain", false).total, 0);
        let res = q("Bohemain", true);
        assert_eq!(res.total, 1);
        assert_eq!(res.items[0].title.as_deref(), Some("Bohemian Rhapsody"));
        // Con resultados exactos no se usa la búsqueda difusa.
        assert_eq!(q("Bohemian", true).total, 1);
        // Menos de 3 caracteres: sin búsqueda difusa.
        assert_eq!(q("Bx", true).total, 0);
    }

    fn eval_ids(db: &Db, rules: &SmartPlaylistRules) -> Vec<i64> {
        let mut ids: Vec<i64> = db
            .read(|c| repo_tracks::evaluate_smart_playlist_tracks(c, rules))
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        ids.sort_unstable();
        ids
    }

    fn one(field: SmartRuleField, op: SmartRuleOp, value: &str) -> SmartPlaylistRules {
        SmartPlaylistRules {
            match_all: true,
            rules: vec![SmartRule {
                field,
                op,
                value: value.to_string(),
            }],
            limit: None,
            sort_by: None,
            sort_dir: None,
        }
    }

    fn ordered_ids(db: &Db, rules: &SmartPlaylistRules) -> Vec<i64> {
        db.read(|c| repo_tracks::evaluate_smart_playlist_tracks(c, rules))
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect()
    }

    #[test]
    fn smart_rules_v3_fields_and_operators() {
        let (db, root) = new_db();
        let t = now();
        let (t1, t2, t3) = db
            .write(|c| {
                let mut a = upsert(root, "C:/Music/1.flac", "Alpha", Some("X"));
                a.album = Some("AlbumA".to_string());
                a.genre = Some("Rock".to_string());
                a.year = Some(1999);
                a.codec = Some("flac".to_string());
                a.duration_ms = Some(200_000);
                let mut b = upsert(root, "C:/Music/2.mp3", "Beta", Some("Y"));
                b.year = Some(2005);
                b.codec = Some("mp3".to_string());
                b.duration_ms = Some(100_000);
                let mut d = upsert(root, "C:/Music/3.mp3", "", Some("Z"));
                d.genre = Some("Jazz".to_string());
                d.codec = Some("mp3".to_string());
                d.duration_ms = Some(300_000);
                let t1 = repo_tracks::upsert_track(c, &a)?;
                let t2 = repo_tracks::upsert_track(c, &b)?;
                let t3 = repo_tracks::upsert_track(c, &d)?;
                repo_tracks::set_track_rating(c, t1, Some(5))?;
                repo_tracks::set_track_rating(c, t2, Some(2))?;
                repo_stats::record_listen(c, t1, t - 86_400, 60_000, false)?;
                repo_stats::record_listen(c, t2, t - 10, 1_000, true)?;
                repo_stats::record_listen(c, t2, t - 5, 1_000, true)?;
                repo_stats::record_listen(c, t3, t - 40 * 86_400, 60_000, false)?;
                c.execute(
                    "UPDATE track SET added_at = ?1 WHERE id = ?2;",
                    rusqlite::params![t - 100 * 86_400, t3],
                )?;
                Ok((t1, t2, t3))
            })
            .unwrap();

        use SmartRuleField as F;
        use SmartRuleOp as O;
        let two_days_ago = (t - 2 * 86_400).to_string();
        let fifty_days_ago = (t - 50 * 86_400).to_string();
        let cases: Vec<(SmartRuleField, SmartRuleOp, &str, Vec<i64>)> = vec![
            (F::Rating, O::Gte, "4", vec![t1]),
            (F::Rating, O::Lte, "2", vec![t2]),
            (F::Rating, O::Equals, "2", vec![t2]),
            (F::Rating, O::Between, "2..5", vec![t1, t2]),
            (F::Rating, O::IsEmpty, "", vec![t3]),
            (F::Rating, O::Contains, "5", vec![t1]),
            (F::Rating, O::NotContains, "5", vec![t2, t3]),
            (F::LastPlayedAt, O::InLastDays, "30", vec![t1]),
            (F::LastPlayedAt, O::NotInLastDays, "30", vec![t2, t3]),
            (F::LastPlayedAt, O::IsEmpty, "", vec![t2]),
            (F::LastPlayedAt, O::Gte, &two_days_ago, vec![t1]),
            (F::AddedAt, O::InLastDays, "7", vec![t1, t2]),
            (F::AddedAt, O::NotInLastDays, "7", vec![t3]),
            (F::AddedAt, O::Lte, &fifty_days_ago, vec![t3]),
            (F::DurationMs, O::Between, "150000..250000", vec![t1]),
            (F::DurationMs, O::Gte, "250000", vec![t3]),
            (F::DurationMs, O::Equals, "100000", vec![t2]),
            (F::Codec, O::Equals, "MP3", vec![t2, t3]),
            (F::Codec, O::NotContains, "fl", vec![t2, t3]),
            (F::Codec, O::Contains, "la", vec![t1]),
            (F::SkipCount, O::Gte, "1", vec![t2]),
            (F::SkipCount, O::Equals, "0", vec![t1, t3]),
            (F::Title, O::IsEmpty, "", vec![t3]),
            (F::Title, O::NotContains, "a", vec![t3]),
            (F::Title, O::Between, "a..b", vec![t1]),
            (F::Genre, O::IsEmpty, "", vec![t2]),
            (F::Year, O::Between, "1990..2000", vec![t1]),
            (F::Year, O::IsEmpty, "", vec![t3]),
            (F::Album, O::NotContains, "Album", vec![t2, t3]),
            (F::Artist, O::NotContains, "X", vec![t2, t3]),
            (F::PlayCount, O::Between, "1..5", vec![t1, t3]),
            (F::Favorite, O::NotContains, "true", vec![t1, t2, t3]),
            (F::CustomTags, O::IsEmpty, "", vec![t1, t2, t3]),
            (F::RootKind, O::NotContains, "drive", vec![t1, t2, t3]),
            // Valores inválidos no coinciden con nada.
            (F::Rating, O::Between, "x..y", vec![]),
            (F::Codec, O::InLastDays, "3", vec![]),
        ];
        for (field, op, value, expected) in cases {
            let rules = one(field, op, value);
            assert_eq!(eval_ids(&db, &rules), expected, "{field:?} {op:?} {value}");
            let count = db
                .read(|c| repo_tracks::count_smart_playlist_tracks(c, &rules))
                .unwrap();
            assert_eq!(count, expected.len() as i64, "count {field:?} {op:?}");
        }

        // sortBy/sortDir se aplican antes de `limit` (rating DESC, NULL al final).
        let rules = SmartPlaylistRules {
            match_all: true,
            rules: vec![],
            limit: Some(2),
            sort_by: Some(SortKey::Rating),
            sort_dir: Some(SortDir::Desc),
        };
        assert_eq!(ordered_ids(&db, &rules), [t1, t2]);

        let asc = SmartPlaylistRules {
            limit: None,
            sort_by: Some(SortKey::LastPlayedAt),
            sort_dir: Some(SortDir::Asc),
            ..rules.clone()
        };
        assert_eq!(ordered_ids(&db, &asc), [t3, t1, t2]);

        // Smart playlist guardada: `tracks_query` respeta el orden/límite de las reglas.
        let pl = db
            .write(|c| crate::db::repo_playlists::create_smart_playlist(c, "Top", &rules, None))
            .unwrap();
        let res = db
            .read(|c| {
                repo_tracks::tracks_query(
                    c,
                    &TracksQueryParams {
                        playlist_id: Some(pl.id),
                        sort: Some(SortKey::Rating),
                        dir: Some(SortDir::Asc),
                        limit: 10,
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        let ids: Vec<i64> = res.items.iter().map(|t| t.id).collect();
        assert_eq!(ids, [t2, t1]);

        // Orden de la biblioteca por rating con NULL al final en ambas direcciones.
        for dir in [SortDir::Asc, SortDir::Desc] {
            let res = db
                .read(|c| {
                    repo_tracks::tracks_query(
                        c,
                        &TracksQueryParams {
                            sort: Some(SortKey::Rating),
                            dir: Some(dir),
                            limit: 10,
                            ..Default::default()
                        },
                    )
                })
                .unwrap();
            assert_eq!(res.items.last().map(|t| t.id), Some(t3));
            let first = if dir == SortDir::Asc {
                Some(2)
            } else {
                Some(5)
            };
            assert_eq!(res.items[0].rating, first);
        }
    }

    #[test]
    fn track_v3_fields_filters_and_patch() {
        let (db, root) = new_db();
        let (a, b) = db
            .write(|c| {
                let mut x = upsert(root, "C:/Music/a.mp3", "A", Some("X"));
                x.genre = Some("Rock; Pop".to_string());
                x.year = Some(1995);
                x.replaygain_db = Some(-4.0);
                let mut y = upsert(root, "C:/Music/b.mp3", "B", Some("Y"));
                y.genre = Some("Jazz".to_string());
                y.year = Some(2010);
                Ok((
                    repo_tracks::upsert_track(c, &x)?,
                    repo_tracks::upsert_track(c, &y)?,
                ))
            })
            .unwrap();

        let q = |p: TracksQueryParams| -> Vec<i64> {
            db.read(|c| repo_tracks::tracks_query(c, &p))
                .unwrap()
                .items
                .into_iter()
                .map(|t| t.id)
                .collect()
        };
        let base = TracksQueryParams {
            limit: 10,
            sort: Some(SortKey::Title),
            ..Default::default()
        };
        assert_eq!(
            q(TracksQueryParams {
                genre: Some("pop".to_string()),
                ..base.clone()
            }),
            [a]
        );
        assert_eq!(
            q(TracksQueryParams {
                year_from: Some(2000),
                ..base.clone()
            }),
            [b]
        );
        assert_eq!(
            q(TracksQueryParams {
                year_from: Some(1990),
                year_to: Some(1999),
                ..base.clone()
            }),
            [a]
        );

        // Valoración y campos *_sort vía TrackPatch.
        let detail = db
            .write(|c| {
                repo_tracks::update_track_metadata(
                    c,
                    b,
                    &TrackPatch {
                        rating: Some(Some(4)),
                        title_sort: Some(Some("Bee".to_string())),
                        album_artist_sort: Some(Some("Why".to_string())),
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        assert_eq!(detail.rating, Some(4));
        assert_eq!(detail.title_sort.as_deref(), Some("Bee"));
        assert_eq!(detail.album_artist_sort.as_deref(), Some("Why"));
        assert_eq!(
            q(TracksQueryParams {
                min_rating: Some(3),
                ..base.clone()
            }),
            [b]
        );
        let bad = db.write(|c| {
            repo_tracks::update_track_metadata(
                c,
                b,
                &TrackPatch {
                    rating: Some(Some(9)),
                    ..Default::default()
                },
            )
        });
        assert!(matches!(bad, Err(AppError::InvalidInput(_))));
        assert!(matches!(
            db.write(|c| repo_tracks::set_track_rating(c, a, Some(0))),
            Err(AppError::InvalidInput(_))
        ));
        db.write(|c| repo_tracks::set_track_rating(c, b, None))
            .unwrap();
        let row = db.read(|c| repo_tracks::get_track_detail(c, b)).unwrap();
        assert_eq!(row.rating, None);

        // Lote: rating y género.
        let n = db
            .write(|c| {
                repo_tracks::batch_update_tracks(
                    c,
                    &[a, b],
                    &TrackPatch {
                        rating: Some(Some(3)),
                        genre: Some(Some("Blues".to_string())),
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        assert_eq!(n, 2);
        let genres = db.read(repo_tracks::list_genres).unwrap();
        assert_eq!(genres.len(), 1);
        assert_eq!(genres[0].genre, "Blues");
        assert_eq!(genres[0].track_count, 2);

        // Sonoridad: no se escribe sobre ReplayGain de etiquetas.
        assert!(!db
            .write(|c| repo_tracks::set_track_loudness(c, a, -9.0, -9.0))
            .unwrap());
        assert!(db
            .write(|c| repo_tracks::set_track_loudness(c, b, -12.0, -6.0))
            .unwrap());
        let da = db.read(|c| repo_tracks::get_track_detail(c, a)).unwrap();
        assert_eq!(da.replaygain_db, Some(-4.0));
        assert_eq!(da.replaygain_source, Some(ReplayGainSource::Tag));
        assert_eq!(da.loudness_lufs, None);
        let dbb = db.read(|c| repo_tracks::get_track_detail(c, b)).unwrap();
        assert_eq!(dbb.replaygain_db, Some(-6.0));
        assert_eq!(dbb.loudness_lufs, Some(-12.0));
        assert_eq!(dbb.replaygain_source, Some(ReplayGainSource::Analyzed));
        // Un reescaneo sin etiqueta conserva el valor analizado.
        db.write(|c| {
            let mut y = upsert(root, "C:/Music/b.mp3", "B", Some("Y"));
            y.genre = Some("Jazz".to_string());
            repo_tracks::upsert_track(c, &y)
        })
        .unwrap();
        let dbb = db.read(|c| repo_tracks::get_track_detail(c, b)).unwrap();
        assert_eq!(dbb.replaygain_db, Some(-6.0));

        // Años y purga de ausentes.
        let years = db.read(repo_tracks::list_years).unwrap();
        assert_eq!(years.len(), 2);
        assert_eq!(years[0].year, Some(1995));
        assert_eq!(years[0].decade, Some(1990));
        db.write(|c| repo_tracks::set_track_missing(c, a, true))
            .unwrap();
        assert_eq!(
            q(TracksQueryParams {
                missing_only: Some(true),
                ..base.clone()
            }),
            [a]
        );
        assert_eq!(
            db.write(|c| repo_tracks::purge_missing(c, Some(&[b])))
                .unwrap(),
            0
        );
        assert_eq!(
            db.write(|c| repo_tracks::purge_missing(c, None)).unwrap(),
            1
        );
        assert_eq!(q(base), [b]);

        // `remove_tracks` quita pistas presentes (no `missing`) e ignora ids inexistentes.
        assert_eq!(db.write(|c| repo_tracks::remove_tracks(c, &[])).unwrap(), 0);
        assert_eq!(
            db.write(|c| repo_tracks::remove_tracks(c, &[b, 9_999]))
                .unwrap(),
            1
        );
        let rest = db
            .read(|c| {
                repo_tracks::tracks_query(
                    c,
                    &TracksQueryParams {
                        limit: 50,
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        assert_eq!(rest.total, 0);
    }

    #[test]
    fn listen_threshold_skips_and_history() {
        // 50 % de la duración o 30 s, lo que ocurra antes.
        assert!(repo_stats::listen_reaches_threshold(
            30_000,
            Some(600_000),
            50,
            30
        ));
        assert!(repo_stats::listen_reaches_threshold(
            20_000,
            Some(40_000),
            50,
            30
        ));
        assert!(!repo_stats::listen_reaches_threshold(
            19_999,
            Some(40_000),
            50,
            30
        ));
        assert!(!repo_stats::listen_reaches_threshold(29_000, None, 50, 30));
        assert!(repo_stats::listen_reaches_threshold(30_000, None, 50, 30));

        let (db, root) = new_db();
        let id = db
            .write(|c| {
                repo_tracks::upsert_track(c, &upsert(root, "C:/Music/a.mp3", "A", Some("X")))
            })
            .unwrap();
        db.write(|c| {
            repo_stats::record_listen(c, id, 1_000, 90_000, false)?;
            repo_stats::record_listen(c, id, 2_000, 5_000, true)?;
            repo_tracks::record_play_event(c, id, 3_000, 120_000)?;
            Ok(())
        })
        .unwrap();
        let d = db.read(|c| repo_tracks::get_track_detail(c, id)).unwrap();
        assert_eq!(d.play_count, 2);
        assert_eq!(d.skip_count, 1);
        assert_eq!(d.last_played_at, Some(3_000));
        assert!(matches!(
            db.write(|c| repo_stats::record_listen(c, 9_999, 1, 1, false)),
            Err(AppError::NotFound(_))
        ));

        let hist = db
            .read(|c| {
                repo_stats::history_query(
                    c,
                    &HistoryQueryParams {
                        limit: 10,
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        assert_eq!(hist.total, 2);
        assert_eq!(hist.items[0].played_at, 3_000);
        let recent = db
            .read(|c| {
                repo_stats::history_query(
                    c,
                    &HistoryQueryParams {
                        limit: 10,
                        include_skipped: Some(true),
                        from: Some(1_500),
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        assert_eq!(recent.total, 2);
        assert!(recent.items.iter().any(|e| e.skipped));

        // Borrar la escucha más reciente y el salto recalcula los contadores.
        let ids: Vec<i64> = recent.items.iter().map(|e| e.event_id).collect();
        let deleted = db.write(|c| repo_stats::history_delete(c, &ids)).unwrap();
        assert_eq!(deleted, 2);
        let d = db.read(|c| repo_tracks::get_track_detail(c, id)).unwrap();
        assert_eq!(d.play_count, 1);
        assert_eq!(d.skip_count, 0);
        assert_eq!(d.last_played_at, Some(1_000));
    }

    #[test]
    fn duplicates_by_metadata_and_size() {
        let (db, root) = new_db();
        let ids = db
            .write(|c| {
                let mut a = upsert(root, "C:/Music/a.mp3", "Song  One", Some("Band"));
                a.duration_ms = Some(200_000);
                a.size = 111;
                let mut b = upsert(root, "C:/Music/b.flac", "song one", Some("BAND"));
                b.duration_ms = Some(201_500);
                b.size = 222;
                let mut c2 = upsert(root, "C:/Music/c.mp3", "Song One", Some("Band"));
                c2.duration_ms = Some(260_000);
                c2.size = 333;
                let mut d = upsert(root, "C:/Music/d.mp3", "Other", Some("X"));
                d.duration_ms = Some(99_000);
                d.size = 444;
                let mut e = upsert(root, "C:/Music/e.mp3", "Renamed", Some("Y"));
                e.duration_ms = Some(99_000);
                e.size = 444;
                Ok([
                    repo_tracks::upsert_track(c, &a)?,
                    repo_tracks::upsert_track(c, &b)?,
                    repo_tracks::upsert_track(c, &c2)?,
                    repo_tracks::upsert_track(c, &d)?,
                    repo_tracks::upsert_track(c, &e)?,
                ])
            })
            .unwrap();
        let groups = db.read(repo_tracks::find_duplicates).unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].reason, DuplicateReason::Metadata);
        assert_eq!(groups[0].track_ids, vec![ids[0], ids[1]]);
        assert_eq!(groups[1].reason, DuplicateReason::FileSize);
        assert_eq!(groups[1].track_ids, vec![ids[3], ids[4]]);
    }

    #[test]
    fn stats_by_hour_weekday_and_tops() {
        let (db, root) = new_db();
        let (t1, t2) = db
            .write(|c| {
                let mut a = upsert(root, "C:/Music/a.mp3", "A", Some("Queen feat. Bowie"));
                a.genre = Some("Rock".to_string());
                let mut b = upsert(root, "C:/Music/b.mp3", "B", Some("Miles"));
                b.genre = Some("Jazz".to_string());
                Ok((
                    repo_tracks::upsert_track(c, &a)?,
                    repo_tracks::upsert_track(c, &b)?,
                ))
            })
            .unwrap();
        let base = 1_700_000_000i64;
        let events = [
            (t1, base, false),
            (t1, base + 3_600, false),
            (t1, base + 86_400, false),
            (t2, base + 2 * 86_400, false),
            (t2, base + 2 * 86_400 + 60, true),
        ];
        db.write(|c| {
            for (id, at, skipped) in events {
                repo_stats::record_listen(c, id, at, 60_000, skipped)?;
            }
            Ok(())
        })
        .unwrap();

        // Hora y día local esperados calculados con SQLite (zona horaria del sistema).
        let mut expected_hours = vec![0i64; 24];
        let mut expected_days = vec![0i64; 7];
        db.read(|c| {
            for (_, at, _) in events.iter().filter(|e| !e.2) {
                let (h, w): (i64, i64) = c.query_row(
                    "SELECT CAST(strftime('%H', ?1, 'unixepoch', 'localtime') AS INTEGER), CAST(strftime('%w', ?1, 'unixepoch', 'localtime') AS INTEGER);",
                    [at],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                expected_hours[h as usize] += 1;
                expected_days[((w + 6) % 7) as usize] += 1;
            }
            Ok(())
        })
        .unwrap();

        let summary = db
            .read(|c| repo_stats::stats_summary(c, &StatsRangeParams::default()))
            .unwrap();
        assert_eq!(summary.total_plays, 4);
        assert_eq!(summary.total_listened_ms, 240_000);
        assert_eq!(summary.unique_tracks, 2);
        assert_eq!(summary.unique_artists, 2);
        assert_eq!(summary.plays_by_hour.len(), 24);
        assert_eq!(summary.plays_by_weekday.len(), 7);
        assert_eq!(summary.plays_by_hour, expected_hours);
        assert_eq!(summary.plays_by_weekday, expected_days);
        assert_eq!(summary.top_tracks[0].track_id, t1);
        assert_eq!(summary.top_tracks[0].plays, 3);
        assert_eq!(summary.top_artists[0].artist, "Queen");
        assert!(summary.top_artists.iter().all(|a| a.artist != "Bowie"));
        assert_eq!(summary.top_genres[0].genre, "Rock");

        // Rango: solo el último día.
        let range = StatsRangeParams {
            from: Some(base + 2 * 86_400),
            to: None,
        };
        let top = db
            .read(|c| repo_stats::stats_top_tracks(c, &range, 5))
            .unwrap();
        assert_eq!(top.len(), 1);
        assert_eq!(top[0].track_id, t2);
        let artists = db
            .read(|c| repo_stats::stats_top_artists(c, &range, 5))
            .unwrap();
        assert_eq!(artists[0].artist, "Miles");
    }

    #[test]
    fn eq_presets_bookmarks_and_scrobble_queue() {
        let (db, root) = new_db();
        let presets = db.read(repo_extras::list_eq_presets).unwrap();
        let names: Vec<_> = presets.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Plano", "Graves +", "Agudos +", "Voz", "Loudness"]);
        assert!(presets
            .iter()
            .all(|p| p.bands.len() <= repo_extras::MAX_EQ_BANDS));
        let builtin_id = presets[0].id;
        let input = |id: Option<i64>, name: &str| EqPresetInput {
            id,
            name: name.to_string(),
            preamp_db: -3.0,
            bands: vec![EqBand {
                kind: EqBandKind::LowShelf,
                freq_hz: 100.0,
                gain_db: 3.0,
                q: 0.7,
            }],
        };
        assert!(matches!(
            db.write(|c| repo_extras::save_eq_preset(c, &input(Some(builtin_id), "X"))),
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            db.write(|c| repo_extras::delete_eq_preset(c, builtin_id)),
            Err(AppError::InvalidInput(_))
        ));
        let mine = db
            .write(|c| repo_extras::save_eq_preset(c, &input(None, "Mío")))
            .unwrap();
        assert_eq!(mine.source, EqPresetSource::User);
        let renamed = db
            .write(|c| repo_extras::save_eq_preset(c, &input(Some(mine.id), "Mío 2")))
            .unwrap();
        assert_eq!(renamed.name, "Mío 2");
        assert!(matches!(
            db.write(|c| repo_extras::save_eq_preset(c, &input(None, "Plano"))),
            Err(AppError::InvalidInput(_))
        ));
        let mut too_many = input(None, "Mucho");
        too_many.bands = vec![too_many.bands[0]; 11];
        assert!(matches!(
            db.write(|c| repo_extras::save_eq_preset(c, &too_many)),
            Err(AppError::InvalidInput(_))
        ));
        // Seed idempotente.
        db.write(|c| repo_extras::seed_builtin_eq_presets(c))
            .unwrap();
        assert_eq!(db.read(repo_extras::list_eq_presets).unwrap().len(), 6);

        let track = db
            .write(|c| repo_tracks::upsert_track(c, &upsert(root, "C:/Music/a.mp3", "A", None)))
            .unwrap();
        db.write(|c| repo_extras::set_track_eq_preset(c, track, Some(mine.id)))
            .unwrap();
        let detail = db
            .read(|c| repo_tracks::get_track_detail(c, track))
            .unwrap();
        assert_eq!(detail.eq_preset_id, Some(mine.id));
        // Borrar el preset deja la pista sin preset (ON DELETE SET NULL).
        db.write(|c| repo_extras::delete_eq_preset(c, mine.id))
            .unwrap();
        assert_eq!(
            db.read(|c| repo_extras::get_track_eq_preset_id(c, track))
                .unwrap(),
            None
        );

        let b2 = db
            .write(|c| repo_extras::add_bookmark(c, track, 90_000, Some("Solo")))
            .unwrap();
        let b1 = db
            .write(|c| repo_extras::add_bookmark(c, track, 10_000, None))
            .unwrap();
        let list = db.read(|c| repo_extras::list_bookmarks(c, track)).unwrap();
        let order: Vec<i64> = list.iter().map(|b| b.id).collect();
        assert_eq!(order, [b1.id, b2.id]);
        db.write(|c| repo_extras::remove_bookmark(c, b1.id))
            .unwrap();
        assert!(matches!(
            db.write(|c| repo_extras::remove_bookmark(c, b1.id)),
            Err(AppError::NotFound(_))
        ));

        let lb = ScrobbleService::Listenbrainz;
        let ids = db
            .write(|c| {
                Ok(vec![
                    scrobble_queue::enqueue(c, lb, "{\"n\":1}")?,
                    scrobble_queue::enqueue(c, lb, "{\"n\":2}")?,
                    scrobble_queue::enqueue(c, ScrobbleService::Lastfm, "{}")?,
                ])
            })
            .unwrap();
        assert_eq!(
            db.read(|c| scrobble_queue::count_pending(c, lb)).unwrap(),
            2
        );
        let batch = db.read(|c| scrobble_queue::peek_batch(c, lb, 1)).unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].id, ids[0]);
        assert_eq!(
            db.write(|c| scrobble_queue::bump_attempts(c, &[ids[0]]))
                .unwrap(),
            1
        );
        let batch = db.read(|c| scrobble_queue::peek_batch(c, lb, 10)).unwrap();
        assert_eq!(batch[0].attempts, 1);
        assert_eq!(
            db.write(|c| scrobble_queue::mark_sent(c, &ids[..2]))
                .unwrap(),
            2
        );
        assert_eq!(
            db.read(|c| scrobble_queue::count_pending(c, lb)).unwrap(),
            0
        );
        assert_eq!(
            db.read(|c| scrobble_queue::count_pending(c, ScrobbleService::Lastfm))
                .unwrap(),
            1
        );
    }

    #[test]
    fn backup_v3_optional_fields_roundtrip_and_v2_import() {
        let (db, root) = new_db();
        let id = db
            .write(|c| repo_tracks::upsert_track(c, &upsert(root, "C:/Music/a.mp3", "A", None)))
            .unwrap();
        db.write(|c| {
            repo_tracks::set_track_rating(c, id, Some(4))?;
            repo_extras::add_bookmark(c, id, 5_000, Some("Intro"))?;
            repo_extras::save_eq_preset(
                c,
                &EqPresetInput {
                    id: None,
                    name: "Mi EQ".to_string(),
                    preamp_db: -2.0,
                    bands: vec![],
                },
            )?;
            Ok(())
        })
        .unwrap();

        let dir = temp_dir("bk");
        let path = dir.join("backup.json");
        db.read(|c| backup::export_backup_json(c, &path)).unwrap();
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains("\"rating\": 4"));
        assert!(json.contains("\"bookmarks\""));
        assert!(json.contains("\"eqPresets\""));
        assert!(!json.contains("\"Plano\""));

        // Restaurar en una base nueva con la misma pista.
        let (db2, root2) = new_db();
        let id2 = db2
            .write(|c| repo_tracks::upsert_track(c, &upsert(root2, "C:/Music/a.mp3", "A", None)))
            .unwrap();
        db2.write(|c| backup::import_backup_json(c, &path)).unwrap();
        let d = db2.read(|c| repo_tracks::get_track_detail(c, id2)).unwrap();
        assert_eq!(d.rating, Some(4));
        let marks = db2.read(|c| repo_extras::list_bookmarks(c, id2)).unwrap();
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].label.as_deref(), Some("Intro"));
        assert!(db2
            .read(repo_extras::list_eq_presets)
            .unwrap()
            .iter()
            .any(|p| p.name == "Mi EQ" && p.source == EqPresetSource::User));

        // Un backup v2 (sin campos v3) sigue importándose y no borra la valoración.
        let v2 = serde_json::json!({
            "version": 2,
            "exportedAt": 1,
            "settings": Settings::default(),
            "roots": [],
            "tracksMeta": {
                "C:/Music/a.mp3": {
                    "favorite": true,
                    "playCount": 7,
                    "lastPlayedAt": null,
                    "notes": null,
                    "customTags": [],
                    "links": [],
                    "lyricsLrc": null,
                    "lyricsTxt": null
                }
            },
            "playlists": []
        });
        let v2_path = dir.join("v2.json");
        std::fs::write(&v2_path, v2.to_string()).unwrap();
        let res = db2
            .write(|c| backup::import_backup_json(c, &v2_path))
            .unwrap();
        assert_eq!(res.updated_tracks, 1);
        let d = db2.read(|c| repo_tracks::get_track_detail(c, id2)).unwrap();
        assert_eq!(d.play_count, 7);
        assert!(d.favorite);
        assert_eq!(d.rating, Some(4));
        assert_eq!(
            db2.read(|c| repo_extras::list_bookmarks(c, id2))
                .unwrap()
                .len(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn performance_natural_sort_and_fuzzy_10k_rows() {
        let (db, root) = new_db();
        let mut tracks = Vec::with_capacity(10_000);
        for i in 0..10_000i32 {
            let mut t = upsert(
                root,
                &format!("C:/Music/track_{i:05}.mp3"),
                &format!("Track Title {i}"),
                Some(&format!("Artist {}", i % 100)),
            );
            t.album = Some(format!("Album {}", i % 500));
            t.genre = Some("Rock".to_string());
            tracks.push(t);
        }
        db.write(|c| repo_tracks::upsert_tracks_batch(c, &tracks))
            .unwrap();

        let natural = TracksQueryParams {
            sort: Some(SortKey::Title),
            dir: Some(SortDir::Asc),
            natural_sort: Some(true),
            offset: 500,
            limit: 50,
            ..Default::default()
        };
        // Calentamiento (prepara la caché de páginas).
        db.read(|c| repo_tracks::tracks_query(c, &natural)).unwrap();
        let start = Instant::now();
        let res = db.read(|c| repo_tracks::tracks_query(c, &natural)).unwrap();
        let elapsed_natural = start.elapsed();
        assert_eq!(res.total, 10_000);
        assert_eq!(res.items[0].title.as_deref(), Some("Track Title 500"));

        let fuzzy = TracksQueryParams {
            search: Some("Titel 4321".to_string()),
            fuzzy: Some(true),
            limit: 50,
            ..Default::default()
        };
        db.read(|c| repo_tracks::tracks_query(c, &fuzzy)).unwrap();
        let start = Instant::now();
        let res = db.read(|c| repo_tracks::tracks_query(c, &fuzzy)).unwrap();
        let elapsed_fuzzy = start.elapsed();
        assert!(res.total >= 1);
        assert_eq!(res.items[0].title.as_deref(), Some("Track Title 4321"));

        eprintln!("[PERF] 10k rows -> natural sort: {elapsed_natural:?}, fuzzy: {elapsed_fuzzy:?}");
        assert!(
            elapsed_natural < Duration::from_millis(30),
            "natural sort took {elapsed_natural:?}"
        );
        assert!(
            elapsed_fuzzy < Duration::from_millis(30),
            "fuzzy search took {elapsed_fuzzy:?}"
        );
    }
}

mod downloads_v6_tests {
    use rusqlite::Connection;

    use crate::db::{apply_migrations, repo_downloads, repo_tracks, Db};
    use crate::error::ErrorCode;
    use crate::state::{DownloadSettings, DownloadStatus, Settings};

    #[test]
    fn migration_v5_to_v6_creates_download_table_and_indexes() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE root (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, added_at INTEGER NOT NULL);
             CREATE TABLE track (id INTEGER PRIMARY KEY, root_id INTEGER NOT NULL REFERENCES root(id) ON DELETE CASCADE, path TEXT NOT NULL UNIQUE, size INTEGER NOT NULL, mtime INTEGER NOT NULL, added_at INTEGER NOT NULL);
             CREATE TABLE playlist (id INTEGER PRIMARY KEY, name TEXT NOT NULL, rules_json TEXT, created_at INTEGER NOT NULL, position REAL NOT NULL, folder_name TEXT);
             CREATE TABLE eq_preset (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, preamp_db REAL NOT NULL DEFAULT 0, bands_json TEXT NOT NULL, source TEXT NOT NULL, created_at INTEGER NOT NULL);
             CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO root (id, path, kind, added_at) VALUES (1, 'C:/Audio', 'local', 100);
             PRAGMA user_version = 5;",
        )
        .unwrap();

        apply_migrations(&conn).unwrap();

        let version: i32 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 6);

        let table_exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='download';",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(table_exists, 1);

        let idx_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name IN ('idx_download_status', 'idx_download_created_at');",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx_count, 2);

        // Los datos previos permanecen intactos.
        let root_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM root;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(root_count, 1);
    }

    #[test]
    fn repo_downloads_crud_retry_clear_and_recover() {
        let db = Db::open_in_memory().unwrap();

        let d1 = db
            .write(|c| {
                repo_downloads::insert_download(
                    c,
                    "https://example.org/a",
                    Some("Audio A"),
                    Some("C:/Descargas"),
                    None,
                )
            })
            .unwrap();
        let d2 = db
            .write(|c| {
                repo_downloads::insert_download(
                    c,
                    "https://example.org/b",
                    Some("Audio B"),
                    Some("C:/Descargas"),
                    None,
                )
            })
            .unwrap();
        let d3 = db
            .write(|c| {
                repo_downloads::insert_download(
                    c,
                    "https://example.org/c",
                    None,
                    Some("C:/Descargas"),
                    None,
                )
            })
            .unwrap();

        // Orden descendente (más reciente primero).
        let listed = db.read(repo_downloads::list_downloads).unwrap();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].id, d3.id);

        // Marcar d1 como done y d2 como error.
        db.write(|c| {
            repo_downloads::mark_done(c, d1.id, "C:/Descargas/a.m4a", None, Some("Audio A Final"))
        })
        .unwrap();
        db.write(|c| {
            repo_downloads::update_status(c, d2.id, DownloadStatus::Error, Some("fallo"), Some(999))
        })
        .unwrap();

        // Retry en `done` debe fallar con INVALID_INPUT.
        let retry_done_err = db
            .write(|c| repo_downloads::reset_for_retry(c, d1.id))
            .unwrap_err();
        assert_eq!(retry_done_err.code(), ErrorCode::InvalidInput);

        // Retry en `error` vuelve a `queued` y limpia error_message/finished_at.
        let retried = db
            .write(|c| repo_downloads::reset_for_retry(c, d2.id))
            .unwrap();
        assert_eq!(retried.status, DownloadStatus::Queued);
        assert!(retried.error_message.is_none());
        assert!(retried.finished_at.is_none());

        // `clear_history` borra solo terminales (d1 está `done`; d2 y d3 siguen `queued`).
        let cleared = db.write(|c| repo_downloads::clear_history(c)).unwrap();
        assert_eq!(cleared, 1);
        let remaining = db.read(repo_downloads::list_downloads).unwrap();
        assert_eq!(remaining.len(), 2);

        // `recover_interrupted` marca las filas activas/en cola como `cancelled`.
        let recovered = db
            .write(|c| repo_downloads::recover_interrupted(c))
            .unwrap();
        assert_eq!(recovered, 2);
        let after_recover = db.read(repo_downloads::list_downloads).unwrap();
        assert!(after_recover
            .iter()
            .all(|r| r.status == DownloadStatus::Cancelled));
    }

    #[test]
    fn download_settings_backward_compatible_persistence() {
        // Un JSON de Settings v3 (sin campo `downloads`) debe deserializar con valores por defecto seguros.
        let legacy_json = r#"{"theme":"dark","highContrast":false,"closeToTray":true,"maucxHalo":true,"visualizerMode":"bars","rescanIntervalMinutes":30,"replaygainEnabled":true,"replaygainPreampDb":0.0,"audioDevice":null,"uiScale":1.0,"autoBackupDrive":false,"backupPath":null,"miniPlayerAlwaysOnTop":true}"#;
        let parsed: Settings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.downloads, DownloadSettings::default());
        assert!(!parsed.downloads.enabled);
        assert!(!parsed.downloads.disclaimer_accepted);
        assert_eq!(parsed.downloads.max_concurrent, 2);
        assert_eq!(parsed.downloads.max_file_size_mb, 100);

        // Guardar y releer desde SQLite conserva `downloads`.
        let db = Db::open_in_memory().unwrap();
        let mut custom = Settings::default();
        custom.downloads.enabled = true;
        custom.downloads.disclaimer_accepted = true;
        custom.downloads.dest_dir = Some("D:/Audio/Descargas".into());
        custom.downloads.max_concurrent = 3;
        custom.downloads.max_file_size_mb = 250;

        db.write(|c| repo_tracks::set_settings(c, &custom)).unwrap();
        let reloaded = db.read(repo_tracks::get_settings).unwrap();
        assert_eq!(reloaded.downloads, custom.downloads);
    }
}

mod verbatim_repair {
    use super::*;

    fn upsert(db: &Db, root_id: i64, path: &str) -> i64 {
        let data = TrackUpsert {
            root_id,
            path: path.to_string(),
            size: 1_000,
            mtime: 1_700_000_000,
            ctime: None,
            title: Some("Believer".to_string()),
            artist: Some("Imagine Dragons".to_string()),
            album: None,
            album_artist: None,
            track_no: None,
            disc_no: None,
            year: None,
            genre: None,
            duration_ms: Some(204_383),
            sample_rate: None,
            bitrate: None,
            codec: None,
            artwork_id: None,
            replaygain_db: None,
            waveform: None,
        };
        db.write(|conn| repo_tracks::upsert_track(conn, &data))
            .unwrap()
    }

    #[test]
    fn strip_verbatim_prefix_handles_drive_unc_and_plain_paths() {
        assert_eq!(
            repo_tracks::strip_verbatim_prefix("//?/C:/Music/a.m4a"),
            "C:/Music/a.m4a"
        );
        assert_eq!(
            repo_tracks::strip_verbatim_prefix("//?/UNC/srv/share/a.m4a"),
            "//srv/share/a.m4a"
        );
        assert_eq!(
            repo_tracks::strip_verbatim_prefix("C:/Music/a.m4a"),
            "C:/Music/a.m4a"
        );
        assert_eq!(
            crate::library::scanner::normalize_path(std::path::Path::new(r"\\?\C:\Music\a.m4a")),
            "C:/Music/a.m4a"
        );
    }

    #[test]
    fn repair_merges_duplicate_into_original_and_is_idempotent() {
        let db = Db::open_in_memory().unwrap();
        let root = db
            .write(|conn| repo_tracks::add_root(conn, "C:/Music/yt", RootKind::Local))
            .unwrap();
        let orig = upsert(&db, root.id, "//?/C:/Music/yt/Believer [x].m4a");
        let dup = upsert(&db, root.id, "C:/Music/yt/Believer [x].m4a");
        db.write(|conn| {
            conn.execute_batch(&format!(
                "UPDATE track SET missing = 1, play_count = 3 WHERE id = {orig};
                 UPDATE track SET play_count = 2, rating = 4 WHERE id = {dup};
                 INSERT INTO play_event(track_id, played_at, listened_ms) VALUES ({orig}, 1, 1000);
                 INSERT INTO play_event(track_id, played_at, listened_ms) VALUES ({dup}, 2, 1000);
                 INSERT INTO track_link(track_id, platform, url) VALUES ({orig}, 'youtube', 'u');
                 INSERT INTO track_link(track_id, platform, url) VALUES ({dup}, 'youtube', 'u');
                 INSERT INTO download(url, status, file_path, track_id, created_at)
                   VALUES ('u', 'done', '//?/C:/Music/yt/Believer [x].m4a', {orig}, 1);"
            ))?;
            Ok(())
        })
        .unwrap();

        let repaired = db.write(|c| repo_tracks::repair_verbatim_paths(c)).unwrap();
        assert_eq!(repaired, 1);

        db.read(|conn| {
            let (path, missing, plays, rating): (String, i64, i64, Option<i64>) = conn.query_row(
                "SELECT path, missing, play_count, rating FROM track WHERE id = ?1;",
                [orig],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
            assert_eq!(path, "C:/Music/yt/Believer [x].m4a");
            assert_eq!(missing, 0);
            assert_eq!(plays, 5);
            assert_eq!(rating, Some(4));
            let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
            assert_eq!(count("SELECT COUNT(*) FROM track;"), 1);
            assert_eq!(
                count(&format!(
                    "SELECT COUNT(*) FROM play_event WHERE track_id = {orig};"
                )),
                2
            );
            assert_eq!(count("SELECT COUNT(*) FROM track_link;"), 1);
            assert_eq!(
                count("SELECT COUNT(*) FROM download WHERE file_path LIKE '//?/%';"),
                0
            );
            Ok(())
        })
        .unwrap();

        assert_eq!(
            db.write(|c| repo_tracks::repair_verbatim_paths(c)).unwrap(),
            0
        );
    }

    #[test]
    fn repair_without_duplicate_only_fixes_path() {
        let db = Db::open_in_memory().unwrap();
        let root = db
            .write(|conn| repo_tracks::add_root(conn, "C:/Music/yt", RootKind::Local))
            .unwrap();
        let orig = upsert(&db, root.id, "//?/C:/no/existe/x.m4a");
        assert_eq!(
            db.write(|c| repo_tracks::repair_verbatim_paths(c)).unwrap(),
            1
        );
        db.read(|conn| {
            let (path, missing): (String, i64) = conn.query_row(
                "SELECT path, missing FROM track WHERE id = ?1;",
                [orig],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            assert_eq!(path, "C:/no/existe/x.m4a");
            assert_eq!(missing, 1);
            Ok(())
        })
        .unwrap();
    }
}
