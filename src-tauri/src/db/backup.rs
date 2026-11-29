//! Módulo para exportación e importación de copias de seguridad en formato JSON (`docs/contracts/ipc.md`).

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::repo_playlists;
use crate::db::repo_tracks;
use crate::error::{AppError, AppResult};
use crate::state::{BackupRestoreResult, RootKind, Settings, TrackLink};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRoot {
    pub path: String,
    pub kind: RootKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupTrackMeta {
    pub favorite: bool,
    pub play_count: i64,
    pub last_played_at: Option<i64>,
    pub notes: Option<String>,
    #[serde(default)]
    pub custom_tags: Vec<String>,
    #[serde(default)]
    pub links: Vec<TrackLink>,
    pub lyrics_lrc: Option<String>,
    pub lyrics_txt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPlaylist {
    pub name: String,
    pub folder_name: Option<String>,
    pub rules_json: Option<String>,
    #[serde(default)]
    pub track_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupDocument {
    pub version: u32,
    pub exported_at: i64,
    pub settings: Settings,
    pub roots: Vec<BackupRoot>,
    pub tracks_meta: BTreeMap<String, BackupTrackMeta>,
    pub playlists: Vec<BackupPlaylist>,
}

/// Exporta la base de datos a un archivo JSON legible con metadatos de usuario y playlists.
pub fn export_backup_json(conn: &Connection, target_path: &Path) -> AppResult<String> {
    if let Some(parent) = target_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let doc = build_backup_document(conn, None)?;
    let json_str = serde_json::to_string_pretty(&doc)
        .map_err(|e| AppError::Internal(format!("Failed to serialize backup JSON: {e}")))?;

    std::fs::write(target_path, json_str)?;

    Ok(target_path.to_string_lossy().to_string())
}

/// Construye el documento de respaldo con los metadatos de usuario y playlists.
///
/// Con `root_id = Some(id)` solo incluye las pistas de esa raíz.
pub fn build_backup_document(conn: &Connection, root_id: Option<i64>) -> AppResult<BackupDocument> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let settings = repo_tracks::get_settings(conn)?;

    let roots_raw = repo_tracks::list_roots(conn)?;
    let roots: Vec<BackupRoot> = roots_raw
        .into_iter()
        .map(|r| BackupRoot {
            path: r.path,
            kind: r.kind,
        })
        .collect();

    let mut stmt = conn.prepare(
        r#"
        SELECT
            t.id,
            t.path,
            t.favorite,
            t.play_count,
            t.last_played_at,
            t.notes,
            t.custom_tags,
            t.lyrics_lrc,
            t.lyrics_txt
        FROM track t
        WHERE (?1 IS NULL OR t.root_id = ?1);
        "#,
    )?;

    let track_rows = stmt.query_map([root_id], |r| {
        let fav_int: i64 = r.get(2)?;
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            fav_int != 0,
            r.get::<_, i64>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
        ))
    })?;

    let mut link_stmt = conn
        .prepare("SELECT platform, url FROM track_link WHERE track_id = ?1 ORDER BY rowid ASC;")?;

    let mut tracks_meta = BTreeMap::new();
    for tr in track_rows {
        let (
            id,
            path,
            favorite,
            play_count,
            last_played_at,
            notes,
            custom_tags_raw,
            lyrics_lrc,
            lyrics_txt,
        ) = tr?;

        let custom_tags = match custom_tags_raw {
            Some(raw) => {
                if let Ok(vec) = serde_json::from_str::<Vec<String>>(&raw) {
                    vec
                } else {
                    raw.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                }
            }
            None => Vec::new(),
        };

        let link_rows = link_stmt.query_map([id], |r| {
            Ok(TrackLink {
                platform: r.get(0)?,
                url: r.get(1)?,
            })
        })?;
        let mut links = Vec::new();
        for l in link_rows {
            links.push(l?);
        }

        tracks_meta.insert(
            path,
            BackupTrackMeta {
                favorite,
                play_count,
                last_played_at,
                notes,
                custom_tags,
                links,
                lyrics_lrc,
                lyrics_txt,
            },
        );
    }

    let playlists_raw = repo_playlists::list_playlists(conn)?;
    let mut pt_stmt = conn.prepare(
        r#"
        SELECT t.path
        FROM playlist_track pt
        JOIN track t ON pt.track_id = t.id
        WHERE pt.playlist_id = ?1
        ORDER BY pt.position ASC, t.id ASC;
        "#,
    )?;

    let mut playlists = Vec::new();
    for p in playlists_raw {
        let track_paths = if p.rules_json.is_some() {
            Vec::new()
        } else {
            let path_rows = pt_stmt.query_map([p.id], |r| r.get::<_, String>(0))?;
            let mut paths = Vec::new();
            for pr in path_rows {
                paths.push(pr?);
            }
            paths
        };

        playlists.push(BackupPlaylist {
            name: p.name,
            folder_name: p.folder_name,
            rules_json: p.rules_json,
            track_paths,
        });
    }

    Ok(BackupDocument {
        version: 2,
        exported_at: now,
        settings,
        roots,
        tracks_meta,
        playlists,
    })
}

