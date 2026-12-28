//! Music library: SQLite with an FTS5 index for instant search. Holds local
//! and downloaded tracks, favourites, playlists, play history and settings.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::analysis::Analysis;
use crate::model::{Group, Playlist, Provider, Source, Track};

const SCHEMA_VERSION: i64 = 3;

pub struct Library {
    conn: Mutex<Connection>,
    /// Hide short clips and sound effects (see `scanner::is_clip`) everywhere.
    hide_clips: AtomicBool,
}

const TRACK_COLS: &str = "id, title, artist, album, duration_ms, source, provider, location, \
     artwork, licence, download_allowed, download_url, genre, track_no, year, hue_a, hue_b";

fn row_to_track(r: &Row<'_>) -> rusqlite::Result<Track> {
    Ok(Track {
        id: r.get(0)?,
        title: r.get(1)?,
        artist: r.get(2)?,
        album: r.get(3)?,
        duration_ms: r.get(4)?,
        source: Source::parse(&r.get::<_, String>(5)?),
        provider: r
            .get::<_, Option<String>>(6)?
            .and_then(|p| Provider::parse(&p)),
        location: r.get(7)?,
        artwork: r.get(8)?,
        licence: r.get(9)?,
        download_allowed: r.get(10)?,
        download_url: r.get(11)?,
        genre: r.get(12)?,
        track_no: r.get(13)?,
        year: r.get(14)?,
        art_hues: (r.get(15)?, r.get(16)?),
        popularity: 0,
    })
}

/// How the Library screen sorts songs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Recent,
    Title,
    Artist,
    Album,
}

/// Playlists that fill themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Smart {
    OnRepeat,
    Calm,
    Intense,
    Running,
    Unplayed,
    Forgotten,
}

impl Smart {
    pub const ALL: [Smart; 6] = [
        Smart::OnRepeat,
        Smart::Calm,
        Smart::Intense,
        Smart::Running,
        Smart::Unplayed,
        Smart::Forgotten,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Smart::OnRepeat => "On repeat",
            Smart::Calm => "Calm",
            Smart::Intense => "Intense",
            Smart::Running => "Running",
            Smart::Unplayed => "Never played",
            Smart::Forgotten => "Forgotten favourites",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Smart::OnRepeat => "What you've played most this month",
            Smart::Calm => "The quietest quarter of your library",
            Smart::Intense => "The hardest-hitting quarter of your library",
            Smart::Running => "150 to 185 steps a minute",
            Smart::Unplayed => "Songs you haven't tried yet",
            Smart::Forgotten => "Songs you've left for a month or more",
        }
    }
}

