//! Libreria locale: preferiti, playlist, cronologia, impostazioni, download, cache testi.
//! Tutto in un unico file SQLite nella cartella dati dell'app.

use anyhow::Result;
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

use crate::model::Track;

pub struct Db {
    conn: Mutex<Connection>,
}

#[derive(Clone, Debug)]
pub struct PlaylistInfo {
    pub id: i64,
    pub name: String,
    pub count: i64,
    /// Fino a 4 copertine per il mosaico.
    pub covers: Vec<String>,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA cache_size=-512;
             CREATE TABLE IF NOT EXISTS tracks(
                id TEXT PRIMARY KEY, title TEXT NOT NULL, artists TEXT NOT NULL,
                artist_id TEXT, album TEXT, album_id TEXT, duration INTEGER NOT NULL DEFAULT 0,
                thumb TEXT NOT NULL DEFAULT '', is_video INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS likes(track_id TEXT PRIMARY KEY, at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS playlists(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, created INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS playlist_tracks(playlist_id INTEGER NOT NULL, pos INTEGER NOT NULL, track_id TEXT NOT NULL,
                PRIMARY KEY(playlist_id, track_id));
             CREATE TABLE IF NOT EXISTS history(track_id TEXT PRIMARY KEY, at INTEGER NOT NULL, plays INTEGER NOT NULL DEFAULT 1);
             CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS downloads(track_id TEXT PRIMARY KEY, path TEXT NOT NULL, size INTEGER NOT NULL, at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS lyrics(track_id TEXT PRIMARY KEY, synced INTEGER NOT NULL, body TEXT NOT NULL, source TEXT NOT NULL, at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS searches(query TEXT PRIMARY KEY, at INTEGER NOT NULL);",
        )?;
        // migrazione: anno di uscita (errore ignorato se la colonna esiste già)
        let _ = conn.execute("ALTER TABLE tracks ADD COLUMN year INTEGER NOT NULL DEFAULT 0", []);
        Ok(Self { conn: Mutex::new(conn) })
    }

    // ---------- brani ----------

    pub fn upsert_track(&self, t: &Track) -> Result<()> {
        self.conn.lock().execute(
            "INSERT INTO tracks(id,title,artists,artist_id,album,album_id,duration,thumb,is_video,year)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(id) DO UPDATE SET title=?2, artists=?3,
               artist_id=COALESCE(?4, artist_id), album=COALESCE(?5, album), album_id=COALESCE(?6, album_id),
               duration=CASE WHEN ?7>0 THEN ?7 ELSE duration END,
               thumb=CASE WHEN ?8<>'' THEN ?8 ELSE thumb END, is_video=?9,
               year=CASE WHEN ?10>0 THEN ?10 ELSE year END",
            params![t.id, t.title, t.artists, t.artist_id, t.album, t.album_id, t.duration, t.thumb, t.is_video as i32, t.year as i64],
        )?;
        Ok(())
    }

    pub fn set_album_year(&self, album_id: &str, year: u16) {
        let _ = self
            .conn
            .lock()
            .execute("UPDATE tracks SET year=?2 WHERE album_id=?1 AND year=0", params![album_id, year as i64]);
    }

    fn row_to_track(r: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
        Ok(Track {
            id: r.get(0)?,
            title: r.get(1)?,
            artists: r.get(2)?,
            artist_id: r.get(3)?,
            album: r.get(4)?,
            album_id: r.get(5)?,
            duration: r.get::<_, i64>(6)? as u32,
            thumb: r.get(7)?,
            is_video: r.get::<_, i64>(8)? != 0,
            year: r.get::<_, i64>(9).unwrap_or(0) as u16,
        })
    }

    const TRACK_COLS: &'static str = "t.id,t.title,t.artists,t.artist_id,t.album,t.album_id,t.duration,t.thumb,t.is_video,t.year";

    // ---------- preferiti ----------

    pub fn is_liked(&self, id: &str) -> bool {
        self.conn
            .lock()
            .query_row("SELECT 1 FROM likes WHERE track_id=?1", [id], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn set_liked(&self, t: &Track, liked: bool) -> Result<()> {
        if liked {
            self.upsert_track(t)?;
            self.conn.lock().execute("INSERT OR REPLACE INTO likes(track_id,at) VALUES(?1,?2)", params![t.id, now()])?;
        } else {
            self.conn.lock().execute("DELETE FROM likes WHERE track_id=?1", [&t.id])?;
        }
        Ok(())
    }

    pub fn liked_tracks(&self) -> Result<Vec<Track>> {
        let c = self.conn.lock();
        let mut st = c.prepare(&format!(
            "SELECT {} FROM likes l JOIN tracks t ON t.id=l.track_id ORDER BY l.at DESC",
            Self::TRACK_COLS
        ))?;
        let v = st.query_map([], Self::row_to_track)?.filter_map(|r| r.ok()).collect();
        Ok(v)
    }

    pub fn liked_count(&self) -> i64 {
        self.conn.lock().query_row("SELECT COUNT(*) FROM likes", [], |r| r.get(0)).unwrap_or(0)
    }

    pub fn liked_ids(&self) -> std::collections::HashSet<String> {
        let c = self.conn.lock();
        let mut st = match c.prepare("SELECT track_id FROM likes") {
            Ok(s) => s,
            Err(_) => return Default::default(),
        };
        st.query_map([], |r| r.get::<_, String>(0))
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    }

    // ---------- playlist ----------

    pub fn create_playlist(&self, name: &str) -> Result<i64> {
        let c = self.conn.lock();
        c.execute("INSERT INTO playlists(name,created) VALUES(?1,?2)", params![name, now()])?;
        Ok(c.last_insert_rowid())
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        self.conn.lock().execute("UPDATE playlists SET name=?2 WHERE id=?1", params![id, name])?;
        Ok(())
    }

    pub fn delete_playlist(&self, id: i64) -> Result<()> {
        let c = self.conn.lock();
        c.execute("DELETE FROM playlist_tracks WHERE playlist_id=?1", [id])?;
        c.execute("DELETE FROM playlists WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn playlists(&self) -> Result<Vec<PlaylistInfo>> {
        let c = self.conn.lock();
        let mut st = c.prepare(
            "SELECT p.id, p.name, (SELECT COUNT(*) FROM playlist_tracks pt WHERE pt.playlist_id=p.id)
             FROM playlists p ORDER BY p.created DESC",
        )?;
        let mut out: Vec<PlaylistInfo> = st
            .query_map([], |r| Ok(PlaylistInfo { id: r.get(0)?, name: r.get(1)?, count: r.get(2)?, covers: vec![] }))?
            .filter_map(|r| r.ok())
            .collect();
        let mut cov = c.prepare(
            "SELECT t.thumb FROM playlist_tracks pt JOIN tracks t ON t.id=pt.track_id
             WHERE pt.playlist_id=?1 AND t.thumb<>'' ORDER BY pt.pos LIMIT 4",
        )?;
        for p in &mut out {
            p.covers = cov.query_map([p.id], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()).collect();
        }
        Ok(out)
    }

    pub fn playlist_name(&self, id: i64) -> Option<String> {
        self.conn.lock().query_row("SELECT name FROM playlists WHERE id=?1", [id], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn playlist_tracks(&self, id: i64) -> Result<Vec<Track>> {
        let c = self.conn.lock();
        let mut st = c.prepare(&format!(
            "SELECT {} FROM playlist_tracks pt JOIN tracks t ON t.id=pt.track_id WHERE pt.playlist_id=?1 ORDER BY pt.pos",
            Self::TRACK_COLS
        ))?;
        let v = st.query_map([id], Self::row_to_track)?.filter_map(|r| r.ok()).collect();
        Ok(v)
    }

    /// Ritorna false se il brano era già nella playlist.
    pub fn add_to_playlist(&self, id: i64, t: &Track) -> Result<bool> {
        self.upsert_track(t)?;
        let c = self.conn.lock();
        let pos: i64 = c.query_row(
            "SELECT COALESCE(MAX(pos),-1)+1 FROM playlist_tracks WHERE playlist_id=?1",
            [id],
            |r| r.get(0),
        )?;
        let n = c.execute(
            "INSERT OR IGNORE INTO playlist_tracks(playlist_id,pos,track_id) VALUES(?1,?2,?3)",
            params![id, pos, t.id],
        )?;
        Ok(n > 0)
    }

    pub fn remove_from_playlist(&self, id: i64, track_id: &str) -> Result<()> {
        self.conn
            .lock()
            .execute("DELETE FROM playlist_tracks WHERE playlist_id=?1 AND track_id=?2", params![id, track_id])?;
        Ok(())
    }

    // ---------- cronologia ----------

    pub fn add_history(&self, t: &Track) -> Result<()> {
        self.upsert_track(t)?;
        self.conn.lock().execute(
            "INSERT INTO history(track_id,at,plays) VALUES(?1,?2,1)
             ON CONFLICT(track_id) DO UPDATE SET at=?2, plays=plays+1",
            params![t.id, now()],
        )?;
        Ok(())
    }

    pub fn recent(&self, limit: usize) -> Result<Vec<Track>> {
        let c = self.conn.lock();
        let mut st = c.prepare(&format!(
            "SELECT {} FROM history h JOIN tracks t ON t.id=h.track_id ORDER BY h.at DESC LIMIT ?1",
            Self::TRACK_COLS
        ))?;
        let v = st.query_map([limit as i64], Self::row_to_track)?.filter_map(|r| r.ok()).collect();
        Ok(v)
    }

    pub fn most_played(&self, limit: usize) -> Result<Vec<Track>> {
        let c = self.conn.lock();
        let mut st = c.prepare(&format!(
            "SELECT {} FROM history h JOIN tracks t ON t.id=h.track_id WHERE h.plays>1 ORDER BY h.plays DESC, h.at DESC LIMIT ?1",
            Self::TRACK_COLS
        ))?;
        let v = st.query_map([limit as i64], Self::row_to_track)?.filter_map(|r| r.ok()).collect();
        Ok(v)
    }

    /// Brani ascoltati con il numero di ascolti (per i mix personali).
    pub fn played_with_counts(&self, limit: usize) -> Vec<(Track, i64)> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(&format!(
            "SELECT {}, h.plays FROM history h JOIN tracks t ON t.id=h.track_id ORDER BY h.plays DESC, h.at DESC LIMIT ?1",
            Self::TRACK_COLS
        )) else {
            return vec![];
        };
        st.query_map([limit as i64], |r| Ok((Self::row_to_track(r)?, r.get::<_, i64>(10)?)))
            .map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    // ---------- ricerche recenti ----------

    pub fn add_search(&self, q: &str) {
        let q = q.trim();
        if q.is_empty() {
            return;
        }
        let c = self.conn.lock();
        let _ = c.execute("INSERT OR REPLACE INTO searches(query,at) VALUES(?1,?2)", params![q, now()]);
        let _ = c.execute("DELETE FROM searches WHERE query NOT IN (SELECT query FROM searches ORDER BY at DESC LIMIT 12)", []);
    }

    pub fn recent_searches(&self) -> Vec<String> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare("SELECT query FROM searches ORDER BY at DESC LIMIT 8") else { return vec![] };
        st.query_map([], |r| r.get(0)).map(|it| it.filter_map(|r| r.ok()).collect()).unwrap_or_default()
    }

    // ---------- impostazioni ----------

    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.conn.lock().query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) {
        let _ = self
            .conn
            .lock()
            .execute("INSERT OR REPLACE INTO settings(key,value) VALUES(?1,?2)", params![key, value]);
    }

    // ---------- download ----------

    pub fn download_path(&self, id: &str) -> Option<String> {
        self.conn.lock().query_row("SELECT path FROM downloads WHERE track_id=?1", [id], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn add_download(&self, t: &Track, path: &str, size: u64) -> Result<()> {
        self.upsert_track(t)?;
        self.conn.lock().execute(
            "INSERT OR REPLACE INTO downloads(track_id,path,size,at) VALUES(?1,?2,?3,?4)",
            params![t.id, path, size as i64, now()],
        )?;
        Ok(())
    }

    pub fn remove_download(&self, id: &str) -> Option<String> {
        let p = self.download_path(id);
        let _ = self.conn.lock().execute("DELETE FROM downloads WHERE track_id=?1", [id]);
        p
    }

    pub fn downloaded_ids(&self) -> std::collections::HashSet<String> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare("SELECT track_id FROM downloads") else { return Default::default() };
        st.query_map([], |r| r.get::<_, String>(0)).map(|it| it.filter_map(|r| r.ok()).collect()).unwrap_or_default()
    }

    pub fn downloaded_tracks(&self) -> Result<Vec<Track>> {
        let c = self.conn.lock();
        let mut st = c.prepare(&format!(
            "SELECT {} FROM downloads d JOIN tracks t ON t.id=d.track_id ORDER BY d.at DESC",
            Self::TRACK_COLS
        ))?;
        let v = st.query_map([], Self::row_to_track)?.filter_map(|r| r.ok()).collect();
        Ok(v)
    }

    // ---------- testi ----------

    pub fn cached_lyrics(&self, id: &str) -> Option<(bool, String, String)> {
        self.conn
            .lock()
            .query_row("SELECT synced, body, source FROM lyrics WHERE track_id=?1", [id], |r| {
                Ok((r.get::<_, i64>(0)? != 0, r.get(1)?, r.get(2)?))
            })
            .optional()
            .ok()
            .flatten()
    }

    pub fn cache_lyrics(&self, id: &str, synced: bool, body: &str, source: &str) {
        let _ = self.conn.lock().execute(
            "INSERT OR REPLACE INTO lyrics(track_id,synced,body,source,at) VALUES(?1,?2,?3,?4,?5)",
            params![id, synced as i32, body, source, now()],
        );
    }
}