/// Restaura ajustes, metadatos de pistas (por coincidencia de ruta) y playlists desde un backup JSON.
pub fn import_backup_json(
    conn: &mut Connection,
    source_path: &Path,
) -> AppResult<BackupRestoreResult> {
    let content = std::fs::read_to_string(source_path)?;
    let doc: BackupDocument = serde_json::from_str(&content)
        .map_err(|e| AppError::InvalidInput(format!("Invalid backup JSON: {e}")))?;
    apply_backup_document(conn, &doc, true)
}

/// Aplica un documento de respaldo. Con `restore_settings_and_roots = false` solo restaura
/// metadatos de pistas y playlists (usado al importar un paquete de biblioteca).
pub fn apply_backup_document(
    conn: &mut Connection,
    doc: &BackupDocument,
    restore_settings_and_roots: bool,
) -> AppResult<BackupRestoreResult> {
    let tx = conn.transaction()?;

    // 1. Restaurar configuración
    if restore_settings_and_roots {
        let _ = repo_tracks::set_settings(&tx, &doc.settings);
    }

    // 2. Restaurar raíces sin duplicar rutas
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    {
        let mut root_stmt = tx.prepare(
            "INSERT INTO root (path, kind, added_at) VALUES (?1, ?2, ?3) ON CONFLICT(path) DO NOTHING;",
        )?;
        let roots: &[BackupRoot] = if restore_settings_and_roots {
            &doc.roots
        } else {
            &[]
        };
        for r in roots {
            let kind_str = match r.kind {
                RootKind::Local => "local",
                RootKind::Drive => "drive",
            };
            root_stmt.execute(rusqlite::params![r.path, kind_str, now])?;
        }
    }

    // 3. Restaurar metadatos de usuario para pistas existentes
    let mut updated_tracks = 0;
    {
        let mut find_track_stmt = tx.prepare(
            "SELECT id FROM track WHERE path = ?1 OR path = ?2 OR REPLACE(path, '\\', '/') = ?3 LIMIT 1;",
        )?;
        let mut update_meta_stmt = tx.prepare(
            r#"
            UPDATE track SET
                favorite = ?1,
                play_count = ?2,
                last_played_at = ?3,
                notes = ?4,
                custom_tags = ?5,
                lyrics_lrc = ?6,
                lyrics_txt = ?7
            WHERE id = ?8;
            "#,
        )?;
        let mut del_links_stmt = tx.prepare("DELETE FROM track_link WHERE track_id = ?1;")?;
        let mut ins_link_stmt = tx.prepare(
            "INSERT OR IGNORE INTO track_link (track_id, platform, url) VALUES (?1, ?2, ?3);",
        )?;

        for (path, meta) in &doc.tracks_meta {
            let norm = path.replace('\\', "/");
            let win = path.replace('/', "\\");

            let track_id_opt: Option<i64> = find_track_stmt
                .query_row(rusqlite::params![path, win, norm], |r| r.get(0))
                .optional()?;

            if let Some(track_id) = track_id_opt {
                let fav_int = if meta.favorite { 1 } else { 0 };
                let tags_json =
                    serde_json::to_string(&meta.custom_tags).unwrap_or_else(|_| "[]".to_string());

                update_meta_stmt.execute(rusqlite::params![
                    fav_int,
                    meta.play_count,
                    meta.last_played_at,
                    meta.notes,
                    tags_json,
                    meta.lyrics_lrc,
                    meta.lyrics_txt,
                    track_id
                ])?;

                del_links_stmt.execute([track_id])?;
                for link in &meta.links {
                    ins_link_stmt.execute(rusqlite::params![track_id, link.platform, link.url])?;
                }

                updated_tracks += 1;
            }
        }
    }

    // 4. Restaurar playlists sin duplicar por nombre
    let mut imported_playlists = 0;
    {
        let mut find_pl_stmt = tx.prepare("SELECT id FROM playlist WHERE name = ?1;")?;
        let mut update_pl_stmt =
            tx.prepare("UPDATE playlist SET rules_json = ?1, folder_name = ?2 WHERE id = ?3;")?;
        let mut insert_pl_stmt = tx.prepare(
            r#"
            INSERT INTO playlist (name, rules_json, created_at, position, folder_name)
            VALUES (?1, ?2, ?3, ?4, ?5)
            RETURNING id;
            "#,
        )?;
        let mut find_track_stmt = tx.prepare(
            "SELECT id FROM track WHERE path = ?1 OR path = ?2 OR REPLACE(path, '\\', '/') = ?3 LIMIT 1;",
        )?;
        let mut ins_pt_stmt = tx.prepare(
            r#"
            INSERT INTO playlist_track (playlist_id, track_id, position)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(playlist_id, track_id) DO UPDATE SET position = excluded.position;
            "#,
        )?;
        let mut del_pt_stmt = tx.prepare("DELETE FROM playlist_track WHERE playlist_id = ?1;")?;

        for pl in &doc.playlists {
            let existing_pl_id: Option<i64> = find_pl_stmt
                .query_row([&pl.name], |r| r.get(0))
                .optional()?;

            let playlist_id = if let Some(id) = existing_pl_id {
                update_pl_stmt.execute(rusqlite::params![pl.rules_json, pl.folder_name, id])?;
                del_pt_stmt.execute([id])?;
                id
            } else {
                let max_pos: Option<f64> =
                    tx.query_row("SELECT MAX(position) FROM playlist;", [], |r| r.get(0))?;
                let pos = max_pos.map_or(1.0, |p| p + 1.0);
                insert_pl_stmt.query_row(
                    rusqlite::params![pl.name, pl.rules_json, now, pos, pl.folder_name],
                    |r| r.get(0),
                )?
            };

            // Para listas manuales, asociar pistas coincidentes
            if pl.rules_json.is_none() && !pl.track_paths.is_empty() {
                let mut position = 1.0;
                for tpath in &pl.track_paths {
                    let norm = tpath.replace('\\', "/");
                    let win = tpath.replace('/', "\\");
                    let tid_opt: Option<i64> = find_track_stmt
                        .query_row(rusqlite::params![tpath, win, norm], |r| r.get(0))
                        .optional()?;
                    if let Some(tid) = tid_opt {
                        ins_pt_stmt.execute(rusqlite::params![playlist_id, tid, position])?;
                        position += 1.0;
                    }
                }
            }

            imported_playlists += 1;
        }
    }

    tx.commit()?;

    Ok(BackupRestoreResult {
        imported_playlists,
        updated_tracks,
    })
}
