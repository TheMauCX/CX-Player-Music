-- CX Player — Esquema SQLite congelado (WP01 + Extensión Fase 2 WP16 + Portadas propias v3 + Fase 7 v5 WP39 + Fase 8 v6 WP52)
-- Motor: SQLite 3 (rusqlite feature "bundled", SQLite >= 3.45) + FTS5 (tokenizadores unicode61 y trigram)
-- Versión de esquema: PRAGMA user_version = 6
-- Migración v4 -> v5 (implementa WP40 en `db/mod.rs`): solo ADD COLUMN y CREATE ... IF NOT EXISTS;
-- después rellena `track_artist` / `track_genre` desde `track.artist|album_artist|genre`
-- aplicando los separadores de `Settings` y reconstruye `track_fts_tri` con 'rebuild'.
-- Migración v5 -> v6 (implementa WP53 en `db/mod.rs`): solo CREATE TABLE IF NOT EXISTS download
-- y sus índices `idx_download_status` e `idx_download_created_at`. Sin alterar tablas previas.
-- Al abrir cada conexión se debe ejecutar:
--   PRAGMA journal_mode = WAL;
--   PRAGMA foreign_keys = ON;
--   PRAGMA synchronous = NORMAL;

CREATE TABLE IF NOT EXISTS root (
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL CHECK(kind IN ('local', 'drive')),
  added_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS artwork (
  id INTEGER PRIMARY KEY,
  hash TEXT NOT NULL UNIQUE,
  cache_path TEXT NOT NULL,
  dominant_color TEXT
);

CREATE TABLE IF NOT EXISTS track (
  id INTEGER PRIMARY KEY,
  root_id INTEGER NOT NULL REFERENCES root(id) ON DELETE CASCADE,
  path TEXT NOT NULL UNIQUE,
  size INTEGER NOT NULL,
  mtime INTEGER NOT NULL,
  ctime INTEGER,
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
  artwork_id INTEGER REFERENCES artwork(id) ON DELETE SET NULL,
  favorite INTEGER NOT NULL DEFAULT 0 CHECK(favorite IN (0, 1)),
  replaygain_db REAL,
  waveform BLOB,
  play_count INTEGER NOT NULL DEFAULT 0,
  last_played_at INTEGER,
  added_at INTEGER NOT NULL,
  missing INTEGER NOT NULL DEFAULT 0 CHECK(missing IN (0, 1)),
  notes TEXT,
  custom_tags TEXT,
  resume_pos_ms INTEGER,
  lyrics_txt TEXT,
  lyrics_lrc TEXT,
  -- v5 (Fase 7)
  rating INTEGER CHECK(rating IS NULL OR rating BETWEEN 1 AND 5),
  skip_count INTEGER NOT NULL DEFAULT 0,
  title_sort TEXT,
  artist_sort TEXT,
  album_sort TEXT,
  album_artist_sort TEXT,
  replaygain_source TEXT CHECK(replaygain_source IS NULL OR replaygain_source IN ('tag', 'analyzed')),
  loudness_lufs REAL,
  moodbar BLOB,
  eq_preset_id INTEGER REFERENCES eq_preset(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS track_link (
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  platform TEXT NOT NULL,
  url TEXT NOT NULL,
  PRIMARY KEY (track_id, url)
);

CREATE TABLE IF NOT EXISTS playlist (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  rules_json TEXT,
  created_at INTEGER NOT NULL,
  position REAL NOT NULL,
  folder_name TEXT
);

CREATE TABLE IF NOT EXISTS playlist_track (
  playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  position REAL NOT NULL,
  PRIMARY KEY (playlist_id, track_id)
);

CREATE TABLE IF NOT EXISTS play_event (
  id INTEGER PRIMARY KEY,
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  played_at INTEGER NOT NULL,
  listened_ms INTEGER NOT NULL,
  -- v5: 1 si la pista se saltó antes del umbral de escucha (`Settings.playCountThresholdPct`)
  skipped INTEGER NOT NULL DEFAULT 0 CHECK(skipped IN (0, 1))
);

CREATE TABLE IF NOT EXISTS kv (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- Índices para consultas rápidas (< 30 ms sobre 10 000+ filas)
CREATE INDEX IF NOT EXISTS idx_track_root_id ON track(root_id);
CREATE INDEX IF NOT EXISTS idx_track_artwork_id ON track(artwork_id);
CREATE INDEX IF NOT EXISTS idx_track_favorite ON track(favorite) WHERE favorite = 1;
CREATE INDEX IF NOT EXISTS idx_track_missing ON track(missing);
CREATE INDEX IF NOT EXISTS idx_track_artist ON track(artist COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_track_album ON track(album COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_track_title ON track(title COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_track_added_at ON track(added_at DESC);
CREATE INDEX IF NOT EXISTS idx_playlist_position ON playlist(position ASC);
CREATE INDEX IF NOT EXISTS idx_playlist_track_order ON playlist_track(playlist_id, position ASC);
CREATE INDEX IF NOT EXISTS idx_play_event_track_id ON play_event(track_id, played_at DESC);

-- Tabla virtual FTS5 sin diacríticos y con prefijos de 2 y 3 caracteres
CREATE VIRTUAL TABLE IF NOT EXISTS track_fts USING fts5(
  title,
  artist,
  album,
  album_artist,
  genre,
  content='track',
  content_rowid='id',
  tokenize="unicode61 remove_diacritics 2",
  prefix='2 3'
);

-- Triggers de sincronización automática entre track y track_fts
CREATE TRIGGER IF NOT EXISTS track_ai AFTER INSERT ON track BEGIN
  INSERT INTO track_fts(rowid, title, artist, album, album_artist, genre)
  VALUES (new.id, new.title, new.artist, new.album, new.album_artist, new.genre);
END;

CREATE TRIGGER IF NOT EXISTS track_ad AFTER DELETE ON track BEGIN
  INSERT INTO track_fts(track_fts, rowid, title, artist, album, album_artist, genre)
  VALUES ('delete', old.id, old.title, old.artist, old.album, old.album_artist, old.genre);
END;

CREATE TRIGGER IF NOT EXISTS track_au AFTER UPDATE OF title, artist, album, album_artist, genre ON track BEGIN
  INSERT INTO track_fts(track_fts, rowid, title, artist, album, album_artist, genre)
  VALUES ('delete', old.id, old.title, old.artist, old.album, old.album_artist, old.genre);
  INSERT INTO track_fts(rowid, title, artist, album, album_artist, genre)
  VALUES (new.id, new.title, new.artist, new.album, new.album_artist, new.genre);
END;

-- Portadas propias de álbum y artista (v3). Son independientes de `track.artwork_id`:
-- cambiar la portada de un álbum o artista NO modifica la portada de sus pistas.
-- `album` y `artist` usan el mismo nombre normalizado que `AlbumSummary.album` / `ArtistSummary.artist`.
CREATE TABLE IF NOT EXISTS album_cover (
  album TEXT PRIMARY KEY,
  artwork_id INTEGER NOT NULL REFERENCES artwork(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS artist_cover (
  artist TEXT PRIMARY KEY,
  artwork_id INTEGER NOT NULL REFERENCES artwork(id) ON DELETE CASCADE
);

-- ---------------------------------------------------------------------------
-- v5 (Fase 7, WP39): biblioteca, audio, marcadores y scrobbling
-- ---------------------------------------------------------------------------

-- Artistas normalizados por pista. `role`: 'main' (artista principal), 'feat' (invitado
-- extraído de "feat."/"ft." o de los separadores) y 'album' (artista del álbum).
-- `position` conserva el orden original dentro de cada rol.
CREATE TABLE IF NOT EXISTS track_artist (
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  role TEXT NOT NULL CHECK(role IN ('main', 'feat', 'album')),
  position INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (track_id, role, name)
);

-- Géneros normalizados por pista (separadores de `Settings.genreSeparators`).
CREATE TABLE IF NOT EXISTS track_genre (
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  PRIMARY KEY (track_id, name)
);

-- Presets de ecualizador paramétrico. `bands_json` = JSON de `EqBand[]` (máx. 10 bandas).
CREATE TABLE IF NOT EXISTS eq_preset (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  preamp_db REAL NOT NULL DEFAULT 0,
  bands_json TEXT NOT NULL,
  source TEXT NOT NULL CHECK(source IN ('builtin', 'user', 'autoeq')),
  created_at INTEGER NOT NULL
);

-- Marcadores dentro de una pista.
CREATE TABLE IF NOT EXISTS bookmark (
  id INTEGER PRIMARY KEY,
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  position_ms INTEGER NOT NULL,
  label TEXT,
  created_at INTEGER NOT NULL
);

-- Cola persistente de scrobbles pendientes (envío diferido sin conexión).
-- Nunca contiene tokens: las credenciales viven en el almacén seguro del sistema (`keyring`).
CREATE TABLE IF NOT EXISTS scrobble_queue (
  id INTEGER PRIMARY KEY,
  service TEXT NOT NULL CHECK(service IN ('listenbrainz', 'lastfm')),
  payload_json TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_track_artist_name ON track_artist(name COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_track_genre_name ON track_genre(name COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_track_rating ON track(rating) WHERE rating IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_track_last_played ON track(last_played_at DESC);
CREATE INDEX IF NOT EXISTS idx_track_year ON track(year);
CREATE INDEX IF NOT EXISTS idx_play_event_played_at ON play_event(played_at DESC);
CREATE INDEX IF NOT EXISTS idx_bookmark_track ON bookmark(track_id, position_ms ASC);

-- Índice de trigramas para búsqueda tolerante a erratas (`TracksQueryParams.fuzzy`).
CREATE VIRTUAL TABLE IF NOT EXISTS track_fts_tri USING fts5(
  title,
  artist,
  album,
  content='track',
  content_rowid='id',
  tokenize="trigram remove_diacritics 1"
);

CREATE TRIGGER IF NOT EXISTS track_tri_ai AFTER INSERT ON track BEGIN
  INSERT INTO track_fts_tri(rowid, title, artist, album)
  VALUES (new.id, new.title, new.artist, new.album);
END;

CREATE TRIGGER IF NOT EXISTS track_tri_ad AFTER DELETE ON track BEGIN
  INSERT INTO track_fts_tri(track_fts_tri, rowid, title, artist, album)
  VALUES ('delete', old.id, old.title, old.artist, old.album);
END;

CREATE TRIGGER IF NOT EXISTS track_tri_au AFTER UPDATE OF title, artist, album ON track BEGIN
  INSERT INTO track_fts_tri(track_fts_tri, rowid, title, artist, album)
  VALUES ('delete', old.id, old.title, old.artist, old.album);
  INSERT INTO track_fts_tri(rowid, title, artist, album)
  VALUES (new.id, new.title, new.artist, new.album);
END;

-- ---------------------------------------------------------------------------
-- v6 (Fase 8, WP52): cola e historial persistente de descargas con yt-dlp
-- ---------------------------------------------------------------------------

-- Registro persistente de descargas. Al limpiar historial solo se borran filas
-- en estados terminales (`done`, `error`, `cancelled`); nunca se borran archivos.
CREATE TABLE IF NOT EXISTS download (
  id INTEGER PRIMARY KEY,
  url TEXT NOT NULL,
  title TEXT,
  status TEXT NOT NULL CHECK(status IN ('queued', 'probing', 'downloading', 'processing', 'done', 'error', 'cancelled')),
  dest_dir TEXT,
  playlist_id INTEGER REFERENCES playlist(id) ON DELETE SET NULL,
  file_path TEXT,
  track_id INTEGER REFERENCES track(id) ON DELETE SET NULL,
  error_message TEXT,
  created_at INTEGER NOT NULL,
  finished_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_download_status ON download(status);
CREATE INDEX IF NOT EXISTS idx_download_created_at ON download(created_at DESC);
