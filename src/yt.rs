//! Servizio YouTube Music (rustypipe): ricerca, album, artisti, playlist,
//! esplora, radio, testi e risoluzione degli stream audio.

use crate::i18n::t as tr;
use crate::model::{Card, CardKind, Track};
use anyhow::{Result, anyhow};
use rustypipe::client::{RustyPipe, RustyPipeQuery};
use rustypipe::model::{AlbumItem, AlbumType, ArtistItem, AudioCodec, MusicPlaylistItem, Thumbnail, TrackItem, TrackType};
use rustypipe::param::{Country, Language};
use std::path::Path;

pub struct Yt {
    rp: RustyPipe,
    country: Country,
    pub inner: Inner,
}

#[derive(Clone)]
pub struct StreamInfo {
    pub url: String,
    pub size: u64,
    pub duration: u32,
    /// Sessione (visitorData) con cui è stato ottenuto il link; vuota = altro client.
    pub session: String,
}

pub struct AlbumPage {
    pub title: String,
    pub subtitle: String,
    pub thumb: String,
    pub tracks: Vec<Track>,
    pub artist_id: Option<String>,
}

pub struct ArtistPage {
    pub name: String,
    pub subtitle: String,
    pub thumb: String,
    pub tracks: Vec<Track>,
    pub albums: Vec<Card>,
    pub singles: Vec<Card>,
    pub playlists: Vec<Card>,
    pub similar: Vec<Card>,
}

pub struct PlaylistPage {
    pub title: String,
    pub subtitle: String,
    pub thumb: String,
    pub tracks: Vec<Track>,
}

pub struct GenreSection {
    pub title: String,
    pub cards: Vec<Card>,
}

pub struct Explore {
    pub new_albums: Vec<Card>,
    pub top_tracks: Vec<Track>,
    pub trending: Vec<Track>,
    pub chart_playlists: Vec<Card>,
    pub moods: Vec<Card>,
    pub genres: Vec<Card>,
}

/// Sceglie la miniatura più adatta e, se è di Google (lh3/yt3), la richiede alla dimensione giusta.
pub fn best_thumb(thumbs: &[Thumbnail], size: u32) -> String {
    let t = thumbs
        .iter()
        .filter(|t| t.width >= size)
        .min_by_key(|t| t.width)
        .or_else(|| thumbs.iter().max_by_key(|t| t.width));
    let Some(t) = t else { return String::new() };
    resize_google(&t.url, size)
}

pub fn resize_google(url: &str, size: u32) -> String {
    if url.contains("googleusercontent.com") || url.contains("ggpht.com") {
        if let Some(i) = url.rfind("=w").or_else(|| url.rfind("=s")) {
            return format!("{}=w{size}-h{size}-l90-rj", &url[..i]);
        }
    }
    url.to_string()
}

fn join_artists(a: &[rustypipe::model::ArtistId]) -> String {
    a.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ")
}

pub fn track_from(t: TrackItem) -> Track {
    let artist_id = t.artist_id.clone().or_else(|| t.artists.iter().find_map(|a| a.id.clone()));
    Track {
        artists: join_artists(&t.artists),
        thumb: best_thumb(&t.cover, 226),
        album: t.album.as_ref().map(|a| a.name.clone()),
        album_id: t.album.map(|a| a.id),
        is_video: matches!(t.track_type, TrackType::Video),
        duration: t.duration.unwrap_or(0),
        title: t.name,
        id: t.id,
        artist_id,
        year: 0,
    }
}

fn album_type_it(t: &AlbumType) -> &'static str {
    match t {
        AlbumType::Album => "Album",
        AlbumType::Ep => "EP",
        AlbumType::Single => tr("Single", "Singolo"),
        AlbumType::Audiobook => tr("Audiobook", "Audiolibro"),
        AlbumType::Show => "Podcast",
        _ => "Album",
    }
}

pub fn card_album(a: AlbumItem) -> Card {
    let mut sub = vec![album_type_it(&a.album_type).to_string()];
    let ar = join_artists(&a.artists);
    if !ar.is_empty() {
        sub.push(ar);
    }
    if let Some(y) = a.year {
        sub.push(y.to_string());
    }
    Card { kind: CardKind::Album, thumb: best_thumb(&a.cover, 300), id: a.id, title: a.name, subtitle: sub.join(" · "), color: 0 }
}

