-- CX Player — Esquema SQLite congelado (WP01 + Extensión Fase 2 WP16 + Portadas propias v3)
-- Motor: SQLite 3 (rusqlite feature "bundled") + FTS5
-- Versión de esquema: PRAGMA user_version = 4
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
  lyrics_lrc TEXT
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
  listened_ms INTEGER NOT NULL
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
