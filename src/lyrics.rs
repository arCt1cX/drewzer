//! Testi: LRCLIB (sincronizzati) → YouTube Music (statici) → nessuno.
//! Parser LRC con supporto a più timestamp per riga.

use crate::model::Track;
use serde::Deserialize;

#[derive(Clone, Debug, Default)]
pub struct LyricLine {
    /// Inizio della riga in millisecondi (0 per testi non sincronizzati).
    pub time_ms: u32,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    pub synced: bool,
    pub lines: Vec<LyricLine>,
    pub source: String,
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|l| l.text.trim().is_empty())
    }

    pub fn from_cached(synced: bool, body: &str, source: &str) -> Self {
        if synced {
            Self { synced: true, lines: parse_lrc(body), source: source.into() }
        } else {
            Self { synced: false, lines: plain_lines(body), source: source.into() }
        }
    }

    /// Indice della riga attiva per una posizione (ms).
    pub fn active_index(&self, pos_ms: u32) -> i32 {
        if !self.synced || self.lines.is_empty() {
            return -1;
        }
        // Mostra la riga con 150ms di anticipo: la voce "arriva" percettivamente prima.
        let p = pos_ms + 150;
        match self.lines.binary_search_by(|l| l.time_ms.cmp(&p)) {
            Ok(i) => i as i32,
            Err(0) => -1,
            Err(i) => (i - 1) as i32,
        }
    }
}

pub fn plain_lines(body: &str) -> Vec<LyricLine> {
    body.lines().map(|l| LyricLine { time_ms: 0, text: l.trim().to_string() }).collect()
}

pub fn parse_lrc(body: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for raw in body.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            if let Some(ms) = parse_ts(tag) {
                times.push(ms);
            }
            rest = &rest[end + 1..];
        }
        let text = rest.trim().to_string();
        for t in times {
            out.push(LyricLine { time_ms: t, text: text.clone() });
        }
    }
    out.sort_by_key(|l| l.time_ms);
    // Righe vuote iniziali/intermezzi: mostrali come "♪".
    for l in &mut out {
        if l.text.is_empty() {
            l.text = "♪".into();
        }
    }
    out
}

fn parse_ts(tag: &str) -> Option<u32> {
    // mm:ss.xx | mm:ss.xxx | mm:ss
    let (m, rest) = tag.split_once(':')?;
    let m: u32 = m.trim().parse().ok()?;
    let (s, frac) = match rest.split_once('.') {
        Some((s, f)) => (s, f),
        None => (rest, "0"),
    };
    let s: u32 = s.trim().parse().ok()?;
    let frac_ms = match frac.len() {
        1 => frac.parse::<u32>().ok()? * 100,
        2 => frac.parse::<u32>().ok()? * 10,
        _ => frac.get(..3)?.parse::<u32>().ok()?,
    };
    Some(m * 60_000 + s * 1000 + frac_ms)
}

#[derive(Deserialize)]
struct LrcLibItem {
    #[serde(rename = "trackName")]
    track_name: Option<String>,
    #[serde(rename = "artistName")]
    artist_name: Option<String>,
    duration: Option<f64>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    instrumental: Option<bool>,
}

const UA: &str = "Drewzer/0.1 (https://github.com/drewzer)";

/// Pulisce titoli tipo "Brano (feat. X) [Official Video]" per migliorare la ricerca.
pub fn clean_title(t: &str) -> String {
    let mut s = t.to_string();
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let (Some(a), Some(b)) = (s.find(open), s.find(close)) {
            if b <= a {
                break;
            }
            let inner = s[a + 1..b].to_lowercase();
            let drop = ["feat", "ft.", "official", "video", "audio", "lyric", "visualizer", "prod", "remaster", "explicit"]
                .iter()
                .any(|k| inner.contains(k));
            if drop {
                s.replace_range(a..=b, "");
            } else {
                break;
            }
        }
    }
    s.split(" - ").last().unwrap_or(&s).trim().to_string()
}

fn first_artist(a: &str) -> &str {
    a.split([',', '&']).next().unwrap_or(a).trim()
}

pub async fn fetch_lrclib(http: &reqwest::Client, t: &Track) -> Option<Lyrics> {
    let title = clean_title(&t.title);
    let artist = first_artist(&t.artists).to_string();

    // 1) match esatto con durata
    if t.duration > 0 {
        let mut req = http
            .get("https://lrclib.net/api/get")
            .header("User-Agent", UA)
            .query(&[("track_name", title.as_str()), ("artist_name", artist.as_str())])
            .query(&[("duration", t.duration)]);
        if let Some(al) = &t.album {
            req = req.query(&[("album_name", al.as_str())]);
        }
        if let Ok(r) = req.send().await {
            if r.status().is_success() {
                if let Ok(item) = r.json::<LrcLibItem>().await {
                    if let Some(l) = to_lyrics(item) {
                        return Some(l);
                    }
                }
            }
        }
    }

    // 2) ricerca libera, preferisci sincronizzati con durata vicina
    let q = format!("{artist} {title}");
    let r = http.get("https://lrclib.net/api/search").header("User-Agent", UA).query(&[("q", q.as_str())]).send().await.ok()?;
    let items: Vec<LrcLibItem> = r.json().await.ok()?;
    let dur = t.duration as f64;
    let title_l = title.to_lowercase();
    let mut best: Option<(f64, LrcLibItem)> = None;
    for it in items {
        if it.instrumental == Some(true) {
            continue;
        }
        let name_ok = it.track_name.as_deref().map(|n| {
            let n = n.to_lowercase();
            n.contains(&title_l) || title_l.contains(&n)
        });
        if name_ok == Some(false) {
            continue;
        }
        let _ = &it.artist_name;
        let dd = match (dur > 0.0, it.duration) {
            (true, Some(d)) => (d - dur).abs(),
            _ => 5.0,
        };
        if dd > 8.0 {
            continue;
        }
        let score = dd - if it.synced_lyrics.is_some() { 100.0 } else { 0.0 };
        if best.as_ref().map(|(s, _)| score < *s).unwrap_or(true) {
            best = Some((score, it));
        }
    }
    best.and_then(|(_, it)| to_lyrics(it))
}

fn to_lyrics(it: LrcLibItem) -> Option<Lyrics> {
    if let Some(s) = it.synced_lyrics.filter(|s| !s.trim().is_empty()) {
        let lines = parse_lrc(&s);
        if !lines.is_empty() {
            return Some(Lyrics { synced: true, lines, source: "LRCLIB".into() });
        }
    }
    if let Some(p) = it.plain_lyrics.filter(|s| !s.trim().is_empty()) {
        return Some(Lyrics { synced: false, lines: plain_lines(&p), source: "LRCLIB".into() });
    }
    None
}

/// Ricostruisce il testo LRC da righe (per la cache).
pub fn to_lrc(lines: &[LyricLine]) -> String {
    let mut s = String::new();
    for l in lines {
        let m = l.time_ms / 60_000;
        let sec = (l.time_ms % 60_000) / 1000;
        let cs = (l.time_ms % 1000) / 10;
        let text = if l.text == "♪" { "" } else { &l.text };
        s.push_str(&format!("[{m:02}:{sec:02}.{cs:02}]{text}\n"));
    }
    s
}
