//! Tipi di dati condivisi tra servizio YouTube Music, libreria e UI.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    /// Artisti già uniti ("A, B").
    pub artists: String,
    pub artist_id: Option<String>,
    pub album: Option<String>,
    pub album_id: Option<String>,
    /// Durata in secondi (0 = sconosciuta).
    pub duration: u32,
    pub thumb: String,
    /// true = video/upload (non brano ufficiale YTM).
    pub is_video: bool,
    /// Anno di uscita (0 = sconosciuto).
    pub year: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Album,
    Artist,
    Playlist,
    LocalPlaylist,
    Liked,
    Downloads,
    Genre,
    /// Mix personale generato dai tuoi ascolti.
    Mix,
}

impl CardKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CardKind::Album => "album",
            CardKind::Artist => "artist",
            CardKind::Playlist => "playlist",
            CardKind::LocalPlaylist => "local",
            CardKind::Liked => "liked",
            CardKind::Downloads => "downloads",
            CardKind::Genre => "genre",
            CardKind::Mix => "mix",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "album" => CardKind::Album,
            "artist" => CardKind::Artist,
            "playlist" => CardKind::Playlist,
            "local" => CardKind::LocalPlaylist,
            "liked" => CardKind::Liked,
            "downloads" => CardKind::Downloads,
            "genre" => CardKind::Genre,
            "mix" => CardKind::Mix,
            _ => return None,
        })
    }
}

/// Elemento "card" (album, artista, playlist, genere).
#[derive(Clone, Debug)]
pub struct Card {
    pub kind: CardKind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub thumb: String,
    /// Colore di sfondo (generi) 0xRRGGBB, 0 = nessuno.
    pub color: u32,
}

/// Cosa fare quando la coda/playlist finisce. Persistente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndMode {
    Restart,
    Similar,
    Stop,
}

impl EndMode {
    pub fn as_str(self) -> &'static str {
        match self {
            EndMode::Restart => "restart",
            EndMode::Similar => "similar",
            EndMode::Stop => "stop",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "restart" => EndMode::Restart,
            "stop" => EndMode::Stop,
            _ => EndMode::Similar,
        }
    }
    pub fn index(self) -> i32 {
        match self {
            EndMode::Restart => 0,
            EndMode::Similar => 1,
            EndMode::Stop => 2,
        }
    }
    pub fn from_index(i: i32) -> Self {
        match i {
            0 => EndMode::Restart,
            2 => EndMode::Stop,
            _ => EndMode::Similar,
        }
    }
}

/// Ripetizione: spenta / ripeti un brano.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    One,
}

pub fn fmt_duration(secs: u32) -> String {
    if secs == 0 {
        return String::new();
    }
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

pub fn fmt_total(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    if h > 0 { format!("{h} h {m} min") } else { format!("{m} min") }
}