impl Library {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS tracks(
                id TEXT PRIMARY KEY, title TEXT NOT NULL, artist TEXT NOT NULL, album TEXT NOT NULL,
                duration_ms INTEGER NOT NULL, source TEXT NOT NULL, provider TEXT, location TEXT NOT NULL,
                artwork TEXT, licence TEXT, download_allowed INTEGER NOT NULL DEFAULT 0,
                download_url TEXT, genre TEXT, track_no INTEGER, year INTEGER,
                hue_a INTEGER NOT NULL DEFAULT 0, hue_b INTEGER NOT NULL DEFAULT 0,
                mtime INTEGER NOT NULL DEFAULT 0, size INTEGER NOT NULL DEFAULT 0,
                added_at INTEGER NOT NULL DEFAULT (strftime('%s','now')));
             CREATE INDEX IF NOT EXISTS tracks_location ON tracks(location);
             CREATE VIRTUAL TABLE IF NOT EXISTS tracks_fts USING fts5(
                title, artist, album, genre, content='tracks', content_rowid='rowid',
                tokenize='unicode61 remove_diacritics 2');
             CREATE TRIGGER IF NOT EXISTS tracks_ai AFTER INSERT ON tracks BEGIN
                INSERT INTO tracks_fts(rowid, title, artist, album, genre)
                VALUES (new.rowid, new.title, new.artist, new.album, coalesce(new.genre,''));
             END;
             CREATE TRIGGER IF NOT EXISTS tracks_ad AFTER DELETE ON tracks BEGIN
                INSERT INTO tracks_fts(tracks_fts, rowid, title, artist, album, genre)
                VALUES ('delete', old.rowid, old.title, old.artist, old.album, coalesce(old.genre,''));
             END;
             CREATE TRIGGER IF NOT EXISTS tracks_au AFTER UPDATE ON tracks BEGIN
                INSERT INTO tracks_fts(tracks_fts, rowid, title, artist, album, genre)
                VALUES ('delete', old.rowid, old.title, old.artist, old.album, coalesce(old.genre,''));
                INSERT INTO tracks_fts(rowid, title, artist, album, genre)
                VALUES (new.rowid, new.title, new.artist, new.album, coalesce(new.genre,''));
             END;
             CREATE TABLE IF NOT EXISTS favourites(track_id TEXT PRIMARY KEY,
                track_json TEXT NOT NULL, added_at INTEGER NOT NULL DEFAULT (strftime('%s','now')));
             CREATE TABLE IF NOT EXISTS playlists(id INTEGER PRIMARY KEY, name TEXT NOT NULL,
                created_at INTEGER NOT NULL DEFAULT (strftime('%s','now')));
             CREATE TABLE IF NOT EXISTS playlist_items(playlist_id INTEGER NOT NULL
                REFERENCES playlists(id) ON DELETE CASCADE, position INTEGER NOT NULL,
                track_json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS plays(track_id TEXT NOT NULL, track_json TEXT NOT NULL,
                played_at INTEGER NOT NULL DEFAULT (strftime('%s','now')));
             CREATE INDEX IF NOT EXISTS plays_at ON plays(played_at);
             CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS searches(query TEXT PRIMARY KEY, at INTEGER NOT NULL);",
        )?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let has_clip: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('tracks') WHERE name='clip'")?
            .exists([])?;
        if !has_clip {
            conn.execute_batch(
                "ALTER TABLE tracks ADD COLUMN clip INTEGER NOT NULL DEFAULT 0;
                 CREATE TABLE IF NOT EXISTS lookups(key TEXT PRIMARY KEY, at INTEGER NOT NULL, ok INTEGER NOT NULL);",
            )?;
        }
        let has_dup: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('tracks') WHERE name='dup'")?
            .exists([])?;
        if !has_dup {
            conn.execute_batch("ALTER TABLE tracks ADD COLUMN dup INTEGER NOT NULL DEFAULT 0;")?;
        }
        if version < 2 {
            // v2 reads tags, durations and clips better: re-read every local file once.
            conn.execute("UPDATE tracks SET mtime=0 WHERE source='local'", [])?;
        }
        if version < 3 {
            // v3 removes download times from names, without re-reading files, so
            // names edited in the app stay as they are.
            let titles: Vec<(String, String)> = conn
                .prepare("SELECT id, title FROM tracks WHERE source='local'")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            for (id, title) in titles {
                let name = crate::scanner::strip_stamp(&title);
                if name != title {
                    conn.execute("UPDATE tracks SET title=?1 WHERE id=?2", [name, &id])?;
                }
            }
        }
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS lookups(key TEXT PRIMARY KEY, at INTEGER NOT NULL, ok INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS events(track_id TEXT NOT NULL, artist TEXT NOT NULL,
                genre TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL, weight REAL NOT NULL,
                at INTEGER NOT NULL DEFAULT (strftime('%s','now')));
             CREATE INDEX IF NOT EXISTS events_at ON events(at);
             CREATE TABLE IF NOT EXISTS analysis(track_id TEXT PRIMARY KEY, ok INTEGER NOT NULL,
                bpm REAL NOT NULL DEFAULT 0, energy REAL NOT NULL DEFAULT 0,
                loudness REAL NOT NULL DEFAULT 0, peak REAL NOT NULL DEFAULT 0,
                start_ms INTEGER NOT NULL DEFAULT 0, end_ms INTEGER NOT NULL DEFAULT 0,
                wave BLOB NOT NULL DEFAULT x'');
             CREATE TABLE IF NOT EXISTS moments(track_id TEXT NOT NULL, at_ms INTEGER NOT NULL,
                PRIMARY KEY(track_id, at_ms));",
        )?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(Library {
            conn: Mutex::new(conn),
            hide_clips: AtomicBool::new(true),
        })
    }

    // ------------------------------------------------------------- tracks --

    pub fn upsert(&self, t: &Track, mtime: i64, size: i64) -> rusqlite::Result<()> {
        self.upsert_file(t, mtime, size, false)
    }

    /// Like `upsert`, marking the file as a short clip / sound effect or not.
    pub fn upsert_file(
        &self,
        t: &Track,
        mtime: i64,
        size: i64,
        clip: bool,
    ) -> rusqlite::Result<()> {
        self.conn.lock().execute(
            "INSERT INTO tracks(id, title, artist, album, duration_ms, source, provider, location,
                artwork, licence, download_allowed, download_url, genre, track_no, year, hue_a, hue_b,
                mtime, size, clip)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)
             ON CONFLICT(id) DO UPDATE SET title=excluded.title, artist=excluded.artist,
                album=excluded.album, duration_ms=excluded.duration_ms, source=excluded.source,
                provider=excluded.provider, location=excluded.location, artwork=excluded.artwork,
                licence=excluded.licence, download_allowed=excluded.download_allowed,
                download_url=excluded.download_url, genre=excluded.genre, track_no=excluded.track_no,
                year=excluded.year, hue_a=excluded.hue_a, hue_b=excluded.hue_b,
                mtime=excluded.mtime, size=excluded.size, clip=excluded.clip",
            params![
                t.id,
                t.title,
                t.artist,
                t.album,
                t.duration_ms,
                t.source.as_str(),
                t.provider.map(|p| p.as_str()),
                t.location,
                t.artwork,
                t.licence,
                t.download_allowed,
                t.download_url,
                t.genre,
                t.track_no,
                t.year,
                t.art_hues.0,
                t.art_hues.1,
                mtime,
                size,
                clip
            ],
        )?;
        Ok(())
    }

    /// (mtime, size) for an indexed file, to skip unchanged files on rescan.
    pub fn file_stamp(&self, location: &str) -> Option<(i64, i64)> {
        self.conn
            .lock()
            .query_row(
                "SELECT mtime, size FROM tracks WHERE location=?1",
                [location],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn get(&self, id: &str) -> Option<Track> {
        let sql = format!("SELECT {TRACK_COLS} FROM tracks WHERE id=?1");
        self.conn
            .lock()
            .query_row(&sql, [id], row_to_track)
            .optional()
            .ok()
            .flatten()
    }

    pub fn remove(&self, id: &str) -> rusqlite::Result<()> {
        self.conn
            .lock()
            .execute("DELETE FROM tracks WHERE id=?1", [id])?;
        Ok(())
    }

    /// Removes local tracks whose files are gone. Returns how many.
    pub fn prune_missing(&self) -> usize {
        let locs: Vec<(String, String)> = {
            let c = self.conn.lock();
            let Ok(mut st) = c.prepare("SELECT id, location FROM tracks WHERE source != 'online'")
            else {
                return 0;
            };
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map(|it| it.flatten().collect())
                .unwrap_or_default()
        };
        let mut n = 0;
        for (id, loc) in locs {
            if !Path::new(&loc).exists() && self.remove(&id).is_ok() {
                n += 1;
            }
        }
        n
    }

    /// SQL condition hiding clips when that setting is on.
    fn vis(&self) -> &'static str {
        if self.hide_clips.load(Ordering::Relaxed) {
            "clip=0 AND dup=0"
        } else {
            "dup=0"
        }
    }

    /// Hides extra copies of the same song (same title, about the same
    /// length) kept in several folders, keeping the biggest file of each.
    /// Returns how many copies are hidden.
    pub fn mark_duplicates(&self) -> usize {
        let rows: Vec<(String, String, i64, i64)> = {
            let c = self.conn.lock();
            let Ok(mut st) = c.prepare(
                "SELECT id, title, duration_ms, size FROM tracks
                 WHERE source IN ('local','downloaded') AND clip=0",
            ) else {
                return 0;
            };
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map(|it| it.flatten().collect())
                .unwrap_or_default()
        };
        let mut groups: std::collections::HashMap<String, Vec<(String, i64, i64)>> =
            Default::default();
        for (id, title, dur, size) in rows {
            let key = crate::providers::normalize(&title);
            if key.len() < 3 {
                continue;
            }
            groups.entry(key).or_default().push((id, dur, size));
        }
        let mut hide = Vec::new();
        for (_, mut g) in groups {
            if g.len() < 2 {
                continue;
            }
            // Biggest first (best quality), id as a stable tie-break.
            g.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            let mut kept: Vec<i64> = Vec::new();
            for (id, dur, _) in g {
                if kept
                    .iter()
                    .any(|k| *k == 0 || dur == 0 || (k - dur).abs() <= 4_000)
                {
                    hide.push(id);
                } else {
                    kept.push(dur);
                }
            }
        }
        let mut c = self.conn.lock();
        let Ok(tx) = c.transaction() else { return 0 };
        let _ = tx.execute("UPDATE tracks SET dup=0 WHERE dup<>0", []);
        for id in &hide {
            let _ = tx.execute("UPDATE tracks SET dup=1 WHERE id=?1", [id]);
        }
        let _ = tx.commit();
        hide.len()
    }

    pub fn set_hide_clips(&self, hide: bool) {
        self.hide_clips.store(hide, Ordering::Relaxed);
    }

    /// Files classified as short clips or sound effects.
    pub fn clip_count(&self) -> u32 {
        self.conn
            .lock()
            .query_row("SELECT count(*) FROM tracks WHERE clip=1", [], |r| r.get(0))
            .unwrap_or(0)
    }

    /// (id, location, duration_ms, clip) of every local file, for folder-level checks.
    pub fn local_files(&self) -> Vec<(String, String, u32, bool)> {
        let c = self.conn.lock();
        let Ok(mut st) =
            c.prepare("SELECT id, location, duration_ms, clip FROM tracks WHERE source='local'")
        else {
            return Vec::new();
        };
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }

    pub fn set_clip(&self, id: &str, clip: bool) {
        let _ = self
            .conn
            .lock()
            .execute("UPDATE tracks SET clip=?2 WHERE id=?1", params![id, clip]);
    }

    /// Fills in a duration learned at playback for a file whose headers lacked one.
    pub fn set_duration(&self, id: &str, ms: u32) {
        let _ = self.conn.lock().execute(
            "UPDATE tracks SET duration_ms=?2 WHERE id=?1 AND duration_ms=0",
            params![id, ms],
        );
    }

    /// Replaces title/artist/album/artwork after an online metadata match.
    pub fn apply_metadata(
        &self,
        id: &str,
        title: &str,
        artist: &str,
        album: &str,
        artwork: Option<&str>,
        genre: Option<&str>,
    ) {
        let _ = self.conn.lock().execute(
            "UPDATE tracks SET title=?2, artist=?3, album=CASE WHEN ?4='' THEN album ELSE ?4 END,
                artwork=coalesce(?5, artwork), genre=coalesce(genre, ?6) WHERE id=?1",
            params![id, title, artist, album, artwork, genre],
        );
    }

    /// Local tracks still missing artwork (or untagged), for the metadata fixer.
    pub fn needing_metadata(&self, limit: usize) -> Vec<Track> {
        self.query(
            &format!(
                "SELECT {TRACK_COLS} FROM tracks t WHERE source!='online' AND clip=0
                 AND (artwork IS NULL OR artist='Unknown artist')
                 AND NOT EXISTS (SELECT 1 FROM lookups l WHERE l.key='meta:'||t.id)
                 ORDER BY added_at DESC LIMIT ?1"
            ),
            [limit as i64],
        )
    }

    /// Remembers that an online lookup ran for `key` (so it is not repeated).
    pub fn mark_lookup(&self, key: &str, ok: bool) {
        let _ = self.conn.lock().execute(
            "INSERT OR REPLACE INTO lookups(key, at, ok) VALUES (?1, strftime('%s','now'), ?2)",
            params![key, ok],
        );
    }

    /// Lets lyrics be looked up again (their cache was cleared).
    pub fn forget_lyrics_lookups(&self) {
        let _ = self
            .conn
            .lock()
            .execute("DELETE FROM lookups WHERE key LIKE 'lyrics:%'", []);
    }

    /// Cover files the library points at.
    pub fn artwork_in_use(&self) -> std::collections::HashSet<String> {
        self.strings("SELECT artwork FROM tracks WHERE artwork IS NOT NULL", [])
            .into_iter()
            .collect()
    }

    pub fn lookup_done(&self, key: &str) -> bool {
        self.conn
            .lock()
            .query_row("SELECT 1 FROM lookups WHERE key=?1", [key], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    fn query(&self, sql: &str, p: impl rusqlite::Params) -> Vec<Track> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(sql) else {
            return Vec::new();
        };
        st.query_map(p, row_to_track)
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }

    pub fn tracks(&self, source: Option<Source>, sort: Sort) -> Vec<Track> {
        let order = match sort {
            Sort::Recent => "added_at DESC, title COLLATE NOCASE",
            Sort::Title => "title COLLATE NOCASE",
            Sort::Artist => "artist COLLATE NOCASE, album COLLATE NOCASE, track_no",
            Sort::Album => "album COLLATE NOCASE, track_no, title COLLATE NOCASE",
        };
        match source {
            Some(s) => self.query(
                &format!(
                    "SELECT {TRACK_COLS} FROM tracks WHERE source=?1 AND {} ORDER BY {order}",
                    self.vis()
                ),
                [s.as_str()],
            ),
            None => self.query(
                &format!(
                    "SELECT {TRACK_COLS} FROM tracks WHERE {} ORDER BY {order}",
                    self.vis()
                ),
                [],
            ),
        }
    }

    pub fn count(&self, source: Option<Source>) -> u32 {
        let vis = self.vis();
        let c = self.conn.lock();
        match source {
            Some(s) => c.query_row(
                &format!("SELECT count(*) FROM tracks WHERE source=?1 AND {vis}"),
                [s.as_str()],
                |r| r.get(0),
            ),
            None => c.query_row(
                &format!("SELECT count(*) FROM tracks WHERE {vis}"),
                [],
                |r| r.get(0),
            ),
        }
        .unwrap_or(0)
    }

    /// The newest songs in the library.
    pub fn newest(&self, limit: usize) -> Vec<Track> {
        self.query(
            &format!(
                "SELECT {TRACK_COLS} FROM tracks WHERE {} ORDER BY added_at DESC, title COLLATE NOCASE LIMIT ?1",
                self.vis()
            ),
            [limit as i64],
        )
    }

    pub fn downloaded_ids(&self) -> Vec<String> {
        self.strings("SELECT id FROM tracks WHERE source='downloaded'", [])
    }

    /// Paths of the songs on this device.
    pub fn local_paths(&self) -> Vec<String> {
        self.strings("SELECT location FROM tracks WHERE source='local'", [])
    }

    fn strings(&self, sql: &str, p: impl rusqlite::Params) -> Vec<String> {
        let c = self.conn.lock();
        c.prepare(sql)
            .and_then(|mut st| Ok(st.query_map(p, |r| r.get(0))?.flatten().collect()))
            .unwrap_or_default()
    }

    // ----------------------------------------------------------- analysis --

    /// Songs on this device whose audio hasn't been measured, newest first.
    pub fn needing_analysis(&self, limit: usize) -> Vec<Track> {
        self.query(
            &format!(
                "SELECT {TRACK_COLS} FROM tracks t WHERE source!='online' AND {}
                 AND NOT EXISTS (SELECT 1 FROM analysis a WHERE a.track_id=t.id)
                 ORDER BY added_at DESC LIMIT ?1",
                self.vis()
            ),
            [limit as i64],
        )
    }

    /// How many songs are still to be measured.
    pub fn unmeasured(&self) -> usize {
        self.conn
            .lock()
            .query_row(
                &format!(
                    "SELECT count(*) FROM tracks t WHERE source!='online' AND {}
                     AND NOT EXISTS (SELECT 1 FROM analysis a WHERE a.track_id=t.id)",
                    self.vis()
                ),
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0) as usize
    }

    /// Stores a result; `None` remembers that the file can't be measured.
    pub fn set_analysis(&self, id: &str, a: Option<&Analysis>) {
        let none = Analysis::default();
        let (ok, a) = (a.is_some(), a.unwrap_or(&none));
        let _ = self.conn.lock().execute(
            "INSERT OR REPLACE INTO analysis(track_id, ok, bpm, energy, loudness, peak, start_ms, end_ms, wave)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![id, ok, a.bpm, a.energy, a.loudness, a.peak, a.start_ms as i64, a.end_ms as i64, a.wave],
        );
    }

    pub fn analysis(&self, id: &str) -> Option<Analysis> {
        self.conn
            .lock()
            .query_row(
                "SELECT bpm, energy, loudness, peak, start_ms, end_ms, wave FROM analysis
                 WHERE track_id=?1 AND ok=1",
                [id],
                |r| {
                    Ok(Analysis {
                        bpm: r.get(0)?,
                        energy: r.get(1)?,
                        loudness: r.get(2)?,
                        peak: r.get(3)?,
                        start_ms: r.get::<_, i64>(4)? as u64,
                        end_ms: r.get::<_, i64>(5)? as u64,
                        wave: r.get(6)?,
                    })
                },
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Whether the song was measured already (or can't be).
    pub fn is_measured(&self, id: &str) -> bool {
        self.conn
            .lock()
            .query_row("SELECT 1 FROM analysis WHERE track_id=?1", [id], |_| Ok(()))
            .is_ok()
    }

    /// (tempo, energy) of every measured song in the library, by id.
    pub fn sound_points(&self) -> Vec<(String, f32, f32)> {
        let c = self.conn.lock();
        c.prepare(&format!(
            "SELECT t.id, a.bpm, a.energy FROM analysis a JOIN tracks t ON t.id=a.track_id
             WHERE a.ok=1 AND {} ORDER BY a.energy, t.id",
            self.vis()
        ))
        .and_then(|mut st| {
            Ok(st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .flatten()
                .collect())
        })
        .unwrap_or_default()
    }

    /// Tracks for `ids`, in that order; unknown ids are left out.
    pub fn by_ids(&self, ids: &[String]) -> Vec<Track> {
        ids.iter().filter_map(|id| self.get(id)).collect()
    }

    // ------------------------------------------------------------ moments --

    /// Bookmarks in a song, in ms.
    pub fn moments(&self, id: &str) -> Vec<u64> {
        let c = self.conn.lock();
        c.prepare("SELECT at_ms FROM moments WHERE track_id=?1 ORDER BY at_ms")
            .and_then(|mut st| {
                Ok(st
                    .query_map([id], |r| r.get::<_, i64>(0))?
                    .flatten()
                    .map(|v| v as u64)
                    .collect())
            })
            .unwrap_or_default()
    }

    /// Adds a bookmark, or removes the one within 1.5 s of it. True if added.
    pub fn toggle_moment(&self, id: &str, at_ms: u64) -> bool {
        let c = self.conn.lock();
        let gone = c
            .execute(
                "DELETE FROM moments WHERE track_id=?1 AND abs(at_ms - ?2) < 1500",
                params![id, at_ms as i64],
            )
            .unwrap_or(0);
        gone == 0
            && c.execute(
                "INSERT INTO moments(track_id, at_ms) VALUES (?1, ?2)",
                params![id, at_ms as i64],
            )
            .is_ok()
    }

    // -------------------------------------------------------- smart lists --

    /// A playlist that keeps itself up to date.
    pub fn smart(&self, s: Smart) -> Vec<Track> {
        let cols = TRACK_COLS
            .split(", ")
            .map(|c| format!("t.{c}"))
            .collect::<Vec<_>>()
            .join(", ");
        let (join, cond, order) = match s {
            Smart::Unplayed => (
                "",
                "NOT EXISTS (SELECT 1 FROM plays p WHERE p.track_id=t.id)",
                "t.added_at DESC, t.id",
            ),
            Smart::OnRepeat => (
                "JOIN (SELECT track_id, count(*) n FROM plays
                       WHERE played_at > strftime('%s','now') - 2592000
                       GROUP BY track_id HAVING n >= 2) p ON p.track_id=t.id",
                "1",
                "p.n DESC, t.id",
            ),
            Smart::Forgotten => (
                "JOIN (SELECT track_id, count(*) n, max(played_at) last FROM plays
                       GROUP BY track_id) p ON p.track_id=t.id",
                "p.last < strftime('%s','now') - 2592000",
                "p.n DESC, t.id",
            ),
            // The calmest and most intense quarter of this library, not a fixed level.
            Smart::Calm => (
                "JOIN (SELECT track_id, energy, percent_rank() OVER (ORDER BY energy) r
                       FROM analysis WHERE ok=1) a ON a.track_id=t.id",
                "a.r <= 0.25",
                "a.energy, t.id",
            ),
            Smart::Intense => (
                "JOIN (SELECT track_id, energy, percent_rank() OVER (ORDER BY energy) r
                       FROM analysis WHERE ok=1) a ON a.track_id=t.id",
                "a.r >= 0.75",
                "a.energy DESC, t.id",
            ),
            Smart::Running => (
                "JOIN analysis a ON a.track_id=t.id AND a.ok=1",
                "(a.bpm BETWEEN 150 AND 185 OR a.bpm BETWEEN 75 AND 92.5) AND a.energy > 0.45",
                "a.energy DESC, t.id",
            ),
        };
        self.query(
            &format!(
                "SELECT {cols} FROM tracks t {join} WHERE {} AND {cond} ORDER BY {order} LIMIT 200",
                self.vis().replace("clip", "t.clip")
            ),
            [],
        )
    }

    /// Corrects a song's names by hand.
    pub fn edit_track(&self, id: &str, title: &str, artist: &str, album: &str) {
        let _ = self.conn.lock().execute(
            "UPDATE tracks SET title=?2, artist=?3, album=?4 WHERE id=?1",
            params![id, title, artist, album],
        );
    }

    pub fn album_tracks(&self, album: &str) -> Vec<Track> {
        self.query(
            &format!(
                "SELECT {TRACK_COLS} FROM tracks WHERE album=?1 AND {} ORDER BY track_no, title COLLATE NOCASE",
                self.vis()
            ),
            [album],
        )
    }

    pub fn artist_tracks(&self, artist: &str) -> Vec<Track> {
        self.query(
            &format!(
                "SELECT {TRACK_COLS} FROM tracks WHERE artist=?1 AND {} ORDER BY album COLLATE NOCASE, track_no",
                self.vis()
            ),
            [artist],
        )
    }

    pub fn albums(&self) -> Vec<Group> {
        self.groups(&format!(
            "SELECT album, min(artist), count(*), max(artwork), min(hue_a), min(hue_b) FROM tracks
             WHERE album != '' AND {} GROUP BY album ORDER BY album COLLATE NOCASE",
            self.vis()
        ))
    }

    pub fn artists(&self) -> Vec<Group> {
        self.groups(&format!(
            "SELECT artist, count(DISTINCT album) || ' albums', count(*), max(artwork), min(hue_a), min(hue_b)
             FROM tracks WHERE artist != '' AND artist != 'Unknown artist' AND {} GROUP BY artist
             ORDER BY artist COLLATE NOCASE",
            self.vis()
        ))
    }

    fn groups(&self, sql: &str) -> Vec<Group> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(sql) else {
            return Vec::new();
        };
        st.query_map([], |r| {
            Ok(Group {
                name: r.get(0)?,
                subtitle: r.get(1)?,
                count: r.get(2)?,
                artwork: r.get(3)?,
                art_hues: (r.get(4)?, r.get(5)?),
            })
        })
        .map(|it| it.flatten().collect())
        .unwrap_or_default()
    }

    /// Full-text search with prefix matching ("neo ra" finds "Neon Rain").
    pub fn search(&self, query: &str, limit: usize) -> Vec<Track> {
        let fts: Vec<String> = query
            .split_whitespace()
            .map(|w| {
                w.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            })
            .filter(|w| !w.is_empty())
            .map(|w| format!("\"{w}\"*"))
            .collect();
        if fts.is_empty() {
            return Vec::new();
        }
        let cols = TRACK_COLS
            .split(", ")
            .map(|c| format!("t.{c}"))
            .collect::<Vec<_>>()
            .join(", ");
        self.query(
            &format!(
                "SELECT {cols} FROM tracks_fts f JOIN tracks t ON t.rowid = f.rowid
                 WHERE tracks_fts MATCH ?1 AND {} ORDER BY bm25(tracks_fts, 10.0, 5.0, 3.0, 1.0) LIMIT ?2",
                self.vis().replace("clip", "t.clip")
            ),
            params![fts.join(" "), limit as i64],
        )
    }

    // --------------------------------------------------------- favourites --

    pub fn is_favourite(&self, id: &str) -> bool {
        self.conn
            .lock()
            .query_row("SELECT 1 FROM favourites WHERE track_id=?1", [id], |_| {
                Ok(())
            })
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    /// Toggles; returns the new state.
    pub fn toggle_favourite(&self, t: &Track) -> bool {
        let c = self.conn.lock();
        let removed = c
            .execute("DELETE FROM favourites WHERE track_id=?1", [&t.id])
            .unwrap_or(0);
        if removed > 0 {
            return false;
        }
        let json = serde_json::to_string(t).unwrap_or_default();
        c.execute(
            "INSERT INTO favourites(track_id, track_json) VALUES (?1, ?2)",
            params![t.id, json],
        )
        .is_ok()
    }

    pub fn favourites(&self) -> Vec<Track> {
        self.json_tracks(
            "SELECT track_json FROM favourites ORDER BY added_at DESC",
            [],
        )
    }

    pub fn favourite_ids(&self) -> Vec<String> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare("SELECT track_id FROM favourites") else {
            return Vec::new();
        };
        st.query_map([], |r| r.get(0))
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }

    fn json_tracks(&self, sql: &str, p: impl rusqlite::Params) -> Vec<Track> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(sql) else {
            return Vec::new();
        };
        st.query_map(p, |r| r.get::<_, String>(0))
            .map(|it| {
                it.flatten()
                    .filter_map(|j| serde_json::from_str(&j).ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    // ---------------------------------------------------------- playlists --

    pub fn playlists(&self) -> Vec<Playlist> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(
            "SELECT p.id, p.name, (SELECT count(*) FROM playlist_items i WHERE i.playlist_id=p.id)
             FROM playlists p ORDER BY p.created_at DESC",
        ) else {
            return Vec::new();
        };
        st.query_map([], |r| {
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                count: r.get(2)?,
            })
        })
        .map(|it| it.flatten().collect())
        .unwrap_or_default()
    }

    pub fn create_playlist(&self, name: &str) -> i64 {
        let c = self.conn.lock();
        let _ = c.execute("INSERT INTO playlists(name) VALUES (?1)", [name.trim()]);
        c.last_insert_rowid()
    }

    pub fn rename_playlist(&self, id: i64, name: &str) {
        let _ = self.conn.lock().execute(
            "UPDATE playlists SET name=?2 WHERE id=?1",
            params![id, name],
        );
    }

    pub fn delete_playlist(&self, id: i64) {
        let _ = self
            .conn
            .lock()
            .execute("DELETE FROM playlists WHERE id=?1", [id]);
    }

    pub fn add_to_playlist(&self, id: i64, t: &Track) {
        let c = self.conn.lock();
        let json = serde_json::to_string(t).unwrap_or_default();
        let _ = c.execute(
            "INSERT INTO playlist_items(playlist_id, position, track_json)
             VALUES (?1, coalesce((SELECT max(position)+1 FROM playlist_items WHERE playlist_id=?1), 0), ?2)",
            params![id, json],
        );
    }

    pub fn remove_from_playlist(&self, id: i64, position: usize) {
        let c = self.conn.lock();
        let _ = c.execute(
            "DELETE FROM playlist_items WHERE rowid = (SELECT rowid FROM playlist_items
             WHERE playlist_id=?1 ORDER BY position LIMIT 1 OFFSET ?2)",
            params![id, position as i64],
        );
    }

    pub fn playlist_tracks(&self, id: i64) -> Vec<Track> {
        self.json_tracks(
            "SELECT track_json FROM playlist_items WHERE playlist_id=?1 ORDER BY position",
            [id],
        )
    }

    // ------------------------------------------------------------ history --

    pub fn record_play(&self, t: &Track) {
        let json = serde_json::to_string(t).unwrap_or_default();
        let _ = self.conn.lock().execute(
            "INSERT INTO plays(track_id, track_json) VALUES (?1, ?2)",
            params![t.id, json],
        );
    }

    /// Records a taste signal (play, skip, like...) for the recommendation engine.
    pub fn record_event(&self, t: &Track, kind: &str, weight: f32) {
        let _ = self.conn.lock().execute(
            "INSERT INTO events(track_id, artist, genre, kind, weight) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                t.id,
                t.artist,
                t.genre.clone().unwrap_or_default(),
                kind,
                weight
            ],
        );
    }

    /// Taste signals from the last `days` days: (track_id, artist, genre, kind, weight, age in days).
    pub fn events(&self, days: u32) -> Vec<(String, String, String, String, f32, f32)> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(
            "SELECT track_id, artist, genre, kind, weight,
                    (strftime('%s','now') - at) / 86400.0 FROM events
             WHERE at > strftime('%s','now') - ?1 * 86400",
        ) else {
            return Vec::new();
        };
        st.query_map([days], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })
        .map(|it| it.flatten().collect())
        .unwrap_or_default()
    }

    /// Tracks the user played a lot but not for a month.
    pub fn rediscover(&self, limit: usize) -> Vec<Track> {
        self.json_tracks(
            "SELECT max(track_json) FROM plays GROUP BY track_id
             HAVING count(*) >= 3 AND max(played_at) < strftime('%s','now') - 2592000
             ORDER BY count(*) DESC LIMIT ?1",
            [limit as i64],
        )
    }

    /// Listening totals since `since` (unix seconds): (plays, distinct tracks, top artists with counts).
    pub fn listening_stats(&self, since: i64) -> (u32, u32, Vec<(String, u32)>) {
        let c = self.conn.lock();
        let plays = c
            .query_row(
                "SELECT count(*), count(DISTINCT track_id) FROM plays WHERE played_at >= ?1",
                [since],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or((0, 0));
        let artists = c
            .prepare(
                "SELECT json_extract(track_json, '$.artist') a, count(*) n FROM plays
                 WHERE played_at >= ?1 GROUP BY a ORDER BY n DESC LIMIT 5",
            )
            .and_then(|mut st| {
                st.query_map([since], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map(|it| it.flatten().collect())
            })
            .unwrap_or_default();
        (plays.0, plays.1, artists)
    }

    /// Days in a row with music, counting back from today (or yesterday, so
    /// the streak isn't lost before today's first song).
    pub fn streak(&self) -> u32 {
        let c = self.conn.lock();
        let days: Vec<i64> = c
            .prepare(
                "SELECT DISTINCT CAST(julianday(date('now','localtime'))
                    - julianday(date(played_at,'unixepoch','localtime')) AS INTEGER) d
                 FROM plays ORDER BY d LIMIT 1000",
            )
            .and_then(|mut st| Ok(st.query_map([], |r| r.get(0))?.flatten().collect()))
            .unwrap_or_default();
        let from = days.first().copied().filter(|d| *d <= 1).unwrap_or(-1);
        (from..).zip(days).take_while(|(want, d)| want == d).count() as u32
    }

    /// Plays per hour of the day (local time) since `since`.
    pub fn plays_by_hour(&self, since: i64) -> [u32; 24] {
        let mut out = [0; 24];
        let c = self.conn.lock();
        let rows: Vec<(usize, u32)> = c
            .prepare(
                "SELECT CAST(strftime('%H', played_at, 'unixepoch', 'localtime') AS INTEGER), count(*)
                 FROM plays WHERE played_at >= ?1 GROUP BY 1",
            )
            .and_then(|mut st| {
                Ok(st
                    .query_map([since], |r| Ok((r.get::<_, i64>(0)? as usize, r.get(1)?)))?
                    .flatten()
                    .collect())
            })
            .unwrap_or_default();
        for (h, n) in rows {
            if h < 24 {
                out[h] = n;
            }
        }
        out
    }

    /// Total minutes listened since `since`, from completed-play events.
    pub fn minutes_listened(&self, since: i64) -> u32 {
        self.conn
            .lock()
            .query_row(
                "SELECT coalesce(sum(weight), 0) FROM events WHERE kind='listen' AND at >= ?1",
                [since],
                |r| r.get::<_, f64>(0),
            )
            .map(|m| m as u32)
            .unwrap_or(0)
    }

    /// Most recently played distinct tracks.
    pub fn recently_played(&self, limit: usize) -> Vec<Track> {
        self.json_tracks(
            "SELECT track_json FROM plays WHERE rowid IN
               (SELECT max(rowid) FROM plays GROUP BY track_id)
             ORDER BY played_at DESC, rowid DESC LIMIT ?1",
            [limit as i64],
        )
    }

    /// Most played tracks in the last 30 days.
    pub fn most_played(&self, limit: usize) -> Vec<Track> {
        self.json_tracks(
            "SELECT max(track_json) FROM plays WHERE played_at > strftime('%s','now') - 2592000
             GROUP BY track_id ORDER BY count(*) DESC LIMIT ?1",
            [limit as i64],
        )
    }

    pub fn remember_search(&self, q: &str) {
        let q = q.trim();
        if q.len() < 2 {
            return;
        }
        let _ = self.conn.lock().execute(
            "INSERT INTO searches(query, at) VALUES (?1, strftime('%s','now'))
             ON CONFLICT(query) DO UPDATE SET at=excluded.at",
            [q],
        );
    }

    pub fn recent_searches(&self, limit: usize) -> Vec<String> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare("SELECT query FROM searches ORDER BY at DESC LIMIT ?1") else {
            return Vec::new();
        };
        st.query_map([limit as i64], |r| r.get(0))
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }

    pub fn clear_searches(&self) {
        let _ = self.conn.lock().execute("DELETE FROM searches", []);
    }

    // ----------------------------------------------------------- settings --

    pub fn setting(&self, key: &str) -> Option<String> {
        self.conn
            .lock()
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) {
        let _ = self.conn.lock().execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str, title: &str, artist: &str, album: &str) -> Track {
        let mut t = Track::new(id, title, format!("/music/{id}.mp3"));
        t.artist = artist.into();
        t.album = album.into();
        t
    }

    #[test]
    fn search_uses_prefixes_and_ranks_titles() {
        let lib = Library::open_in_memory().unwrap();
        lib.upsert(&t("a", "Neon Rain", "Kaia Vos", "Afterglow"), 0, 0)
            .unwrap();
        lib.upsert(&t("b", "Cold Light", "Neon Kids", "Polar"), 0, 0)
            .unwrap();
        lib.upsert(&t("c", "Café Noir", "Mira", "Polar"), 0, 0)
            .unwrap();
        let r = lib.search("neo ra", 10);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "a");
        let r = lib.search("neon", 10);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].id, "a", "title matches rank above artist matches");
        assert_eq!(lib.search("cafe", 10)[0].id, "c", "diacritics are folded");
        assert!(lib.search("\"*)", 10).is_empty());
    }

    #[test]
    fn updates_keep_the_index_in_sync() {
        let lib = Library::open_in_memory().unwrap();
        lib.upsert(&t("a", "Old Name", "x", "y"), 1, 1).unwrap();
        lib.upsert(&t("a", "New Name", "x", "y"), 2, 2).unwrap();
        assert!(lib.search("old", 5).is_empty());
        assert_eq!(lib.search("new", 5).len(), 1);
        assert_eq!(lib.file_stamp("/music/a.mp3"), Some((2, 2)));
        lib.remove("a").unwrap();
        assert!(lib.search("new", 5).is_empty());
    }

    #[test]
    fn favourites_playlists_history_settings() {
        let lib = Library::open_in_memory().unwrap();
        let a = t("a", "A", "x", "y");
        assert!(lib.toggle_favourite(&a));
        assert!(lib.is_favourite("a"));
        assert_eq!(lib.favourites().len(), 1);
        assert!(!lib.toggle_favourite(&a));
        let p = lib.create_playlist("Road trip");
        lib.add_to_playlist(p, &a);
        lib.add_to_playlist(p, &t("b", "B", "x", "y"));
        assert_eq!(lib.playlists()[0].count, 2);
        lib.remove_from_playlist(p, 0);
        assert_eq!(lib.playlist_tracks(p)[0].id, "b");
        lib.record_play(&a);
        lib.record_play(&a);
        assert_eq!(lib.recently_played(10).len(), 1);
        lib.set_setting("k", "v");
        assert_eq!(lib.setting("k").as_deref(), Some("v"));
        lib.remember_search("lofi");
        assert_eq!(lib.recent_searches(5), vec!["lofi".to_string()]);
    }

    #[test]
    fn groups_albums_and_artists() {
        let lib = Library::open_in_memory().unwrap();
        lib.upsert(&t("a", "A", "Kaia", "One"), 0, 0).unwrap();
        lib.upsert(&t("b", "B", "Kaia", "Two"), 0, 0).unwrap();
        assert_eq!(lib.albums().len(), 2);
        assert_eq!(lib.artists()[0].count, 2);
        assert_eq!(lib.artist_tracks("Kaia").len(), 2);
    }

    fn sound(bpm: f32, energy: f32) -> Analysis {
        Analysis {
            bpm,
            energy,
            peak: 0.9,
            loudness: -12.0,
            start_ms: 100,
            end_ms: 9_000,
            wave: vec![1, 2, 3],
        }
    }

    #[test]
    fn analysis_round_trips_and_feeds_smart_lists() {
        let lib = Library::open_in_memory().unwrap();
        for i in 0..8 {
            let id = format!("local:{i}");
            lib.upsert(&t(&id, &format!("S{i}"), "A", "B"), 1, 1)
                .unwrap();
        }
        assert_eq!(lib.needing_analysis(50).len(), 8);
        for i in 0..7 {
            let a = sound(60.0 + i as f32 * 17.0, i as f32 / 7.0);
            lib.set_analysis(&format!("local:{i}"), Some(&a));
        }
        lib.set_analysis("local:7", None);
        assert!(lib.needing_analysis(50).is_empty());
        assert_eq!(lib.analysis("local:2"), Some(sound(94.0, 2.0 / 7.0)));
        assert_eq!(lib.analysis("local:7"), None);
        assert_eq!(lib.sound_points().len(), 7);
        let first = |s| lib.smart(s).first().map(|t| t.id.clone());
        assert_eq!(first(Smart::Calm).as_deref(), Some("local:0"));
        assert_eq!(first(Smart::Intense).as_deref(), Some("local:6"));
        assert_eq!(first(Smart::Running).as_deref(), Some("local:6"));
        assert_eq!(lib.smart(Smart::Unplayed).len(), 8);
        let one = lib.get("local:3").unwrap();
        lib.record_play(&one);
        lib.record_play(&one);
        assert_eq!(first(Smart::OnRepeat).as_deref(), Some("local:3"));
        assert_eq!(lib.smart(Smart::Unplayed).len(), 7);
        assert!(lib.smart(Smart::Forgotten).is_empty());
        assert_eq!(lib.streak(), 1);
        assert_eq!(lib.plays_by_hour(0).iter().sum::<u32>(), 2);
    }

    #[test]
    fn a_streak_needs_days_in_a_row() {
        let lib = Library::open_in_memory().unwrap();
        assert_eq!(lib.streak(), 0);
        for days in [1, 2, 3, 5] {
            lib.conn
                .lock()
                .execute(
                    "INSERT INTO plays VALUES ('x', '{}', strftime('%s','now') - ?1 * 86400)",
                    [days],
                )
                .unwrap();
        }
        assert_eq!(lib.streak(), 3);
    }

    #[test]
    fn moments_toggle_when_close_together() {
        let lib = Library::open_in_memory().unwrap();
        assert!(lib.toggle_moment("a", 40_000));
        assert!(lib.toggle_moment("a", 10_000));
        assert_eq!(lib.moments("a"), [10_000, 40_000]);
        assert!(!lib.toggle_moment("a", 40_900));
        assert_eq!(lib.moments("a"), [10_000]);
        assert!(lib.moments("b").is_empty());
    }

    #[test]
    fn an_older_library_loses_download_times_in_names() {
        let dir = std::env::temp_dir().join(format!("tm-v3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("library.db");
        {
            let lib = Library::open(&file).unwrap();
            for (id, title) in [
                ("local:a", "Raatan Lambiyan 1798037666914"),
                ("local:b", "1999"),
            ] {
                lib.upsert(&Track::new(id, title, format!("/m/{id}.mp3")), 5, 5)
                    .unwrap();
            }
            lib.conn
                .lock()
                .pragma_update(None, "user_version", 2)
                .unwrap();
        }
        let lib = Library::open(&file).unwrap();
        assert_eq!(lib.get("local:a").unwrap().title, "Raatan Lambiyan");
        assert_eq!(lib.get("local:b").unwrap().title, "1999");
        assert_eq!(
            lib.file_stamp("/m/local:a.mp3"),
            Some((5, 5)),
            "files are not re-read"
        );
        drop(lib);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
