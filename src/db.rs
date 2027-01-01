//! Libreria locale: preferiti, playlist, cronologia, impostazioni, download, cache testi.
//! Tutto in un unico file SQLite nella cartella dati dell'app.

use anyhow::Result;
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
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

pub fn track_json(t: &Track) -> Value {
    json!({
        "id": t.id, "title": t.title, "artists": t.artists, "artist_id": t.artist_id, "album": t.album,
        "album_id": t.album_id, "duration": t.duration, "thumb": t.thumb, "video": t.is_video, "year": t.year
    })
}

pub fn track_from_json(v: &Value) -> Option<Track> {
    let s = |k: &str| v[k].as_str().map(String::from);
    Some(Track {
        id: s("id").filter(|i| !i.is_empty())?,
        title: s("title")?,
        artists: s("artists").unwrap_or_default(),
        artist_id: s("artist_id"),
        album: s("album"),
        album_id: s("album_id"),
        duration: v["duration"].as_u64().unwrap_or(0) as u32,
        thumb: s("thumb").unwrap_or_default(),
        is_video: v["video"].as_bool().unwrap_or(false),
        year: v["year"].as_u64().unwrap_or(0) as u16,
    })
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

    /// Copia una playlist (stessi brani, stesso ordine) con un nuovo nome.
    pub fn duplicate_playlist(&self, id: i64, name: &str) -> Result<i64> {
        let mut c = self.conn.lock();
        let tx = c.transaction()?;
        tx.execute("INSERT INTO playlists(name,created) VALUES(?1,?2)", params![name, now()])?;
        let new = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO playlist_tracks(playlist_id,pos,track_id) SELECT ?1,pos,track_id FROM playlist_tracks WHERE playlist_id=?2",
            params![new, id],
        )?;
        tx.commit()?;
        Ok(new)
    }

    // ---------- backup ----------

    /// Playlist, preferiti e cronologia in un unico testo JSON (niente musica scaricata).
    pub fn export_backup(&self) -> Result<String> {
        let c = self.conn.lock();
        let mut playlists = Vec::new();
        let mut st = c.prepare("SELECT id,name,created FROM playlists ORDER BY created,id")?;
        let rows: Vec<(i64, String, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        let mut pt = c.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id=?1 ORDER BY pos")?;
        for (id, name, created) in rows {
            let tracks: Vec<String> = pt.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
            playlists.push(json!({"name": name, "created": created, "tracks": tracks}));
        }
        let mut st = c.prepare("SELECT track_id,at FROM likes ORDER BY at")?;
        let likes: Vec<Value> = st.query_map([], |r| Ok(json!({"id": r.get::<_, String>(0)?, "at": r.get::<_, i64>(1)?})))?.collect::<Result<_, _>>()?;
        let mut st = c.prepare("SELECT track_id,at,plays FROM history ORDER BY at")?;
        let history: Vec<Value> = st
            .query_map([], |r| Ok(json!({"id": r.get::<_, String>(0)?, "at": r.get::<_, i64>(1)?, "plays": r.get::<_, i64>(2)?})))?
            .collect::<Result<_, _>>()?;
        let mut st = c.prepare(&format!(
            "SELECT {} FROM tracks t WHERE t.id IN (SELECT track_id FROM playlist_tracks UNION SELECT track_id FROM likes UNION SELECT track_id FROM history)",
            Self::TRACK_COLS
        ))?;
        let tracks: Vec<Value> = st.query_map([], Self::row_to_track)?.filter_map(|r| r.ok()).map(|t| track_json(&t)).collect();
        Ok(serde_json::to_string(&json!({
            "app": "drewzer", "format": 1, "created": now(),
            "playlists": playlists, "likes": likes, "history": history, "tracks": tracks
        }))?)
    }

    /// Ripristina un backup SENZA cancellare nulla: le playlist con lo stesso nome ricevono i brani
    /// mancanti, le altre vengono create. Ritorna (playlist, preferiti) contenuti nel file.
    pub fn import_backup(&self, text: &str) -> Result<(usize, usize)> {
        let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
        if v["app"] != "drewzer" || !v["playlists"].is_array() {
            anyhow::bail!("non è un backup di Drewzer");
        }
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        for t in list("tracks").iter().filter_map(track_from_json) {
            self.upsert_track(&t)?;
        }
        let mut c = self.conn.lock();
        let tx = c.transaction()?;
        let playlists = list("playlists");
        for p in &playlists {
            let Some(name) = p["name"].as_str() else { continue };
            let found: Option<i64> = tx.query_row("SELECT id FROM playlists WHERE name=?1 ORDER BY id LIMIT 1", [name], |r| r.get(0)).optional()?;
            let id = match found {
                Some(id) => id,
                None => {
                    tx.execute("INSERT INTO playlists(name,created) VALUES(?1,?2)", params![name, p["created"].as_i64().unwrap_or_else(now)])?;
                    tx.last_insert_rowid()
                }
            };
            let mut pos: i64 = tx.query_row("SELECT COALESCE(MAX(pos),-1)+1 FROM playlist_tracks WHERE playlist_id=?1", [id], |r| r.get(0))?;
            for t in p["tracks"].as_array().into_iter().flatten().filter_map(|t| t.as_str()) {
                pos += tx.execute("INSERT OR IGNORE INTO playlist_tracks(playlist_id,pos,track_id) VALUES(?1,?2,?3)", params![id, pos, t])? as i64;
            }
        }
        let likes = list("likes");
        for l in &likes {
            if let Some(id) = l["id"].as_str() {
                tx.execute("INSERT OR IGNORE INTO likes(track_id,at) VALUES(?1,?2)", params![id, l["at"].as_i64().unwrap_or_else(now)])?;
            }
        }
        for h in list("history") {
            if let Some(id) = h["id"].as_str() {
                tx.execute(
                    "INSERT INTO history(track_id,at,plays) VALUES(?1,?2,?3)
                     ON CONFLICT(track_id) DO UPDATE SET at=MAX(at,?2), plays=MAX(plays,?3)",
                    params![id, h["at"].as_i64().unwrap_or(0), h["plays"].as_i64().unwrap_or(1)],
                )?;
            }
        }
        tx.commit()?;
        Ok((playlists.len(), likes.len()))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track { id: id.into(), title: format!("Titolo \"{id}\" è"), artists: "A, B".into(), album: Some("Al".into()), duration: 120, year: 2020, ..Default::default() }
    }

    fn db() -> Db {
        Db::open(Path::new(":memory:")).unwrap()
    }

    fn ids(d: &Db, pl: i64) -> Vec<String> {
        d.playlist_tracks(pl).unwrap().into_iter().map(|t| t.id).collect()
    }

    fn filled() -> (Db, i64) {
        let d = db();
        let pl = d.create_playlist("Estate").unwrap();
        for i in ["c", "a", "b", "x"] {
            d.add_to_playlist(pl, &track(i)).unwrap();
        }
        d.remove_from_playlist(pl, "a").unwrap(); // buco nelle posizioni
        d.set_liked(&track("l"), true).unwrap();
        d.add_history(&track("h")).unwrap();
        d.add_history(&track("h")).unwrap();
        (d, pl)
    }

    #[test]
    fn duplicate_is_independent() {
        let (d, pl) = filled();
        let n = d.duplicate_playlist(pl, "Estate (copia)").unwrap();
        assert_eq!(ids(&d, n), ["c", "b", "x"]);
        d.remove_from_playlist(n, "c").unwrap();
        d.add_to_playlist(n, &track("z")).unwrap();
        assert_eq!(ids(&d, n), ["b", "x", "z"]);
        assert_eq!(ids(&d, pl), ["c", "b", "x"]);
        d.delete_playlist(pl).unwrap();
        assert_eq!(ids(&d, n), ["b", "x", "z"]);
    }

    #[test]
    fn backup_roundtrip() {
        let (d, pl) = filled();
        let text = d.export_backup().unwrap();
        let e = db();
        assert_eq!(e.import_backup(&text).unwrap(), (1, 1));
        let p = e.playlists().unwrap();
        assert_eq!((p.len(), p[0].name.as_str()), (1, "Estate"));
        assert_eq!(e.playlist_tracks(p[0].id).unwrap(), d.playlist_tracks(pl).unwrap());
        assert!(e.is_liked("l"));
        assert_eq!(e.played_with_counts(9)[0].1, 2);
        // due volte: niente doppioni
        e.import_backup(&text).unwrap();
        assert_eq!(e.playlists().unwrap().len(), 1);
        assert_eq!(ids(&e, p[0].id), ["c", "b", "x"]);
    }

    #[test]
    fn restore_keeps_what_is_there() {
        let (d, _) = filled();
        let text = d.export_backup().unwrap();
        let e = db();
        let mine = e.create_playlist("Estate").unwrap();
        e.add_to_playlist(mine, &track("mia")).unwrap();
        e.add_to_playlist(mine, &track("b")).unwrap();
        e.create_playlist("Altra").unwrap();
        e.import_backup(&text).unwrap();
        assert_eq!(ids(&e, mine), ["mia", "b", "c", "x"]);
        assert_eq!(e.playlists().unwrap().len(), 2);
    }

    #[test]
    fn wrong_file_changes_nothing() {
        let (d, _) = filled();
        for t in ["", "ciao", "{}", "[]", r#"{"app":"altro","playlists":[]}"#] {
            assert!(d.import_backup(t).is_err(), "{t}");
        }
        assert_eq!(d.playlists().unwrap().len(), 1);
    }
}