pub fn card_artist(a: ArtistItem) -> Card {
    let subtitle = match a.subscriber_count {
        Some(n) => tf!("Artist · {}", "Artista · {}", fmt_count(n)),
        None => tr("Artist", "Artista").into(),
    };
    Card { kind: CardKind::Artist, thumb: best_thumb(&a.avatar, 300), id: a.id, title: a.name, subtitle, color: 0 }
}

pub fn card_playlist(p: MusicPlaylistItem) -> Card {
    let mut sub = vec!["Playlist".to_string()];
    if let Some(c) = &p.channel {
        sub.push(c.name.clone());
    }
    if let Some(n) = p.track_count {
        sub.push(tf!("{n} songs", "{n} brani"));
    }
    Card { kind: CardKind::Playlist, thumb: best_thumb(&p.thumbnail, 300), id: p.id, title: p.name, subtitle: sub.join(" · "), color: 0 }
}

pub fn fmt_count(n: u64) -> String {
    if n >= 1_000_000 {
        tf!("{:.1}M subscribers", "{:.1} Mln iscritti", n as f64 / 1e6).replace('.', if crate::i18n::it() { "," } else { "." })
    } else if n >= 1000 {
        tf!("{}K subscribers", "{} K iscritti", n / 1000)
    } else {
        tf!("{n} subscribers", "{n} iscritti")
    }
}

impl Yt {
    pub fn new(storage: &Path, italian: bool, country_code: &str) -> Result<Self> {
        let country: Country = serde_json::from_value(serde_json::json!(country_code.to_lowercase()))
            .or_else(|_| serde_json::from_value(serde_json::json!(country_code.to_uppercase())))
            .unwrap_or(if italian { Country::It } else { Country::Us });
        let rp = RustyPipe::builder()
            .storage_dir(storage)
            .lang(if italian { Language::It } else { Language::En })
            .country(country)
            .build()?;
        Ok(Self { rp, country, inner: Inner::new() })
    }

    fn q(&self) -> RustyPipeQuery {
        self.rp.query()
    }

    pub async fn suggestions(&self, q: &str) -> Vec<String> {
        match self.q().music_search_suggestion(q).await {
            Ok(s) => s.terms.into_iter().take(6).collect(),
            Err(_) => vec![],
        }
    }

    pub async fn search_tracks(&self, q: &str) -> Result<Vec<Track>> {
        let mut r = self.q().music_search_tracks(q).await?;
        let _ = r.items.extend(self.q()).await;
        Ok(r.items.items.into_iter().map(track_from).collect())
    }

    pub async fn search_videos(&self, q: &str) -> Result<Vec<Track>> {
        let mut r = self.q().music_search_videos(q).await?;
        let _ = r.items.extend(self.q()).await;
        Ok(r
            .items
            .items
            .into_iter()
            .map(|t| {
                let mut t = track_from(t);
                t.is_video = true;
                t
            })
            .collect())
    }

    pub async fn search_albums(&self, q: &str) -> Result<Vec<Card>> {
        let r = self.q().music_search_albums(q).await?;
        Ok(r.items.items.into_iter().map(card_album).collect())
    }

    pub async fn search_artists(&self, q: &str) -> Result<Vec<Card>> {
        let r = self.q().music_search_artists(q).await?;
        Ok(r.items.items.into_iter().map(card_artist).collect())
    }

    pub async fn search_playlists(&self, q: &str) -> Result<Vec<Card>> {
        let (q1, q2) = (self.q(), self.q());
        let (a, b) = tokio::join!(q1.music_search_playlists(q, false), q2.music_search_playlists(q, true));
        let mut out: Vec<Card> = Vec::new();
        for r in [a, b].into_iter().flatten() {
            for p in r.items.items {
                if !out.iter().any(|c| c.id == p.id) {
                    out.push(card_playlist(p));
                }
            }
        }
        if out.is_empty() {
            return Err(anyhow!("nessuna playlist"));
        }
        Ok(out)
    }

    pub async fn album(&self, id: &str) -> Result<AlbumPage> {
        let a = self.q().music_album(id).await?;
        let thumb = best_thumb(&a.cover, 500);
        let mut sub = vec![album_type_it(&a.album_type).to_string(), join_artists(&a.artists)];
        if let Some(y) = a.year {
            sub.push(y.to_string());
        }
        let total: u32 = a.tracks.iter().filter_map(|t| t.duration).sum();
        sub.push(tf!("{} songs · {}", "{} brani · {}", a.tracks.len(), crate::model::fmt_total(total as u64)));
        let album_name = a.name.clone();
        let album_id = a.id.clone();
        let cover_small = best_thumb(&a.cover, 226);
        let year = a.year.unwrap_or(0);
        let tracks = a
            .tracks
            .into_iter()
            .map(|t| {
                let mut tr = track_from(t);
                tr.year = year;
                if tr.thumb.is_empty() {
                    tr.thumb = cover_small.clone();
                }
                if tr.album.is_none() {
                    tr.album = Some(album_name.clone());
                    tr.album_id = Some(album_id.clone());
                }
                tr
            })
            .collect();
        Ok(AlbumPage { title: a.name, subtitle: sub.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "), thumb, tracks, artist_id: a.artist_id })
    }

    /// Anno di uscita di un album (per arricchire brani di ricerca/playlist).
    pub async fn album_year(&self, id: &str) -> Option<u16> {
        self.q().music_album(id).await.ok().and_then(|a| a.year)
    }

    pub async fn artist(&self, id: &str) -> Result<ArtistPage> {
        let a = self.q().music_artist(id, false).await?;
        let thumb = best_thumb(&a.header_image, 500);
        let subtitle = a.subscriber_count.map(fmt_count).unwrap_or_else(|| tr("Artist", "Artista").into());
        let mut albums = Vec::new();
        let mut singles = Vec::new();
        for al in a.albums {
            if matches!(al.album_type, AlbumType::Single | AlbumType::Ep) {
                singles.push(card_album(al));
            } else {
                albums.push(card_album(al));
            }
        }
        Ok(ArtistPage {
            name: a.name,
            subtitle,
            thumb,
            tracks: a.tracks.into_iter().map(track_from).collect(),
            albums,
            singles,
            playlists: a.playlists.into_iter().map(card_playlist).collect(),
            similar: a.similar_artists.into_iter().map(card_artist).collect(),
        })
    }

    pub async fn playlist(&self, id: &str) -> Result<PlaylistPage> {
        let mut p = self.q().music_playlist(id).await?;
        let _ = p.tracks.extend_limit(self.q(), 300).await;
        let thumb = best_thumb(&p.thumbnail, 500);
        let mut sub = vec!["Playlist".to_string()];
        if let Some(c) = &p.channel {
            sub.push(c.name.clone());
        }
        let n = p.track_count.unwrap_or(p.tracks.items.len() as u64);
        sub.push(tf!("{n} songs", "{n} brani"));
        Ok(PlaylistPage { title: p.name, subtitle: sub.join(" · "), thumb, tracks: p.tracks.items.into_iter().map(track_from).collect() })
    }

    /// Radio "brani simili" a partire da un brano (come l'autoplay di YouTube).
    pub async fn radio(&self, track_id: &str) -> Result<Vec<Track>> {
        let mut r = self.q().music_radio_track(track_id).await?;
        let _ = r.extend(self.q()).await;
        Ok(r.items.into_iter().map(track_from).collect())
    }

    pub async fn explore(&self) -> Explore {
        let q = self.q();
        let (na, ch, ge) = tokio::join!(q.music_new_albums(), q.music_charts(Some(self.country)), q.music_genres());
        let mut ex = Explore { new_albums: vec![], top_tracks: vec![], trending: vec![], chart_playlists: vec![], moods: vec![], genres: vec![] };
        if let Ok(na) = na {
            ex.new_albums = na.into_iter().take(20).map(card_album).collect();
        }
        if let Ok(ch) = ch {
            ex.top_tracks = ch.top_tracks.into_iter().take(20).map(track_from).collect();
            ex.trending = ch.trending_tracks.into_iter().take(20).map(track_from).collect();
            ex.chart_playlists = ch.playlists.into_iter().map(card_playlist).collect();
        }
        if let Ok(ge) = ge {
            for g in ge {
                let c = Card { kind: CardKind::Genre, id: g.id, title: g.name, subtitle: String::new(), thumb: String::new(), color: g.color };
                if g.is_mood { ex.moods.push(c) } else { ex.genres.push(c) }
            }
        }
        ex
    }

    pub async fn genre(&self, id: &str) -> Result<(String, Vec<GenreSection>)> {
        let g = self.q().music_genre(id).await?;
        let secs = g
            .sections
            .into_iter()
            .filter(|s| !s.playlists.is_empty())
            .map(|s| GenreSection { title: s.name, cards: s.playlists.into_iter().map(card_playlist).collect() })
            .collect();
        Ok((g.name, secs))
    }

    /// Testo statico di YouTube Music (fallback quando LRCLIB non ha nulla).
    pub async fn lyrics(&self, track_id: &str) -> Option<String> {
        let d = self.q().music_details(track_id).await.ok()?;
        let lid = d.lyrics_id?;
        let l = self.q().music_lyrics(lid).await.ok()?;
        Some(l.body)
    }

    /// URL dello stream audio AAC (m4a) migliore.
    /// Usa il client InnerTube visionOS (come NewPipe/Spotube): link diretti,
    /// nessuna decifratura JS, nessun PO token. Fallback: rustypipe.
    pub async fn stream(&self, track_id: &str) -> Result<StreamInfo> {
        let limited = match self.inner.stream(track_id).await {
            Ok((s, true)) => return Ok(s),
            Ok((s, false)) => Some(s),
            Err(e) => {
                log::warn!("stream visionOS fallito: {e}");
                None
            }
        };
        log::warn!("provo rustypipe");
        match self.stream_rustypipe(track_id).await {
            Ok(s) if self.inner.whole(&s).await => Ok(s),
            // meglio il primo minuto (e `fill` che continua a cercare una sessione buona) che niente
            Ok(s) => Ok(limited.unwrap_or(s)),
            Err(e) => limited.ok_or(e),
        }
    }

    async fn stream_rustypipe(&self, track_id: &str) -> Result<StreamInfo> {
        let p = self.q().player(track_id).await?;
        let s = p
            .audio_streams
            .iter()
            .filter(|s| matches!(s.codec, AudioCodec::Mp4a) && s.drm_systems.is_empty())
            .max_by_key(|s| s.bitrate)
            .ok_or_else(|| anyhow!("nessuno stream AAC disponibile"))?;
        Ok(StreamInfo { url: s.url.clone(), size: s.size, duration: p.details.duration, session: String::new() })
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.inner.http
    }
}

/// Client InnerTube minimale per gli stream (replica del flusso NewPipe v0.26.5).
pub struct Inner {
    http: reqwest::Client,
    visitor: parking_lot::Mutex<Option<Session>>,
}

/// Sessione anonima di YouTube (visitorData).
///
/// Da dicembre 2026 YouTube ne limita una parte (~1 su 3): i link funzionano solo per il primo
/// MB circa (un minuto), poi HTTP 403 su tutto il resto. Dipende dalla sessione, non dal brano:
/// con una sessione limitata OGNI canzone diventa muta dopo un po', con una nuova di solito no.
/// Quindi: si controlla che la fine del file sia leggibile, e se no si cambia sessione.
struct Session {
    id: String,
    at: std::time::Instant,
    /// Un file intero è risultato leggibile: niente controllo sui brani successivi.
    good: bool,
}

/// Quante sessioni provare prima di accontentarsi.
const SESSION_TRIES: usize = 8;

const VOS_VER: &str = "1.02";
const VOS_MODEL: &str = "RealityDevice14,1";
const VOS_OS: &str = "25.6.0.23O471";
const VOS_UA: &str = "com.google.visionos.youtube/1.02(RealityDevice14,1; U; CPU visionOS 25_6_0 like Mac OS X; IT)";
const NONCE_ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn rand_str(n: usize) -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..n)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_usize(i);
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            NONCE_ALPHA[(h.finish() % 64) as usize] as char
        })
        .collect()
}

impl Inner {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .pool_max_idle_per_host(4)
            .timeout(std::time::Duration::from_secs(25))
            .build()
            .unwrap_or_default();
        Self { http, visitor: parking_lot::Mutex::new(None) }
    }

    fn context(visitor: Option<&str>) -> serde_json::Value {
        let mut c = serde_json::json!({
            "clientName": "VISIONOS", "clientVersion": VOS_VER, "clientScreen": "WATCH", "platform": "MOBILE",
            "deviceMake": "Apple", "deviceModel": VOS_MODEL, "osName": "visionOS", "osVersion": VOS_OS,
            "hl": "it", "gl": "IT", "utcOffsetMinutes": 0
        });
        if let Some(v) = visitor {
            c["visitorData"] = serde_json::json!(v);
        }
        serde_json::json!({"client": c, "request": {"internalExperimentFlags": [], "useSsl": true}, "user": {"lockedSafetyMode": false}})
    }

    /// Scarta la sessione `id` (se nel frattempo non è già stata cambiata).
    fn drop_session(&self, id: &str) {
        let mut g = self.visitor.lock();
        if g.as_ref().is_some_and(|s| s.id == id) {
            *g = None;
        }
    }

    fn session_good(&self, id: &str) -> bool {
        self.visitor.lock().as_ref().is_some_and(|s| s.id == id && s.good)
    }

    /// Il link dà anche la FINE del file? Falso solo se YouTube la rifiuta (403): un errore di
    /// rete non dice nulla sulla sessione.
    async fn whole(&self, s: &StreamInfo) -> bool {
        let last = s.size.saturating_sub(1);
        let r = self
            .http
            .get(&s.url)
            .header("User-Agent", VOS_UA)
            .header("Range", format!("bytes={last}-{last}"))
            .timeout(std::time::Duration::from_secs(8))
            .send()
            .await;
        !matches!(r, Ok(r) if r.status() == reqwest::StatusCode::FORBIDDEN)
    }

    async fn visitor_data(&self) -> Result<String> {
        if let Some(s) = self.visitor.lock().as_ref() {
            if s.at.elapsed() < std::time::Duration::from_secs(3600 * 6) {
                return Ok(s.id.clone());
            }
        }
        let v: serde_json::Value = self
            .http
            .post("https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false")
            .header("User-Agent", VOS_UA)
            .header("X-Goog-Api-Format-Version", "2")
            .json(&serde_json::json!({"context": Self::context(None)}))
            .send()
            .await?
            .json()
            .await?;
        let vd = v["responseContext"]["visitorData"].as_str().unwrap_or("").to_string();
        if vd.is_empty() {
            return Err(anyhow!("visitorData non disponibile"));
        }
        *self.visitor.lock() = Some(Session { id: vd.clone(), at: std::time::Instant::now(), good: false });
        Ok(vd)
    }

    /// Link dello stream, cambiando sessione finché il file è leggibile per intero.
    /// Il bool dice se lo è (falso = tutte le sessioni provate erano limitate).
    pub async fn stream(&self, id: &str) -> Result<(StreamInfo, bool)> {
        let mut limited = None;
        let mut errors = 0;
        for n in 1..=SESSION_TRIES {
            let vd = match self.visitor_data().await {
                Ok(v) => v,
                Err(e) => return limited.map(|s| (s, false)).ok_or(e),
            };
            match self.stream_with(id, &vd).await {
                Ok(s) => {
                    if self.session_good(&vd) {
                        return Ok((s, true));
                    }
                    if self.whole(&s).await {
                        if let Some(v) = self.visitor.lock().as_mut().filter(|v| v.id == vd) {
                            v.good = true;
                        }
                        return Ok((s, true));
                    }
                    log::warn!("sessione YouTube limitata ({n}/{SESSION_TRIES}): ne provo un'altra");
                    limited = Some(s);
                }
                Err(e) => {
                    // brano non disponibile o sessione scaduta: un solo altro tentativo
                    errors += 1;
                    if errors > 1 {
                        return limited.map(|s| (s, false)).ok_or(e);
                    }
                    log::warn!("stream: {e}, riprovo con una sessione nuova");
                }
            }
            self.drop_session(&vd);
        }
        limited.map(|s| (s, false)).ok_or_else(|| anyhow!("nessuno stream"))
    }

    async fn stream_with(&self, id: &str, vd: &str) -> Result<StreamInfo> {
        let cpn = rand_str(16);
        let body = serde_json::json!({
            "context": Self::context(Some(vd)),
            "videoId": id, "cpn": cpn, "contentCheckOk": true, "racyCheckOk": true
        });
        let p: serde_json::Value = self
            .http
            .post(format!("https://youtubei.googleapis.com/youtubei/v1/player?prettyPrint=false&t={}&id={id}", rand_str(12)))
            .header("User-Agent", VOS_UA)
            .header("X-Goog-Api-Format-Version", "2")
            .json(&body)
            .send()
            .await?
            .json()
            .await?;
        let status = p["playabilityStatus"]["status"].as_str().unwrap_or("");
        if status != "OK" {
            let reason = p["playabilityStatus"]["reason"].as_str().unwrap_or("brano non disponibile");
            return Err(anyhow!("{reason}"));
        }
        let duration: u32 = p["videoDetails"]["lengthSeconds"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
        let fmts = p["streamingData"]["adaptiveFormats"].as_array().cloned().unwrap_or_default();
        let best = fmts
            .iter()
            .filter(|f| f["mimeType"].as_str().map(|m| m.starts_with("audio/mp4")).unwrap_or(false))
            .filter(|f| f["url"].as_str().is_some())
            .max_by_key(|f| f["bitrate"].as_u64().unwrap_or(0))
            .ok_or_else(|| anyhow!("nessuno stream audio AAC"))?;
        let url = format!("{}&cpn={cpn}", best["url"].as_str().unwrap_or(""));
        let size: u64 = best["contentLength"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
        if size == 0 {
            return Err(anyhow!("dimensione stream sconosciuta"));
        }
        Ok(StreamInfo { url, size, duration, session: vd.to_string() })
    }

    /// Scarica lo stream in `buf` a blocchi (Range), primo blocco piccolo per partire subito.
    /// Se YouTube smette di dare dati (403: sessione limitata, link scaduto, rete cambiata da
    /// Wi-Fi a mobile) chiede un link nuovo e prosegue dallo stesso byte: chi ascolta non se ne
    /// accorge, c'è già musica scaricata in attesa.
    pub async fn fill(&self, id: &str, info: &StreamInfo, buf: std::sync::Arc<crate::audio::stream::StreamBuf>) {
        let size = buf.total();
        let mut url = info.url.clone();
        let mut session = info.session.clone();
        let mut pos = 0u64;
        let mut chunk = 384 * 1024u64;
        let mut retries = 0u64;
        // In auto / in giro la rete mobile sparisce anche per decine di secondi: si riprova
        // finché arrivano dati e si rinuncia (= brano saltato) solo dopo un lungo blocco totale.
        let mut last_progress = std::time::Instant::now();
        while pos < size {
            if buf.is_cancelled() {
                return;
            }
            let end = (pos + chunk - 1).min(size - 1);
            let res = self
                .http
                .get(&url)
                .header("User-Agent", VOS_UA)
                .header("Range", format!("bytes={pos}-{end}"))
                .send()
                .await;
            let mut refused = false;
            let ok = match res {
                // 200 a metà file = intervallo ignorato: sarebbero i byte sbagliati
                Ok(r) if r.status() == reqwest::StatusCode::PARTIAL_CONTENT || (pos == 0 && r.status().is_success()) => {
                    use futures_util::StreamExt;
                    let mut s = r.bytes_stream();
                    let mut got = 0u64;
                    let mut fine = true;
                    while let Some(part) = s.next().await {
                        if buf.is_cancelled() {
                            return;
                        }
                        match part {
                            Ok(b) => {
                                got += b.len() as u64;
                                buf.push(&b);
                            }
                            Err(_) => {
                                fine = false;
                                break;
                            }
                        }
                    }
                    pos += got;
                    if got > 0 {
                        last_progress = std::time::Instant::now();
                    }
                    fine && got > 0
                }
                Ok(r) => {
                    log::warn!("download stream: HTTP {} a {pos}/{size}", r.status());
                    refused = r.status().is_client_error();
                    false
                }
                Err(e) => {
                    log::warn!("download stream: {e}");
                    false
                }
            };
            if ok {
                retries = 0;
                chunk = (chunk * 2).min(4 * 1024 * 1024);
            } else {
                retries += 1;
                if last_progress.elapsed() > crate::audio::stream::STALL_TIMEOUT {
                    buf.fail("download interrotto".into());
                    return;
                }
                // più piccolo dopo un errore: su rete lenta un blocco da 4 MB può non finire mai
                chunk = 384 * 1024;
                if refused {
                    self.drop_session(&session);
                    match self.stream(id).await {
                        // stesso file (stessa dimensione) → si continua da `pos`
                        Ok((s, _)) if s.size == size => {
                            log::info!("download stream: link nuovo, riprendo da {pos}");
                            url = s.url;
                            session = s.session;
                            if retries <= 2 {
                                continue;
                            }
                        }
                        Ok((s, _)) => log::warn!("download stream: file diverso ({} invece di {size})", s.size),
                        Err(e) => log::warn!("download stream: link nuovo non ottenuto: {e}"),
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis((400 * retries).min(3000))).await;
            }
        }
        buf.finish();
    }
}
