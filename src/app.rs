//! Controller: collega UI (Slint), motore audio, YouTube Music, libreria e testi.
//! Vive sul thread della UI; il lavoro di rete gira su tokio e torna qui con `ui()`.

use crate::audio::engine::{self, Engine, Event, Source};
use crate::audio::eq::PRESETS;
use crate::audio::stream::StreamBuf;
use crate::db::Db;
use crate::i18n::t as tr;
use crate::lyrics::{self, Lyrics};
use crate::model::*;
use crate::yt::{self, Yt};
use crate::{App, CardRow, LyricRow, PhoneWindow, PickRow, Shelf, TrackRow, images, sys};
#[cfg(not(target_os = "android"))]
use crate::{AppWindow, Tray};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Infrastruttura
// ---------------------------------------------------------------------------

pub struct Svc {
    pub yt: Yt,
    pub db: Db,
    pub http: reqwest::Client,
    pub img_dir: PathBuf,
    pub audio_dir: PathBuf,
    pub dl_dir: PathBuf,
    pub data_dir: PathBuf,
}

thread_local! {
    static CTL: RefCell<Option<Rc<Ctl>>> = const { RefCell::new(None) };
}

/// Esegue `f` sul thread UI con il controller.
fn ui<F: FnOnce(&Rc<Ctl>) + Send + 'static>(f: F) {
    let _ = slint::invoke_from_event_loop(move || {
        let c = CTL.with(|c| c.borrow().clone());
        if let Some(c) = c {
            f(&c);
        }
    });
}

/// Telefono: tasti della notifica / schermata di blocco / cuffie (PlaybackService.java).
#[cfg(target_os = "android")]
pub(crate) fn media_command(cmd: i32, arg: i64) {
    ui(move |c| {
        let playing = c.st.borrow().playing;
        match cmd {
            1 if !playing => c.play_pause(),
            2 if playing => c.play_pause(),
            6 => c.play_pause(),
            3 => c.next(true),
            4 => c.prev(),
            5 => c.seek_to(arg as f64 / 1000.0),
            10 => c.backup_done(arg != 0),
            11 => c.restore_backup(),
            _ => {}
        }
    });
}

fn ss(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

fn rgb(c: u32) -> slint::Color {
    slint::Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Generatore pseudo-casuale semplice (shuffle).
struct Rng(u64);
impl Rng {
    fn new() -> Self {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7);
        Rng(s | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

/// Colori principali selezionabili: (nome, accento, accento chiaro, accento scuro).
const ACCENTS: &[(&str, u32, u32, u32)] = &[
    ("Viola", 0xA26BFF, 0xC3A2FF, 0x2A1748),
    ("Blu", 0x4F8CFF, 0x9BBEFF, 0x14254A),
    ("Acqua", 0x2EC4B6, 0x8FE6DD, 0x0F3532),
    ("Verde", 0x4ADE80, 0xA7F0C2, 0x12351F),
    ("Rosa", 0xF472B6, 0xF9B8DA, 0x3F1630),
    ("Arancio", 0xFB923C, 0xFDC79A, 0x43230D),
    ("Rosso", 0xF25F5C, 0xF8A9A8, 0x3F1414),
    ("Oro", 0xF5C451, 0xFADF9E, 0x3D300F),
];

// dimensioni copertine (px fisici)
const SZ_ROW: u32 = 96;
const SZ_CARD: u32 = 320;
const SZ_BIG: u32 = 560;

#[derive(Clone)]
enum ShelfData {
    Cards(Vec<Card>),
    Tracks(String, Vec<Track>),
    Genres(Vec<Card>),
}

#[derive(Clone)]
struct ShelfDef {
    title: String,
    data: ShelfData,
}

#[derive(Clone)]
struct DetailView {
    kind: CardKind,
    id: String,
    title: String,
    subtitle: String,
    thumb: String,
    round: bool,
    tracks: Vec<Track>,
    shelves: Vec<ShelfDef>,
    loading: bool,
    error: String,
    tint: u32,
    mosaic: Vec<String>,
}

#[derive(Clone, PartialEq)]
enum Nav {
    Page(i32),
    Detail(CardKind, String),
}

struct Pending {
    key: u64,
    qpos: usize,
}

#[derive(Default)]
struct Models {
    my_playlists: Option<Rc<VecModel<CardRow>>>,
    library: Option<Rc<VecModel<CardRow>>>,
    search_tracks: Option<Rc<VecModel<TrackRow>>>,
    search_cards: Option<Rc<VecModel<CardRow>>>,
    d_tracks: Option<Rc<VecModel<TrackRow>>>,
    queue: Option<Rc<VecModel<TrackRow>>>,
    lyrics: Option<Rc<VecModel<LyricRow>>>,
    // tutti i modelli (anche annidati) per aggiornare copertine/flag
    all_tracks: Vec<Weak<VecModel<TrackRow>>>,
    all_cards: Vec<Weak<VecModel<CardRow>>>,
}

pub struct State {
    nav: Nav,
    history: Vec<Nav>,
    lists: HashMap<String, Vec<Track>>,
    reg: HashMap<String, Track>,

    query: String,
    search_tab: i32,
    search_gen: u64,
    search_cards: Vec<Card>,
    search_cache: HashMap<(String, i32), (Vec<Track>, Vec<Card>, String)>,
    search_loading: bool,
    search_msg: String,
    query_timer: Option<slint::Timer>,

    detail: Option<DetailView>,
    detail_gen: u64,
    /// testo cercato dentro la playlist aperta
    filter: String,

    home_shelves: Vec<ShelfDef>,
    explore_shelves: Vec<ShelfDef>,
    explore_loading: bool,
    explore_loaded: bool,

    // coda
    queue: Vec<Track>,
    original: Vec<Track>,
    qpos: usize,
    context: String,
    shuffle: bool,
    repeat_one: bool,
    end_mode: EndMode,
    radio_for: String,

    // riproduzione
    key_seq: u64,
    cur_key: u64,
    cur: Option<Track>,
    playing: bool,
    position: f64,
    duration: f64,
    /// ultima posizione vista avanzare, e quando (per accorgersi che mancano i dati)
    last_pos: f64,
    last_move: std::time::Instant,
    stalled: bool,
    /// ultimo salvataggio della posizione (telefono)
    pos_saved: std::time::Instant,
    pending: Option<Pending>,
    prefetch: Option<(String, Arc<StreamBuf>)>,
    /// Buffer di rete passati al motore dall'ultimo cambio brano.
    cur_buf: Vec<Arc<StreamBuf>>,
    errors_in_row: u32,
    np_color: u32,
    waveform: Vec<f32>,

    lyrics: Lyrics,
    lyrics_for: String,
    lyric_index: i32,

    liked: HashSet<String>,
    downloaded: HashSet<String>,
    dl_queue: Vec<Track>,
    dl_running: bool,

    img_cache: HashMap<String, (Image, u32, u64)>,
    years: HashMap<String, u16>,
    years_pending: HashSet<String>,
    img_pending: HashSet<String>,
    img_tick: u64,
    img_bytes: u64,

    eq_gains: [f32; 10],
    eq_preset: i32,
    eq_enabled: bool,
    volume: f32,
    /// volume da ripristinare togliendo il muto (Ctrl+Alt+M / tray)
    vol_unmute: f32,
    close_to_tray: bool,

    models: Models,
    rng: Rng,
}

pub struct Ctl {
    svc: Arc<Svc>,
    rt: tokio::runtime::Handle,
    eng: Engine,
    st: RefCell<State>,
    win: RefCell<Option<Win>>,
    /// interfaccia telefono (sempre su Android, sul PC con --phone)
    phone: bool,
    #[cfg(not(target_os = "android"))]
    tray: RefCell<Option<Tray>>,
    logo: Image,
    timer: slint::Timer,
    hidden_timer: slint::Timer,
    #[cfg(not(target_os = "android"))]
    media: RefCell<Option<crate::media::Media>>,
    #[cfg(not(target_os = "android"))]
    media_track: RefCell<String>,
}

/// La finestra: quella del PC oppure quella del telefono. Stesso `App`, layout diverso.
enum Win {
    #[cfg(not(target_os = "android"))]
    Desk(AppWindow),
    Phone(PhoneWindow),
}

impl Win {
    fn app(&self) -> App<'_> {
        match self {
            #[cfg(not(target_os = "android"))]
            Win::Desk(w) => w.global::<App>(),
            Win::Phone(w) => w.global::<App>(),
        }
    }
    fn theme(&self) -> crate::Theme<'_> {
        match self {
            #[cfg(not(target_os = "android"))]
            Win::Desk(w) => w.global::<crate::Theme>(),
            Win::Phone(w) => w.global::<crate::Theme>(),
        }
    }
    fn window(&self) -> &slint::Window {
        match self {
            #[cfg(not(target_os = "android"))]
            Win::Desk(w) => w.window(),
            Win::Phone(w) => w.window(),
        }
    }
    fn show(&self) -> Result<(), slint::PlatformError> {
        match self {
            #[cfg(not(target_os = "android"))]
            Win::Desk(w) => w.show(),
            Win::Phone(w) => w.show(),
        }
    }
    fn hide(&self) -> Result<(), slint::PlatformError> {
        match self {
            #[cfg(not(target_os = "android"))]
            Win::Desk(w) => w.hide(),
            Win::Phone(w) => w.hide(),
        }
    }
}

// ---------------------------------------------------------------------------
// Avvio
// ---------------------------------------------------------------------------

#[cfg(not(target_os = "android"))]
fn data_dir(name: &str) -> PathBuf {
    // portabile: accanto all'eseguibile se scrivibile
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let d = dir.join(name);
            if std::fs::create_dir_all(&d).is_ok() && std::fs::write(d.join(".w"), b"1").is_ok() {
                return d;
            }
        }
    }
    let base = directories::BaseDirs::new().map(|b| b.data_local_dir().to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
    base.join(if name == "DrewzerData" { "Drewzer" } else { name })
}

/// Avvio. `phone`: interfaccia telefono; `dir`: cartella dati (Android), altrimenti accanto all'exe.
pub fn run(phone: bool, dir: Option<PathBuf>) -> anyhow::Result<()> {
    // sul PC l'interfaccia telefono è un'istanza di prova: dati suoi, niente tray né tasti globali
    let testing = phone || std::env::args().any(|a| a == "--tour" || a == "--selftest");
    if !testing && sys::signal_existing() {
        return Ok(());
    }
    #[cfg(not(target_os = "android"))]
    let data = dir.unwrap_or_else(|| data_dir(if phone { "DrewzerPhoneData" } else { "DrewzerData" }));
    #[cfg(target_os = "android")]
    let data = dir.unwrap_or_else(|| PathBuf::from("/data/local/tmp/drewzer"));
    let img_dir = data.join("cache").join("img");
    let audio_dir = data.join("cache").join("audio");
    let dl_dir = data.join("Download");
    for d in [&img_dir, &audio_dir, &dl_dir] {
        std::fs::create_dir_all(d)?;
    }
    crate::audio::stream::set_spill_dir(data.join("cache").join("tmp"));
    // pulizia cache in background
    {
        let (a, i) = (audio_dir.clone(), img_dir.clone());
        std::thread::spawn(move || {
            images::trim_dir(&a, 1536 << 20);
            images::trim_dir(&i, 200 << 20);
        });
    }

    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().thread_name("drewzer-net").build()?;
    let db = Db::open(&data.join("drewzer.db"))?;
    crate::i18n::set_it(crate::i18n::resolve(&db.get_setting("lang").unwrap_or_default()));
    let yt = Yt::new(&data.join("cache"), crate::i18n::it(), &sys::system_locale().1)?;
    let http = yt.http().clone();
    let svc = Arc::new(Svc { yt, db, http, img_dir, audio_dir, dl_dir, data_dir: data });

    let (ev_tx, ev_rx) = crossbeam_channel::unbounded::<Event>();
    let eng = Engine::start(ev_tx);
    std::thread::Builder::new()
        .name("drewzer-events".into())
        .spawn(move || {
            while let Ok(ev) = ev_rx.recv() {
                ui(move |c| c.on_engine(ev));
            }
        })?;

    let logo = Image::from_rgba8(sys::logo_pixels(64));
    let ctl = Rc::new(Ctl::new(svc, rt.handle().clone(), eng, logo, phone));
    CTL.with(|c| *c.borrow_mut() = Some(ctl.clone()));

    if !testing {
        sys::listen_instances(|| ui(|c| c.show_window()));
    }

    #[cfg(not(target_os = "android"))]
    if !phone {
        ctl.create_tray();
        ctl.create_media_keys();
        if !testing {
            ctl.create_hotkeys();
        }
    }
    ctl.show_window();
    if phone {
        ctl.restore_session();
    }
    ctl.start_timer();
    ctl.load_home();

    // Autotest interno: drewzer.exe --selftest
    let selftest_timer = slint::Timer::default();
    if std::env::args().any(|a| a == "--tour") {
        let mut n = 0u32;
        selftest_timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            n += 1;
            let k = n;
            ui(move |c| c.tour_step(k));
        });
    } else if std::env::args().any(|a| a == "--selftest") {
        let mut n = 0u32;
        selftest_timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            n += 1;
            let k = n;
            ui(move |c| c.selftest_step(k));
        });
    }

    slint::run_event_loop_until_quit()?;
    ctl.save_state();
    ctl.save_session();
    // chiusura ordinata: prima i controlli multimediali e l'audio, poi l'uscita
    #[cfg(not(target_os = "android"))]
    if let Some(m) = ctl.media.borrow_mut().take() {
        m.close();
    }
    ctl.eng.shutdown(Duration::from_millis(1500));
    rt.shutdown_timeout(Duration::from_millis(500));
    std::process::exit(0);
}

impl Ctl {
    fn new(svc: Arc<Svc>, rt: tokio::runtime::Handle, eng: Engine, logo: Image, phone: bool) -> Self {
        let db = &svc.db;
        let end_mode = EndMode::parse(&db.get_setting("end_mode").unwrap_or_default());
        let shuffle = db.get_setting("shuffle").as_deref() == Some("1");
        let repeat_one = db.get_setting("repeat_one").as_deref() == Some("1");
        // sul telefono il volume lo decidono i tasti del telefono
        let volume: f32 = if cfg!(target_os = "android") || phone { 1.0 } else { db.get_setting("volume").and_then(|v| v.parse().ok()).unwrap_or(0.8) };
        let close_to_tray = db.get_setting("close_to_tray").as_deref() != Some("0");
        let eq_enabled = db.get_setting("eq_enabled").as_deref() != Some("0");
        let eq_preset: i32 = db.get_setting("eq_preset").and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut eq_gains = [0.0f32; 10];
        if let Some(s) = db.get_setting("eq_gains") {
            for (i, v) in s.split(',').enumerate().take(10) {
                eq_gains[i] = v.parse().unwrap_or(0.0);
            }
        }
        // un preset scelto segue i suoi valori attuali (se in un aggiornamento cambiano)
        if let Some(p) = usize::try_from(eq_preset).ok().and_then(|i| PRESETS.get(i)) {
            eq_gains = p.gains;
        }
        eng.set_volume(volume);
        eng.set_eq(if eq_enabled { eq_gains } else { [0.0; 10] });

        let st = State {
            nav: Nav::Page(0),
            history: vec![],
            lists: HashMap::new(),
            reg: HashMap::new(),
            query: String::new(),
            search_tab: 0,
            search_gen: 0,
            search_cards: vec![],
            search_cache: HashMap::new(),
            search_loading: false,
            search_msg: String::new(),
            query_timer: None,
            detail: None,
            detail_gen: 0,
            filter: String::new(),
            home_shelves: vec![],
            explore_shelves: vec![],
            explore_loading: false,
            explore_loaded: false,
            queue: vec![],
            original: vec![],
            qpos: 0,
            context: String::new(),
            shuffle,
            repeat_one,
            end_mode,
            radio_for: String::new(),
            key_seq: 0,
            cur_key: 0,
            cur: None,
            playing: false,
            position: 0.0,
            duration: 0.0,
            last_pos: -1.0,
            last_move: std::time::Instant::now(),
            stalled: false,
            pos_saved: std::time::Instant::now(),
            pending: None,
            prefetch: None,
            cur_buf: Vec::new(),
            errors_in_row: 0,
            np_color: 0x6B3FA0,
            waveform: vec![],
            lyrics: Lyrics::default(),
            lyrics_for: String::new(),
            lyric_index: -1,
            liked: svc.db.liked_ids(),
            downloaded: svc.db.downloaded_ids(),
            dl_queue: vec![],
            dl_running: false,
            img_cache: HashMap::new(),
            years: HashMap::new(),
            years_pending: HashSet::new(),
            img_pending: HashSet::new(),
            img_tick: 0,
            img_bytes: 0,
            eq_gains,
            eq_preset,
            eq_enabled,
            volume,
            vol_unmute: if volume > 0.0 { volume } else { 0.5 },
            close_to_tray,
            models: Models::default(),
            rng: Rng::new(),
        };
        Self {
            svc,
            rt,
            eng,
            st: RefCell::new(st),
            win: RefCell::new(None),
            phone,
            #[cfg(not(target_os = "android"))]
            tray: RefCell::new(None),
            logo,
            timer: slint::Timer::default(),
            hidden_timer: slint::Timer::default(),
            #[cfg(not(target_os = "android"))]
            media: RefCell::new(None),
            #[cfg(not(target_os = "android"))]
            media_track: RefCell::new(String::new()),
        }
    }

    fn selftest_log(&self, line: String) {
        use std::io::Write;
        eprintln!("{line}");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.svc.data_dir.join("selftest.log")) {
            let _ = writeln!(f, "{line}");
        }
    }

    /// Giro automatico delle pagine (per screenshot di controllo).
    fn tour_step(self: &Rc<Self>, n: u32) {
        if n == 1 {
            // test muti: non disturbare chi sta usando il PC
            self.set_volume(0.0);
        }
        if n == 1 && std::env::args().any(|a| a == "--en") {
            self.set_lang(1);
        }
        // DREWZER_SHOTS=cartella: salva uno screenshot a ogni passo (controllo interfaccia)
        if let Some(dir) = std::env::var_os("DREWZER_SHOTS") {
            if let Some(w) = self.win.borrow().as_ref() {
                if let Ok(px) = w.window().take_snapshot() {
                    let path = std::path::Path::new(&dir).join(format!("tour-{n:02}.png"));
                    let _ = image::save_buffer(&path, px.as_bytes(), px.width(), px.height(), image::ColorType::Rgba8);
                }
            }
        }
        match n {
            2 => {
                self.with_app(|a| a.set_query("juice wrld".into()));
                self.search_now("juice wrld".into());
            }
            6 => self.play_in("search", 0),
            8 => self.nav_page(0),
            11 => {
                let id = self.playing_id();
                self.go_album(&id);
            }
            15 => {
                self.with_app(|a| {
                    a.set_right_tab(1);
                    a.set_player_open(true);
                });
            }
            19 => self.with_app(|a| a.set_player_open(false)),
            20 => self.nav_page(2),
            21 => self.nav_page(3),
            22 => self.nav_page(5),
            24 => {
                self.eng.stop();
                let _ = slint::quit_event_loop();
            }
            _ => {}
        }
    }

    fn selftest_step(self: &Rc<Self>, n: u32) {
        let pos = self.eng.position();
        let (inp, outp, dev) = self.eng.levels();
        let (playing, cur, dur, wf, lyr, nlines, qlen) = {
            let st = self.st.borrow();
            (st.playing, st.cur.as_ref().map(|t| t.title.clone()), st.duration, st.waveform.len(), st.lyrics.synced, st.lyrics.lines.len(), st.queue.len())
        };
        self.selftest_log(format!(
            "[{n:02}] pos={:?} play={playing} brano={:?} dur={dur:.0} picco_in={inp:.3} picco_out={outp:.3} onda={wf} testo_sync={lyr} righe={nlines} coda={qlen} ram={}MB",
            pos.map(|p| (p.0, (p.1 * 10.0).round() / 10.0)),
            cur,
            sys::memory_usage() >> 20
        ));
        if n % 3 == 0 {
            self.selftest_log(format!("   dispositivo: {dev} | mixer Windows (volume, muto, picco): {:?}", sys::mixer_session()));
        }
        self.selftest_log(format!("   motore: {}", self.eng.debug_state()));
        match n {
            1 => self.set_volume(0.0),
            2 => self.search_now("sfera ebbasta".into()),
            6 => {
                let k = self.st.borrow().lists.get("search").map(|l| l.len()).unwrap_or(0);
                self.selftest_log(format!("risultati brani: {k}"));
                self.play_in("search", 0);
            }
            10 => {
                let id = self.playing_id();
                if let Ok(pl) = self.svc.db.create_playlist("Selftest") {
                    self.add_to_playlist(&id, pl);
                    let n = self.svc.db.playlist_tracks(pl).map(|v| v.len()).unwrap_or(0);
                    self.selftest_log(format!("playlist di prova: brani dopo l'aggiunta = {n} (atteso 1)"));
                    let _ = self.svc.db.delete_playlist(pl);
                }
            }
            11 => {
                let ids = |c: &Ctl| c.st.borrow().queue.iter().take(5).map(|t| t.title.clone()).collect::<Vec<_>>();
                self.selftest_log(format!("tasti multimediali attivi: {}", cfg!(not(target_os = "android"))));
                self.selftest_log(format!("coda prima: {:?} (qpos {})", ids(self), self.st.borrow().qpos));
                self.move_queue(4, -2);
                self.move_queue(2, 1);
                self.selftest_log(format!("coda dopo [4 -> subito dopo, 2 -> giu]: {:?}", ids(self)));
            }
            12 => {
                let mixes = self.mix_defs();
                self.selftest_log(format!("mix generati: {:?}", mixes.iter().map(|m| (m.1.clone(), m.2.clone(), m.4.len())).collect::<Vec<_>>()));
                let y = self.st.borrow().cur.clone().and_then(|t| self.year_of(&t));
                self.selftest_log(format!("anno brano in riproduzione: {y:?}"));
                let n_years = self.st.borrow().years.values().filter(|y| **y > 0).count();
                self.selftest_log(format!("album con anno trovato (ricerca): {n_years}"));
            }
            14 => {
                self.selftest_log("seek a 60s".into());
                self.seek_to(60.0);
            }
            17 => {
                self.selftest_log("pausa".into());
                self.play_pause();
            }
            19 => {
                self.selftest_log("riprendi".into());
                self.play_pause();
            }
            21 => {
                self.selftest_log("cerco video/upload: juice wrld eyes up".into());
                self.st.borrow_mut().search_tab = 4;
                self.search_now("juice wrld eyes up".into());
            }
            26 => {
                let k = self.st.borrow().lists.get("search").map(|l| l.iter().take(3).map(|t| t.title.clone()).collect::<Vec<_>>()).unwrap_or_default();
                self.selftest_log(format!("risultati video: {k:?}"));
                self.play_in("search", 0);
            }
            36 => {
                self.selftest_log("successivo".into());
                self.next(true);
            }
            44 => {
                self.selftest_log("chiudo la finestra (tray)".into());
                self.close_window();
            }
            52 => {
                self.selftest_log("riapro la finestra".into());
                self.show_window();
            }
            56 => {
                self.selftest_log("fine".into());
                self.eng.stop();
                let _ = slint::quit_event_loop();
            }
            _ => {}
        }
    }

    fn save_state(&self) {
        let st = self.st.borrow();
        let db = &self.svc.db;
        db.set_setting("volume", &format!("{:.3}", st.volume));
        db.set_setting("shuffle", if st.shuffle { "1" } else { "0" });
        db.set_setting("repeat_one", if st.repeat_one { "1" } else { "0" });
        db.set_setting("end_mode", st.end_mode.as_str());
    }

    fn with_app(&self, f: impl FnOnce(&App)) {
        if let Some(w) = self.win.borrow().as_ref() {
            f(&w.app());
        }
    }

    // -----------------------------------------------------------------------
    // Finestra e tray
    // -----------------------------------------------------------------------

    #[cfg(not(target_os = "android"))]
    fn create_tray(self: &Rc<Self>) {
        let Ok(t) = Tray::new() else { return };
        t.set_logo(self.logo.clone());
        t.on_open(|| ui(|c| c.show_window()));
        t.on_play_pause(|| ui(|c| c.play_pause()));
        t.on_next(|| ui(|c| c.next(true)));
        t.on_prev(|| ui(|c| c.prev()));
        t.on_volume_step(|d| ui(move |c| c.volume_step(d as f32 / 100.0)));
        t.on_set_volume(|p| ui(move |c| c.set_volume(p as f32 / 100.0)));
        t.on_toggle_mute(|| ui(|c| c.toggle_mute()));
        t.on_quit(|| {
            ui(|c| {
                c.save_state();
                c.eng.stop();
                let _ = slint::quit_event_loop();
            })
        });
        t.set_volume(self.vol_pct());
        let _ = t.show();
        *self.tray.borrow_mut() = Some(t);
    }

    /// Ctrl+Alt+↑/↓/M: volume di Drewzer (non quello di Windows) anche dentro un gioco.
    #[cfg(not(target_os = "android"))]
    fn create_hotkeys(self: &Rc<Self>) {
        sys::global_hotkeys(|k| {
            ui(move |c| match k {
                sys::Hotkey::VolumeUp => c.volume_step(0.05),
                sys::Hotkey::VolumeDown => c.volume_step(-0.05),
                sys::Hotkey::Mute => c.toggle_mute(),
            })
        });
    }

    fn vol_pct(&self) -> i32 {
        (self.st.borrow().volume * 100.0).round() as i32
    }

    #[cfg(not(target_os = "android"))]
    fn create_media_keys(self: &Rc<Self>) {
        let m = crate::media::Media::new(|b| {
            ui(move |c| {
                use crate::media::Button;
                let playing = c.st.borrow().playing;
                match b {
                    Button::Play if !playing => c.play_pause(),
                    Button::Pause | Button::Stop if playing => c.play_pause(),
                    Button::Toggle => c.play_pause(),
                    Button::Next => c.next(true),
                    Button::Previous => c.prev(),
                    _ => {}
                }
            })
        });
        *self.media.borrow_mut() = m;
    }

    /// Telefono: notifica di riproduzione / schermata di blocco (src/phone.rs).
    #[cfg(target_os = "android")]
    fn update_tray(&self) {
        let st = self.st.borrow();
        match st.cur.as_ref() {
            Some(c) => crate::phone::update(
                &c.title,
                &c.artists,
                c.album.as_deref().unwrap_or(""),
                &c.thumb_big(),
                st.playing,
                st.stalled,
                (st.position * 1000.0) as i64,
                (st.duration * 1000.0) as i64,
            ),
            None => crate::phone::stop(),
        }
    }

    #[cfg(not(target_os = "android"))]
    fn update_tray(&self) {
        let st = self.st.borrow();
        if let Some(t) = self.tray.borrow().as_ref() {
            t.set_playing(st.playing);
            t.set_now(st.cur.as_ref().map(|c| ss(format!("{} — {}", c.title, c.artists))).unwrap_or_default());
        }
        if let Some(m) = self.media.borrow().as_ref() {
            if let Some(cur) = st.cur.as_ref() {
                if *self.media_track.borrow() != cur.id {
                    *self.media_track.borrow_mut() = cur.id.clone();
                    m.set_track(&cur.title, &cur.artists, cur.album.as_deref().unwrap_or(""), &cur.thumb_big());
                }
                m.set_playing(st.playing);
            } else {
                m.set_stopped();
            }
        }
    }

    pub fn show_window(self: &Rc<Self>) {
        if let Some(w) = self.win.borrow().as_ref() {
            let _ = w.show();
            return;
        }
        let _ = slint::select_bundled_translation(if crate::i18n::it() { "it" } else { "" });
        #[cfg(not(target_os = "android"))]
        let w = if self.phone { self.make_phone() } else { self.make_desk() };
        #[cfg(target_os = "android")]
        let w = self.make_phone();
        let Some(w) = w else { return };
        // alla prima finestra le traduzioni esistono solo da qui in poi: la chiamata sopra va a vuoto
        let _ = slint::select_bundled_translation(if crate::i18n::it() { "it" } else { "" });
        self.bind(&w);
        *self.win.borrow_mut() = Some(w);
        self.render_all();
        if let Some(w) = self.win.borrow().as_ref() {
            let _ = w.show();
            sys::style_titlebar(w.window());
        }
        self.hidden_timer.stop();
    }

    fn make_phone(self: &Rc<Self>) -> Option<Win> {
        let w = match PhoneWindow::new() {
            Ok(w) => w,
            Err(e) => {
                log::error!("finestra: {e}");
                return None;
            }
        };
        w.set_logo(self.logo.clone());
        w.on_to_background(|| {
            #[cfg(target_os = "android")]
            crate::move_to_back();
        });
        // sul PC la finestra telefono è solo una prova: chiuderla chiude il programma
        #[cfg(not(target_os = "android"))]
        w.window().on_close_requested(|| {
            let _ = slint::quit_event_loop();
            slint::CloseRequestResponse::HideWindow
        });
        Some(Win::Phone(w))
    }

    #[cfg(not(target_os = "android"))]
    fn make_desk(self: &Rc<Self>) -> Option<Win> {
        let w = match AppWindow::new() {
            Ok(w) => w,
            Err(e) => {
                log::error!("finestra: {e}");
                return None;
            }
        };
        w.set_logo(self.logo.clone());
        {
            let me = Rc::downgrade(self);
            w.window().on_close_requested(move || {
                if let Some(c) = me.upgrade() {
                    c.close_window();
                }
                slint::CloseRequestResponse::HideWindow
            });
        }
        {
            use slint::winit_030::WinitWindowAccessor;
            use slint::winit_030::winit::window::ResizeDirection;
            let ww = w.as_weak();
            w.on_start_drag(move || {
                if let Some(w) = ww.upgrade() {
                    w.window().with_winit_window(|win| {
                        let _ = win.drag_window();
                    });
                }
            });
            let ww = w.as_weak();
            w.on_start_resize(move |d| {
                let dir = match d {
                    0 => ResizeDirection::North,
                    1 => ResizeDirection::NorthEast,
                    2 => ResizeDirection::East,
                    3 => ResizeDirection::SouthEast,
                    4 => ResizeDirection::South,
                    5 => ResizeDirection::SouthWest,
                    6 => ResizeDirection::West,
                    _ => ResizeDirection::NorthWest,
                };
                if let Some(w) = ww.upgrade() {
                    w.window().with_winit_window(|win| {
                        let _ = win.drag_resize_window(dir);
                    });
                }
            });
            let ww = w.as_weak();
            w.on_win_minimize(move || {
                if let Some(w) = ww.upgrade() {
                    w.window().set_minimized(true);
                }
            });
            let ww = w.as_weak();
            w.on_win_maximize(move || {
                if let Some(w) = ww.upgrade() {
                    let m = !w.window().is_maximized();
                    w.window().set_maximized(m);
                    w.set_is_max(m);
                }
            });
            let me = Rc::downgrade(self);
            w.on_win_close(move || {
                if let Some(c) = me.upgrade() {
                    let c = c.clone();
                    // fuori dalla callback: la finestra può essere distrutta
                    slint::Timer::single_shot(Duration::from_millis(1), move || c.close_window());
                }
            });
        }
        Some(Win::Desk(w))
    }

    /// X della finestra: in background (tray) oppure uscita, secondo le impostazioni.
    fn close_window(self: &Rc<Self>) {
        if self.st.borrow().close_to_tray {
            if let Some(w) = self.win.borrow().as_ref() {
                let _ = w.hide();
            }
            ui(|c| c.release_window());
        } else {
            self.save_state();
            self.eng.stop();
            let _ = slint::quit_event_loop();
        }
    }

    /// Finestra chiusa: libera UI, modelli e immagini; resta solo l'audio.
    fn release_window(self: &Rc<Self>) {
        let w = self.win.borrow_mut().take();
        drop(w);
        {
            let mut st = self.st.borrow_mut();
            st.models = Models::default();
            st.img_cache.clear();
            st.img_bytes = 0;
            st.img_pending.clear();
        }
        // lascia al renderer il tempo di liberare tutto, poi riduci la memoria
        slint::Timer::single_shot(Duration::from_millis(600), sys::trim_memory);
        self.hidden_timer.start(slint::TimerMode::Repeated, Duration::from_secs(45), sys::trim_memory);
    }

    fn toast(&self, msg: impl AsRef<str>) {
        self.with_app(|a| {
            a.set_toast(ss(msg));
            a.set_toast_serial(a.get_toast_serial() + 1);
        });
    }

    // -----------------------------------------------------------------------
    // Callback UI
    // -----------------------------------------------------------------------

    fn bind(self: &Rc<Self>, w: &Win) {
        let a = w.app();
        macro_rules! cb {
            ($on:ident, |$c:ident $(, $arg:ident : $t:ty)*| $body:expr) => {{
                let me = Rc::downgrade(self);
                a.$on(move |$($arg: $t),*| {
                    if let Some($c) = me.upgrade() {
                        $body
                    }
                });
            }};
        }
        cb!(on_nav, |c, p: i32| c.nav_page(p));
        cb!(on_back, |c| c.back());
        cb!(on_open_card, |c, kind: SharedString, id: SharedString| c.open_card(&kind, &id));
        cb!(on_play_card, |c, kind: SharedString, id: SharedString| c.play_card(&kind, &id));
        cb!(on_search, |c, q: SharedString| c.search_now(q.to_string()));
        cb!(on_query_edited, |c, q: SharedString| c.query_edited(q.to_string()));
        cb!(on_set_search_tab, |c, t: i32| c.set_search_tab(t));
        cb!(on_play_in, |c, list: SharedString, i: i32| c.play_in(&list, i as usize));
        cb!(on_toggle_like, |c, id: SharedString| c.toggle_like(&id));
        cb!(on_download, |c, id: SharedString| c.download_ids(vec![id.to_string()]));
        cb!(on_add_queue, |c, id: SharedString| c.add_queue(&id, false));
        cb!(on_play_next, |c, id: SharedString| c.add_queue(&id, true));
        cb!(on_radio, |c, id: SharedString| c.start_radio(&id));
        cb!(on_go_album, |c, id: SharedString| c.go_album(&id));
        cb!(on_go_artist, |c, id: SharedString| c.go_artist(&id));
        cb!(on_add_to_playlist, |c, id: SharedString, pl: i32| c.add_to_playlist(&id, pl as i64));
        cb!(on_new_playlist, |c, id: SharedString, name: SharedString| c.new_playlist(&id, &name));
        cb!(on_remove_from_playlist, |c, id: SharedString| c.remove_from_playlist(&id));
        cb!(on_play_detail, |c, sh: bool| c.play_detail(sh));
        cb!(on_download_detail, |c| c.download_detail());
        cb!(on_rename_playlist, |c, name: SharedString| c.rename_playlist(&name));
        cb!(on_delete_playlist, |c| c.delete_playlist());
        cb!(on_duplicate_playlist, |c| c.duplicate_playlist());
        cb!(on_filter_detail, |c, q: SharedString| c.filter_detail(&q));
        cb!(on_backup_save, |c| c.backup_save());
        cb!(on_backup_restore, |c| c.backup_restore());
        cb!(on_play_pause, |c| c.play_pause());
        cb!(on_next, |c| c.next(true));
        cb!(on_prev, |c| c.prev());
        cb!(on_seek, |c, f: f32| c.seek_frac(f as f64));
        cb!(on_set_volume, |c, v: f32| c.set_volume(v));
        cb!(on_toggle_shuffle, |c| c.toggle_shuffle());
        cb!(on_toggle_repeat, |c| c.toggle_repeat());
        cb!(on_set_end_mode, |c, i: i32| c.set_end_mode(i));
        cb!(on_jump_queue, |c, i: i32| c.jump_queue(i as usize));
        cb!(on_remove_queue, |c, i: i32| c.remove_queue(i as usize));
        cb!(on_move_queue, |c, i: i32, d: i32| c.move_queue(i as usize, d));
        cb!(on_save_detail_as_playlist, |c| c.save_detail_as_playlist());
        cb!(on_seek_lyric, |c, i: i32| c.seek_lyric(i));
        cb!(on_np_like, |c| {
            let id = c.st.borrow().cur.as_ref().map(|t| t.id.clone());
            if let Some(id) = id {
                c.toggle_like(&id);
            }
        });
        cb!(on_np_download, |c| {
            let id = c.st.borrow().cur.as_ref().map(|t| t.id.clone());
            if let Some(id) = id {
                c.download_ids(vec![id]);
            }
        });
        cb!(on_open_np_artist, |c| {
            let id = c.st.borrow().cur.as_ref().map(|t| t.id.clone());
            if let Some(id) = id {
                c.with_app(|a| a.set_player_open(false));
                c.go_artist(&id);
            }
        });
        cb!(on_open_np_album, |c| {
            let id = c.st.borrow().cur.as_ref().map(|t| t.id.clone());
            if let Some(id) = id {
                c.with_app(|a| a.set_player_open(false));
                c.go_album(&id);
            }
        });
        cb!(on_set_eq_band, |c, i: i32, v: f32| c.set_eq_band(i as usize, v));
        cb!(on_set_eq_preset, |c, i: i32| c.set_eq_preset(i));
        cb!(on_set_eq_enabled, |c, on: bool| c.set_eq_enabled(on));
        cb!(on_set_close_to_tray, |c, on: bool| {
            c.st.borrow_mut().close_to_tray = on;
            c.svc.db.set_setting("close_to_tray", if on { "1" } else { "0" });
            c.with_app(|a| a.set_close_to_tray(on));
        });
        cb!(on_set_lang, |c, i: i32| c.set_lang(i));
        cb!(on_set_accent, |c, i: i32| {
            let i = (i.max(0) as usize).min(ACCENTS.len() - 1);
            c.svc.db.set_setting("accent", &i.to_string());
            c.apply_theme();
            c.toast(tf!("Color: {}", "Colore: {}", accent_name(i)));
        });
        cb!(on_clear_cache, |c| c.clear_cache());
        cb!(on_open_data_folder, |c| {
            #[cfg(windows)]
            let _ = std::process::Command::new("explorer").arg(&c.svc.data_dir).spawn();
        });
    }

    fn lang_index(&self) -> i32 {
        match self.svc.db.get_setting("lang").as_deref() {
            Some("en") => 1,
            Some("it") => 2,
            _ => 0,
        }
    }

    fn set_lang(self: &Rc<Self>, i: i32) {
        let v = match i {
            1 => "en",
            2 => "it",
            _ => "auto",
        };
        self.svc.db.set_setting("lang", v);
        crate::i18n::set_it(crate::i18n::resolve(v));
        let _ = slint::select_bundled_translation(if crate::i18n::it() { "it" } else { "" });
        // titoli e testi generati dal codice nella nuova lingua
        self.st.borrow_mut().explore_loaded = false;
        self.render_all();
        self.load_home();
        self.toast(tr("Language: English", "Lingua: Italiano"));
    }

    fn accent_index(&self) -> usize {
        self.svc.db.get_setting("accent").and_then(|v| v.parse::<usize>().ok()).filter(|i| *i < ACCENTS.len()).unwrap_or(0)
    }

    fn apply_theme(&self) {
        let i = self.accent_index();
        let (_, a, hi, lo) = ACCENTS[i];
        if let Some(w) = self.win.borrow().as_ref() {
            let t = w.theme();
            t.set_accent(rgb(a));
            t.set_accent_hi(rgb(hi));
            t.set_accent_lo(rgb(lo));
            let app = w.app();
            app.set_accents(ModelRc::new(VecModel::from(ACCENTS.iter().map(|x| rgb(x.1)).collect::<Vec<_>>())));
            app.set_accent_names(ModelRc::new(VecModel::from((0..ACCENTS.len()).map(|i| ss(accent_name(i))).collect::<Vec<_>>())));
            app.set_accent_index(i as i32);
            app.set_lang_index(self.lang_index());
        }
    }

    fn render_all(self: &Rc<Self>) {
        self.apply_theme();
        let (page, greeting) = {
            let st = self.st.borrow();
            let page = match &st.nav {
                Nav::Page(p) => *p,
                Nav::Detail(..) => 4,
            };
            let h = sys::local_hour();
            let g = if h < 5 { tr("Good night", "Buonanotte") } else if h < 13 { tr("Good morning", "Buongiorno") } else if h < 18 { tr("Good afternoon", "Buon pomeriggio") } else { tr("Good evening", "Buonasera") };
            (page, g)
        };
        let presets: Vec<SharedString> = PRESETS.iter().map(|p| ss(tr(p.en, p.name))).collect();
        {
            let st = self.st.borrow();
            self.with_app(|a| {
                a.set_page(page);
                a.set_can_back(!st.history.is_empty());
                a.set_greeting(ss(greeting));
                a.set_volume(st.volume);
                a.set_shuffle(st.shuffle);
                a.set_repeat_one(st.repeat_one);
                a.set_end_mode(st.end_mode.index());
                a.set_eq_presets(ModelRc::new(VecModel::from(presets)));
                a.set_eq_preset(st.eq_preset);
                a.set_eq_gains(ModelRc::new(VecModel::from(st.eq_gains.to_vec())));
                a.set_eq_enabled(st.eq_enabled);
                a.set_close_to_tray(st.close_to_tray);
                a.set_data_dir(ss(st_path(&self.svc.data_dir)));
                a.set_query(ss(&st.query));
                a.set_search_tab(st.search_tab);
            });
        }
        self.render_playlists();
        self.render_home();
        self.render_explore();
        self.render_search();
        self.render_detail();
        self.render_now_playing();
        self.render_queue();
        self.render_lyrics();
        self.update_settings_info();
    }

    // -----------------------------------------------------------------------
    // Righe e copertine
    // -----------------------------------------------------------------------

    fn img_key(url: &str, size: u32) -> String {
        format!("{size}|{url}")
    }

    /// Restituisce l'immagine se in cache, altrimenti la richiede.
    fn image(self: &Rc<Self>, url: &str, size: u32) -> Option<Image> {
        if url.is_empty() {
            return None;
        }
        let key = Self::img_key(url, size);
        let mut st = self.st.borrow_mut();
        st.img_tick += 1;
        let tick = st.img_tick;
        if let Some(e) = st.img_cache.get_mut(&key) {
            e.2 = tick;
            return Some(e.0.clone());
        }
        if st.img_pending.insert(key.clone()) {
            let svc = self.svc.clone();
            let url = url.to_string();
            let want_color = size == SZ_BIG;
            self.rt.spawn(async move {
                let r = images::load(&svc.http, &svc.img_dir, &url, size, want_color).await;
                ui(move |c| c.image_loaded(key, r));
            });
        }
        None
    }

    fn image_loaded(self: &Rc<Self>, key: String, r: Option<images::Loaded>) {
        let Some(l) = r else {
            self.st.borrow_mut().img_pending.remove(&key);
            return;
        };
        if self.win.borrow().is_none() {
            self.st.borrow_mut().img_pending.remove(&key);
            return;
        }
        let bytes = (l.pixels.width() * l.pixels.height() * 4) as u64;
        let img = Image::from_rgba8(l.pixels);
        {
            let mut st = self.st.borrow_mut();
            st.img_pending.remove(&key);
            st.img_tick += 1;
            let tick = st.img_tick;
            st.img_cache.insert(key.clone(), (img.clone(), l.color, tick));
            st.img_bytes += bytes;
            // budget ~48 MB: elimina le meno recenti
            if st.img_bytes > 48 << 20 {
                let mut v: Vec<(String, u64, u64)> = st.img_cache.iter().map(|(k, e)| (k.clone(), e.2, 0)).collect();
                v.sort_by_key(|x| x.1);
                for (k, _, _) in v.into_iter().take(st.img_cache.len() / 3) {
                    if let Some((im, _, _)) = st.img_cache.remove(&k) {
                        let sz = im.size();
                        st.img_bytes = st.img_bytes.saturating_sub((sz.width * sz.height * 4) as u64);
                    }
                }
            }
        }
        // aggiorna tutte le righe che aspettavano questa immagine
        let (tracks, cards) = {
            let mut st = self.st.borrow_mut();
            st.models.all_tracks.retain(|w| w.strong_count() > 0);
            st.models.all_cards.retain(|w| w.strong_count() > 0);
            (st.models.all_tracks.clone(), st.models.all_cards.clone())
        };
        let k = ss(&key);
        for m in tracks.iter().filter_map(|w| w.upgrade()) {
            for i in 0..m.row_count() {
                if let Some(mut r) = m.row_data(i) {
                    if r.cover_url == k && !r.has_cover {
                        r.cover = img.clone();
                        r.has_cover = true;
                        m.set_row_data(i, r);
                    }
                }
            }
        }
        for m in cards.iter().filter_map(|w| w.upgrade()) {
            for i in 0..m.row_count() {
                if let Some(mut r) = m.row_data(i) {
                    if r.cover_url == k && !r.has_cover {
                        r.cover = img.clone();
                        r.has_cover = true;
                        m.set_row_data(i, r);
                    }
                }
            }
        }
        // copertina grande del brano in riproduzione / dettaglio / mosaici
        let (np_key, d_key, mosaic_keys) = {
            let st = self.st.borrow();
            (
                st.cur.as_ref().map(|t| Self::img_key(&t.thumb_big(), SZ_BIG)),
                st.detail.as_ref().map(|d| Self::img_key(&d.thumb, SZ_BIG)),
                st.detail.as_ref().map(|d| d.mosaic.iter().map(|u| Self::img_key(u, SZ_CARD)).collect::<Vec<_>>()).unwrap_or_default(),
            )
        };
        if np_key.as_deref() == Some(key.as_str()) {
            self.st.borrow_mut().np_color = l.color;
            self.render_now_playing();
        }
        if d_key.as_deref() == Some(key.as_str()) {
            if let Some(d) = self.st.borrow_mut().detail.as_mut() {
                d.tint = l.color;
            }
            self.render_detail_header();
        }
        if mosaic_keys.contains(&key) {
            self.render_detail_header();
        }
        if key.starts_with(&format!("{SZ_CARD}|")) {
            self.render_playlists_if_mosaic(&key);
        }
    }

    fn track_row(self: &Rc<Self>, t: &Track, num: i32, playing_id: &str) -> TrackRow {
        let st_liked;
        let st_dl;
        {
            let st = self.st.borrow();
            st_liked = st.liked.contains(&t.id);
            st_dl = st.downloaded.contains(&t.id);
        }
        let img = self.image(&t.thumb, SZ_ROW);
        TrackRow {
            id: ss(&t.id),
            title: ss(&t.title),
            artists: ss(&t.artists),
            album: ss(t.album.as_deref().unwrap_or("")),
            duration: ss(fmt_duration(t.duration)),
            year: ss(self.year_of(t).map(|y| y.to_string()).unwrap_or_default()),
            has_cover: img.is_some(),
            cover: img.unwrap_or_default(),
            cover_url: ss(Self::img_key(&t.thumb, SZ_ROW)),
            liked: st_liked,
            downloaded: st_dl,
            video: t.is_video,
            playing: !playing_id.is_empty() && t.id == playing_id,
            num,
        }
    }

    fn card_row(self: &Rc<Self>, c: &Card) -> CardRow {
        let img = if c.thumb.is_empty() { None } else { self.image(&c.thumb, SZ_CARD) };
        CardRow {
            kind: ss(c.kind.as_str()),
            id: ss(&c.id),
            title: ss(&c.title),
            subtitle: ss(&c.subtitle),
            has_cover: img.is_some(),
            cover: img.unwrap_or_default(),
            cover_url: ss(Self::img_key(&c.thumb, SZ_CARD)),
            round: c.kind == CardKind::Artist,
            tint: if c.color != 0 { rgb(c.color) } else { rgb(0x241D2F) },
            mosaic: ModelRc::default(),
        }
    }

    /// Anno di un brano: il suo, oppure quello del suo album (se già noto).
    fn year_of(&self, t: &Track) -> Option<u16> {
        if t.year > 0 {
            return Some(t.year);
        }
        let st = self.st.borrow();
        t.album_id.as_ref().and_then(|a| st.years.get(a)).copied().filter(|y| *y > 0)
    }

    /// Recupera in background l'anno degli album dei brani che non lo hanno.
    fn enrich_years(self: &Rc<Self>, tracks: &[Track]) {
        let ids: Vec<String> = {
            let mut st = self.st.borrow_mut();
            let mut v = Vec::new();
            for t in tracks {
                if t.year > 0 || t.is_video {
                    continue;
                }
                if let Some(a) = &t.album_id {
                    if !st.years.contains_key(a) && !st.years_pending.contains(a) && !v.contains(a) {
                        v.push(a.clone());
                    }
                }
                if v.len() >= 15 {
                    break;
                }
            }
            for a in &v {
                st.years_pending.insert(a.clone());
            }
            v
        };
        if ids.is_empty() {
            return;
        }
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let futs = ids.iter().map(|id| svc.yt.album_year(id));
            let res = futures_util::future::join_all(futs).await;
            let found: Vec<(String, u16)> = ids.into_iter().zip(res).map(|(id, y)| (id, y.unwrap_or(0))).collect();
            for (id, y) in &found {
                if *y > 0 {
                    svc.db.set_album_year(id, *y);
                }
            }
            ui(move |c| c.apply_years(found));
        });
    }

    fn apply_years(self: &Rc<Self>, found: Vec<(String, u16)>) {
        let models = {
            let mut st = self.st.borrow_mut();
            for (id, y) in &found {
                st.years_pending.remove(id);
                st.years.insert(id.clone(), *y);
            }
            st.models.all_tracks.retain(|w| w.strong_count() > 0);
            st.models.all_tracks.clone()
        };
        for m in models.iter().filter_map(|w| w.upgrade()) {
            for i in 0..m.row_count() {
                if let Some(mut r) = m.row_data(i) {
                    if !r.year.is_empty() {
                        continue;
                    }
                    let t = self.st.borrow().reg.get(r.id.as_str()).cloned();
                    if let Some(y) = t.and_then(|t| self.year_of(&t)) {
                        r.year = ss(y.to_string());
                        m.set_row_data(i, r);
                    }
                }
            }
        }
        let cur = self.st.borrow().cur.clone();
        if let Some(t) = cur {
            let y = self.year_of(&t).map(|y| y.to_string()).unwrap_or_default();
            self.with_app(|a| a.set_np_year(ss(y)));
        }
    }

    fn playing_id(&self) -> String {        self.st.borrow().cur.as_ref().map(|t| t.id.clone()).unwrap_or_default()
    }

    fn register(&self, tracks: &[Track]) {
        let mut st = self.st.borrow_mut();
        for t in tracks {
            st.reg.insert(t.id.clone(), t.clone());
        }
    }

    fn track_model(self: &Rc<Self>, tracks: &[Track], numbered: bool) -> Rc<VecModel<TrackRow>> {
        self.register(tracks);
        let pid = self.playing_id();
        let rows: Vec<TrackRow> = tracks.iter().enumerate().map(|(i, t)| self.track_row(t, if numbered { i as i32 + 1 } else { 0 }, &pid)).collect();
        let m = Rc::new(VecModel::from(rows));
        self.st.borrow_mut().models.all_tracks.push(Rc::downgrade(&m));
        m
    }

    fn card_model(self: &Rc<Self>, cards: &[Card]) -> Rc<VecModel<CardRow>> {
        let rows: Vec<CardRow> = cards.iter().map(|c| self.card_row(c)).collect();
        let m = Rc::new(VecModel::from(rows));
        self.st.borrow_mut().models.all_cards.push(Rc::downgrade(&m));
        m
    }

    fn shelf_models(self: &Rc<Self>, defs: &[ShelfDef]) -> ModelRc<Shelf> {
        let mut out = Vec::new();
        for d in defs {
            let (kind, list, cards, tracks) = match &d.data {
                ShelfData::Cards(c) => (0, String::new(), self.card_model(c), Rc::new(VecModel::default())),
                ShelfData::Genres(c) => (2, String::new(), self.card_model(c), Rc::new(VecModel::default())),
                ShelfData::Tracks(key, t) => {
                    self.st.borrow_mut().lists.insert(key.clone(), t.clone());
                    (1, key.clone(), Rc::new(VecModel::default()), self.track_model(t, false))
                }
            };
            out.push(Shelf { title: ss(&d.title), kind, list: ss(list), cards: ModelRc::from(cards), tracks: ModelRc::from(tracks) });
        }
        ModelRc::new(VecModel::from(out))
    }

    /// Aggiorna cuori, download e "in riproduzione" in tutte le liste visibili.
    fn refresh_flags(self: &Rc<Self>) {
        let (models, liked, dl, pid) = {
            let mut st = self.st.borrow_mut();
            st.models.all_tracks.retain(|w| w.strong_count() > 0);
            (st.models.all_tracks.clone(), st.liked.clone(), st.downloaded.clone(), st.cur.as_ref().map(|t| t.id.clone()).unwrap_or_default())
        };
        for m in models.iter().filter_map(|w| w.upgrade()) {
            for i in 0..m.row_count() {
                if let Some(mut r) = m.row_data(i) {
                    let id = r.id.as_str();
                    let l = liked.contains(id);
                    let d = dl.contains(id);
                    let p = !pid.is_empty() && id == pid;
                    if r.liked != l || r.downloaded != d || r.playing != p {
                        r.liked = l;
                        r.downloaded = d;
                        r.playing = p;
                        m.set_row_data(i, r);
                    }
                }
            }
        }
        let (np_liked, np_dl) = {
            let st = self.st.borrow();
            (st.cur.as_ref().map(|t| st.liked.contains(&t.id)).unwrap_or(false), st.cur.as_ref().map(|t| st.downloaded.contains(&t.id)).unwrap_or(false))
        };
        self.with_app(|a| {
            a.set_np_liked(np_liked);
            a.set_np_downloaded(np_dl);
        });
    }

    // -----------------------------------------------------------------------
    // Navigazione
    // -----------------------------------------------------------------------

    fn go(self: &Rc<Self>, nav: Nav) {
        {
            let mut st = self.st.borrow_mut();
            if st.nav == nav {
                drop(st);
                if let Nav::Page(p) = nav {
                    self.with_app(|a| a.set_page(p));
                }
                return;
            }
            let prev = std::mem::replace(&mut st.nav, nav.clone());
            st.history.push(prev);
            if st.history.len() > 40 {
                st.history.remove(0);
            }
        }
        self.apply_nav(nav);
    }

    fn apply_nav(self: &Rc<Self>, nav: Nav) {
        let can_back = !self.st.borrow().history.is_empty();
        self.with_app(|a| {
            a.set_can_back(can_back);
            a.set_player_open(false);
        });
        match nav {
            Nav::Page(p) => {
                self.with_app(|a| a.set_page(p));
                match p {
                    0 => self.load_home(),
                    2 => self.load_explore(),
                    3 => self.render_playlists(),
                    5 => self.update_settings_info(),
                    1 => {
                        let recent = self.svc.db.recent_searches();
                        self.with_app(|a| a.set_recent_searches(ModelRc::new(VecModel::from(recent.into_iter().map(SharedString::from).collect::<Vec<_>>()))));
                    }
                    _ => {}
                }
            }
            Nav::Detail(kind, id) => {
                self.with_app(|a| a.set_page(4));
                self.load_detail(kind, id);
            }
        }
    }

    fn nav_page(self: &Rc<Self>, p: i32) {
        self.go(Nav::Page(p));
    }

    fn back(self: &Rc<Self>) {
        let prev = self.st.borrow_mut().history.pop();
        if let Some(n) = prev {
            self.st.borrow_mut().nav = n.clone();
            self.apply_nav(n);
        }
    }

    fn open_card(self: &Rc<Self>, kind: &str, id: &str) {
        if kind == "new" {
            self.with_app(|a| {
                a.set_dialog_track(ss(""));
                a.set_dialog_open(true);
            });
            return;
        }
        if let Some(k) = CardKind::parse(kind) {
            self.go(Nav::Detail(k, id.to_string()));
        }
    }

    // -----------------------------------------------------------------------
    // Home, libreria, esplora
    // -----------------------------------------------------------------------

    fn local_cards(&self) -> Vec<(Card, Vec<String>)> {
        let db = &self.svc.db;
        let liked_covers = distinct_thumbs(&db.liked_tracks().unwrap_or_default());
        let mut v = vec![
            (Card { kind: CardKind::Liked, id: "liked".into(), title: "Preferiti".into(), subtitle: format!("{} brani", db.liked_count()), thumb: String::new(), color: 0 }, liked_covers),
        ];
        let dls = self.st.borrow().downloaded.len();
        if dls > 0 {
            let dl_covers = distinct_thumbs(&db.downloaded_tracks().unwrap_or_default());
            v.push((Card { kind: CardKind::Downloads, id: "downloads".into(), title: "Scaricati".into(), subtitle: format!("{dls} brani · offline"), thumb: String::new(), color: 0 }, dl_covers));
        }
        for p in db.playlists().unwrap_or_default() {
            v.push((
                Card { kind: CardKind::LocalPlaylist, id: p.id.to_string(), title: p.name, subtitle: tf!("Playlist · {} songs", "Playlist · {} brani", p.count), thumb: String::new(), color: 0 },
                p.covers,
            ));
        }
        v
    }

    fn render_playlists(self: &Rc<Self>) {
        if self.win.borrow().is_none() {
            return;
        }
        let items = self.local_cards();
        let mut rows = Vec::new();
        for (c, covers) in &items {
            let mut r = self.card_row(c);
            if !covers.is_empty() {
                let imgs: Vec<Image> = covers.iter().filter_map(|u| self.image(u, SZ_CARD)).collect();
                if imgs.len() == covers.len() || imgs.len() >= 4 {
                    r.mosaic = ModelRc::new(VecModel::from(if imgs.len() >= 4 { imgs[..4].to_vec() } else { imgs[..1].to_vec() }));
                }
                r.cover_url = ss(covers.iter().map(|u| Self::img_key(u, SZ_CARD)).collect::<Vec<_>>().join("\n"));
            }
            rows.push(r);
        }
        let mut lib = rows.clone();
        lib.push(CardRow { kind: ss("new"), title: ss(tr("New playlist", "Nuova playlist")), subtitle: ss(tr("Create", "Crea")), tint: rgb(0x1B1623), ..Default::default() });
        let mut home = rows;
        home.push(CardRow { kind: ss("new"), title: ss(tr("New playlist", "Nuova playlist")), subtitle: ss(tr("Create", "Crea")), tint: rgb(0x1B1623), ..Default::default() });
        let picks: Vec<PickRow> = self.svc.db.playlists().unwrap_or_default().into_iter().map(|p| PickRow { id: p.id as i32, name: ss(p.name) }).collect();
        let mh = Rc::new(VecModel::from(home));
        let ml = Rc::new(VecModel::from(lib));
        self.with_app(|a| {
            a.set_my_playlists(ModelRc::from(mh.clone()));
            a.set_library_cards(ModelRc::from(ml.clone()));
            a.set_pick_playlists(ModelRc::new(VecModel::from(picks)));
        });
        let mut st = self.st.borrow_mut();
        st.models.my_playlists = Some(mh);
        st.models.library = Some(ml);
    }

    fn render_playlists_if_mosaic(self: &Rc<Self>, key: &str) {
        let hit = {
            let st = self.st.borrow();
            st.models.my_playlists.as_ref().map(|m| m.iter().any(|r| r.cover_url.as_str().split('\n').any(|k| k == key) && r.mosaic.row_count() == 0)).unwrap_or(false)
        };
        if hit {
            self.render_playlists();
        }
    }

    // -----------------------------------------------------------------------
    // Mix personali (dai tuoi ascolti, senza account)
    // -----------------------------------------------------------------------

    /// Mix disponibili: (id, titolo, sottotitolo, brano seme, tuoi brani da mescolare).
    fn mix_defs(&self) -> Vec<(String, String, String, Track, Vec<Track>)> {
        let played = self.svc.db.played_with_counts(400);
        let liked = self.svc.db.liked_tracks().unwrap_or_default();
        let first = |a: &str| a.split([',', '&']).next().unwrap_or("").trim().to_lowercase();
        // ascolti totali per artista principale
        let mut by_artist: Vec<(String, String, i64, Track)> = Vec::new();
        for (t, n) in &played {
            // i video/upload hanno come "artista" il canale (spesso di fan): non usarli come seme
            if t.is_video || t.artists.is_empty() {
                continue;
            }
            let key = first(&t.artists);
            if key.is_empty() {
                continue;
            }
            match by_artist.iter_mut().find(|x| x.0 == key) {
                Some(x) => x.2 += n,
                None => by_artist.push((key, t.artists.split(',').next().unwrap_or("").trim().to_string(), *n, t.clone())),
            }
        }
        for t in &liked {
            let key = first(&t.artists);
            if let Some(x) = by_artist.iter_mut().find(|x| x.0 == key) {
                x.2 += 2;
            }
        }
        by_artist.sort_by(|a, b| b.2.cmp(&a.2));
        let mut out = Vec::new();
        for (i, (key, name, total, seed)) in by_artist.into_iter().take(3).enumerate() {
            if total < 2 {
                break;
            }
            let mine: Vec<Track> = played
                .iter()
                .map(|x| &x.0)
                .chain(liked.iter())
                .filter(|t| first(&t.artists) == key)
                .cloned()
                .collect();
            out.push((
                format!("a{i}:{}", seed.id),
                tf!("Your Mix {}", "Il tuo mix {}", i + 1),
                tf!("{name} and similar artists", "{name} e artisti simili"),
                seed,
                mine,
            ));
        }
        if liked.len() >= 3 {
            let i = (self.st.borrow_mut().rng.next() % liked.len() as u64) as usize;
            let seed = liked[i].clone();
            out.push((
                format!("f:{}", seed.id),
                tr("Favorites Mix", "Mix preferiti").to_string(),
                tr("Your hearts and songs like them", "I tuoi cuori e brani simili").to_string(),
                seed,
                liked.clone(),
            ));
        }
        out
    }

    fn mix_cards(&self) -> Vec<Card> {
        self.mix_defs()
            .into_iter()
            .map(|(id, title, sub, seed, _)| Card { kind: CardKind::Mix, id, title, subtitle: sub, thumb: seed.thumb_big(), color: 0 })
            .collect()
    }

    /// Radio di YouTube dal brano seme + i tuoi brani mescolati dentro.
    fn blend(seed: &Track, radio: Vec<Track>, mine: &[Track], rng_seed: u64) -> Vec<Track> {
        let mut rng = Rng(rng_seed | 1);
        let mut out: Vec<Track> = vec![seed.clone()];
        let mut seen: HashSet<String> = HashSet::from([seed.id.clone()]);
        let mut mine: Vec<Track> = mine.iter().filter(|t| t.id != seed.id).cloned().collect();
        rng.shuffle(&mut mine);
        let mut mi = mine.into_iter().filter(|t| !t.id.is_empty());
        let mut k = 0;
        for t in radio {
            if !seen.insert(t.id.clone()) {
                continue;
            }
            out.push(t);
            k += 1;
            // uno dei tuoi brani ogni 3 della radio (come fa YouTube con quelli che conosci)
            if k % 3 == 0 {
                for m in mi.by_ref() {
                    if seen.insert(m.id.clone()) {
                        out.push(m);
                        break;
                    }
                }
            }
            if out.len() >= 60 {
                break;
            }
        }
        out
    }

    fn load_home(self: &Rc<Self>) {
        let db = &self.svc.db;
        let recent = db.recent(10).unwrap_or_default();
        let most = db.most_played(10).unwrap_or_default();
        let mut shelves = Vec::new();
        let mixes = self.mix_cards();
        if !mixes.is_empty() {
            shelves.push(ShelfDef { title: tr("Your mixes", "I tuoi mix").into(), data: ShelfData::Cards(mixes) });
        }
        if !recent.is_empty() {
            shelves.push(ShelfDef { title: tr("Recently played", "Ascoltati di recente").into(), data: ShelfData::Tracks("home:recent".into(), recent) });
        }
        if most.len() >= 3 {
            shelves.push(ShelfDef { title: tr("Your most played", "I tuoi più ascoltati").into(), data: ShelfData::Tracks("home:most".into(), most) });
        }
        // da YouTube Music (una volta caricato esplora)
        {
            let st = self.st.borrow();
            for s in &st.explore_shelves {
                if s.title == tr("New releases", "Nuove uscite") || s.title == tr("Top songs", "Top brani") {
                    let mut s = s.clone();
                    if let ShelfData::Tracks(_, t) = &s.data {
                        s.data = ShelfData::Tracks("home:top".into(), t.clone());
                    }
                    shelves.push(s);
                }
            }
        }
        self.st.borrow_mut().home_shelves = shelves;
        self.render_playlists();
        self.render_home();
        if !self.st.borrow().explore_loaded {
            self.fetch_explore();
        }
    }

    fn render_home(self: &Rc<Self>) {
        if self.win.borrow().is_none() {
            return;
        }
        let defs = self.st.borrow().home_shelves.clone();
        let m = self.shelf_models(&defs);
        self.with_app(|a| a.set_home_shelves(m));
    }

    fn fetch_explore(self: &Rc<Self>) {
        {
            let mut st = self.st.borrow_mut();
            if st.explore_loading {
                return;
            }
            st.explore_loading = true;
        }
        self.with_app(|a| a.set_explore_loading(true));
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let ex = svc.yt.explore().await;
            ui(move |c| {
                let mut shelves = Vec::new();
                if !ex.moods.is_empty() {
                    shelves.push(ShelfDef { title: tr("Moods & moments", "Mood e momenti").into(), data: ShelfData::Genres(ex.moods) });
                }
                if !ex.top_tracks.is_empty() {
                    shelves.push(ShelfDef { title: tr("Top songs", "Top brani").into(), data: ShelfData::Tracks("explore:top".into(), ex.top_tracks) });
                }
                if !ex.new_albums.is_empty() {
                    shelves.push(ShelfDef { title: tr("New releases", "Nuove uscite").into(), data: ShelfData::Cards(ex.new_albums) });
                }
                if !ex.trending.is_empty() {
                    shelves.push(ShelfDef { title: tr("Trending", "In tendenza").into(), data: ShelfData::Tracks("explore:trend".into(), ex.trending) });
                }
                if !ex.chart_playlists.is_empty() {
                    shelves.push(ShelfDef { title: tr("Charts", "Classifiche").into(), data: ShelfData::Cards(ex.chart_playlists) });
                }
                if !ex.genres.is_empty() {
                    shelves.push(ShelfDef { title: tr("Genres", "Generi").into(), data: ShelfData::Genres(ex.genres) });
                }
                let ok = !shelves.is_empty();
                {
                    let mut st = c.st.borrow_mut();
                    st.explore_loading = false;
                    st.explore_loaded = ok;
                    st.explore_shelves = shelves;
                }
                c.with_app(|a| a.set_explore_loading(false));
                c.render_explore();
                let on_home = c.st.borrow().nav == Nav::Page(0);
                if on_home {
                    c.load_home();
                }
            });
        });
    }

    fn load_explore(self: &Rc<Self>) {
        if !self.st.borrow().explore_loaded {
            self.fetch_explore();
        }
        self.render_explore();
    }

    fn render_explore(self: &Rc<Self>) {
        if self.win.borrow().is_none() {
            return;
        }
        let defs = self.st.borrow().explore_shelves.clone();
        let m = self.shelf_models(&defs);
        let loading = self.st.borrow().explore_loading;
        self.with_app(|a| {
            a.set_explore_shelves(m);
            a.set_explore_loading(loading);
        });
    }

    // -----------------------------------------------------------------------
    // Ricerca
    // -----------------------------------------------------------------------

    fn query_edited(self: &Rc<Self>, q: String) {
        self.st.borrow_mut().query = q.clone();
        if self.st.borrow().nav != Nav::Page(1) {
            self.go(Nav::Page(1));
        }
        if q.trim().is_empty() {
            self.st.borrow_mut().query_timer = None;
            self.render_search();
            return;
        }
        // ricerca mentre scrivi (con attesa di 350 ms)
        let t = slint::Timer::default();
        t.start(slint::TimerMode::SingleShot, Duration::from_millis(350), move || {
            ui(move |c| {
                let q = c.st.borrow().query.clone();
                c.run_search(q, false);
            })
        });
        self.st.borrow_mut().query_timer = Some(t);
    }

    fn search_now(self: &Rc<Self>, q: String) {
        self.st.borrow_mut().query_timer = None;
        self.st.borrow_mut().query = q.clone();
        if self.st.borrow().nav != Nav::Page(1) {
            self.go(Nav::Page(1));
        }
        self.svc.db.add_search(&q);
        self.run_search(q, true);
    }

    fn set_search_tab(self: &Rc<Self>, t: i32) {
        self.st.borrow_mut().search_tab = t;
        self.with_app(|a| a.set_search_tab(t));
        let q = self.st.borrow().query.clone();
        if !q.trim().is_empty() {
            self.run_search(q, false);
        }
    }

    fn run_search(self: &Rc<Self>, q: String, _explicit: bool) {
        let q = q.trim().to_string();
        if q.is_empty() {
            return;
        }
        let tab = self.st.borrow().search_tab;
        let cached = self.st.borrow().search_cache.get(&(q.to_lowercase(), tab)).cloned();
        if let Some((tracks, cards, msg)) = cached {
            {
                let mut st = self.st.borrow_mut();
                st.lists.insert("search".into(), tracks);
                st.search_cards = cards;
                st.search_msg = msg;
                st.search_loading = false;
            }
            self.render_search();
            return;
        }
        let tok = {
            let mut st = self.st.borrow_mut();
            st.search_gen += 1;
            st.search_loading = true;
            st.search_msg.clear();
            st.search_gen
        };
        self.with_app(|a| a.set_search_loading(true));
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let (tracks, cards, err): (Vec<Track>, Vec<Card>, Option<String>) = match tab {
                0 => match svc.yt.search_tracks(&q).await {
                    Ok(t) => (t, vec![], None),
                    Err(e) => (vec![], vec![], Some(e.to_string())),
                },
                4 => match svc.yt.search_videos(&q).await {
                    Ok(t) => (t, vec![], None),
                    Err(e) => (vec![], vec![], Some(e.to_string())),
                },
                1 => match svc.yt.search_albums(&q).await {
                    Ok(c) => (vec![], c, None),
                    Err(e) => (vec![], vec![], Some(e.to_string())),
                },
                2 => match svc.yt.search_artists(&q).await {
                    Ok(c) => (vec![], c, None),
                    Err(e) => (vec![], vec![], Some(e.to_string())),
                },
                _ => match svc.yt.search_playlists(&q).await {
                    Ok(c) => (vec![], c, None),
                    Err(e) => (vec![], vec![], Some(e.to_string())),
                },
            };
            ui(move |c| {
                if c.st.borrow().search_gen != tok {
                    return;
                }
                let empty = tracks.is_empty() && cards.is_empty();
                let msg = if empty {
                    match err {
                        Some(e) if !e.contains("nessun") => tf!("Connection problem: {e}", "Problema di connessione: {e}"),
                        _ => tf!("No results for \"{q}\". Try another tab or different words.", "Nessun risultato per \"{q}\". Prova un'altra scheda o parole diverse."),
                    }
                } else {
                    String::new()
                };
                {
                    let mut st = c.st.borrow_mut();
                    st.search_loading = false;
                    st.search_msg = msg.clone();
                    st.lists.insert("search".into(), tracks.clone());
                    st.search_cards = cards.clone();
                    if !empty {
                        st.search_cache.insert((q.to_lowercase(), tab), (tracks, cards, msg));
                        if st.search_cache.len() > 40 {
                            st.search_cache.clear();
                        }
                    }
                }
                c.render_search();
                let found = c.st.borrow().lists.get("search").cloned().unwrap_or_default();
                c.enrich_years(&found);
            });
        });
    }

    fn render_search(self: &Rc<Self>) {
        if self.win.borrow().is_none() {
            return;
        }
        let (tracks, cards, loading, msg, query) = {
            let st = self.st.borrow();
            (st.lists.get("search").cloned().unwrap_or_default(), st.search_cards.clone(), st.search_loading, st.search_msg.clone(), st.query.clone())
        };
        let tm = self.track_model(&tracks, false);
        let cm = self.card_model(&cards);
        self.with_app(|a| {
            a.set_search_tracks(ModelRc::from(tm.clone()));
            a.set_search_cards(ModelRc::from(cm.clone()));
            a.set_search_loading(loading && !query.is_empty());
            a.set_search_message(ss(msg));
        });
        let mut st = self.st.borrow_mut();
        st.models.search_tracks = Some(tm);
        st.models.search_cards = Some(cm);
    }

    // -----------------------------------------------------------------------
    // Dettaglio
    // -----------------------------------------------------------------------

    fn load_detail(self: &Rc<Self>, kind: CardKind, id: String) {
        // pagina nuova: la ricerca dentro la playlist di prima non vale più
        self.st.borrow_mut().filter.clear();
        self.with_app(|a| {
            a.set_d_filter(ss(""));
            a.set_d_searching(false);
            a.set_confirm_delete(false);
        });
        self.load_detail_keep(kind, id);
    }

    fn load_detail_keep(self: &Rc<Self>, kind: CardKind, id: String) {
        let tok = {
            let mut st = self.st.borrow_mut();
            st.detail_gen += 1;
            st.detail_gen
        };
        let base = DetailView {
            kind,
            id: id.clone(),
            title: String::new(),
            subtitle: String::new(),
            thumb: String::new(),
            round: kind == CardKind::Artist,
            tracks: vec![],
            shelves: vec![],
            loading: true,
            error: String::new(),
            tint: 0,
            mosaic: vec![],
        };
        match kind {
            CardKind::Liked => {
                let t = self.svc.db.liked_tracks().unwrap_or_default();
                let n = t.len();
                let total: u64 = t.iter().map(|x| x.duration as u64).sum();
                let mosaic = distinct_thumbs(&t);
                self.set_detail(DetailView { title: tr("Favorites", "Preferiti").into(), subtitle: tf!("{n} songs · {}", "{n} brani · {}", fmt_total(total)), tracks: t, loading: false, tint: 0, mosaic, ..base });
                return;
            }
            CardKind::Downloads => {
                let t = self.svc.db.downloaded_tracks().unwrap_or_default();
                let n = t.len();
                let mosaic = distinct_thumbs(&t);
                self.set_detail(DetailView { title: tr("Downloaded", "Scaricati").into(), subtitle: tf!("{n} songs · available offline", "{n} brani · disponibili offline"), tracks: t, loading: false, tint: 0, mosaic, ..base });
                return;
            }
            CardKind::LocalPlaylist => {
                let pid: i64 = id.parse().unwrap_or(0);
                let t = self.svc.db.playlist_tracks(pid).unwrap_or_default();
                let name = self.svc.db.playlist_name(pid).unwrap_or_else(|| "Playlist".into());
                let total: u64 = t.iter().map(|x| x.duration as u64).sum();
                let mosaic: Vec<String> = {
                    let mut seen = Vec::new();
                    for x in &t {
                        if !x.thumb.is_empty() && !seen.contains(&x.thumb) {
                            seen.push(x.thumb.clone());
                        }
                        if seen.len() == 4 {
                            break;
                        }
                    }
                    seen
                };
                self.set_detail(DetailView { title: name, subtitle: tf!("Your playlist · {} songs · {}", "La tua playlist · {} brani · {}", t.len(), fmt_total(total)), tracks: t, loading: false, mosaic, ..base });
                return;
            }
            CardKind::Mix => {
                let Some((_, title, sub, seed, mine)) = self.mix_defs().into_iter().find(|m| m.0 == id) else {
                    self.set_detail(DetailView { loading: false, error: tr("This mix is no longer available.", "Questo mix non è più disponibile.").into(), ..base });
                    return;
                };
                self.set_detail(DetailView { title: title.clone(), subtitle: sub.clone(), thumb: seed.thumb_big(), ..base.clone() });
                let svc = self.svc.clone();
                let rs = self.st.borrow_mut().rng.next();
                self.rt.spawn(async move {
                    let radio = svc.yt.radio(&seed.id).await.unwrap_or_default();
                    let tracks = Ctl::blend(&seed, radio, &mine, rs);
                    ui(move |c| {
                        if c.st.borrow().detail_gen != tok {
                            return;
                        }
                        let n = tracks.len();
                        c.set_detail(DetailView { title, subtitle: tf!("{sub} · {n} songs", "{sub} · {n} brani"), thumb: seed.thumb_big(), tracks, loading: false, ..base });
                    });
                });
                return;
            }
            _ => {}
        }
        self.set_detail(base);
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let res: anyhow::Result<DetailView> = async {
                Ok(match kind {
                    CardKind::Album => {
                        let a = svc.yt.album(&id).await?;
                        DetailView { kind, id: id.clone(), title: a.title, subtitle: a.subtitle, thumb: a.thumb, round: false, tracks: a.tracks, shelves: vec![], loading: false, error: String::new(), tint: 0, mosaic: vec![] }
                    }
                    CardKind::Artist => {
                        let a = svc.yt.artist(&id).await?;
                        let mut shelves = Vec::new();
                        if !a.albums.is_empty() {
                            shelves.push(ShelfDef { title: tr("Albums", "Album").into(), data: ShelfData::Cards(a.albums) });
                        }
                        if !a.singles.is_empty() {
                            shelves.push(ShelfDef { title: tr("Singles & EPs", "Singoli ed EP").into(), data: ShelfData::Cards(a.singles) });
                        }
                        if !a.playlists.is_empty() {
                            shelves.push(ShelfDef { title: tr("Playlists", "Playlist").into(), data: ShelfData::Cards(a.playlists) });
                        }
                        if !a.similar.is_empty() {
                            shelves.push(ShelfDef { title: tr("Similar artists", "Artisti simili").into(), data: ShelfData::Cards(a.similar) });
                        }
                        DetailView { kind, id: id.clone(), title: a.name, subtitle: a.subtitle, thumb: a.thumb, round: true, tracks: a.tracks, shelves, loading: false, error: String::new(), tint: 0, mosaic: vec![] }
                    }
                    CardKind::Playlist => {
                        let p = svc.yt.playlist(&id).await?;
                        DetailView { kind, id: id.clone(), title: p.title, subtitle: p.subtitle, thumb: p.thumb, round: false, tracks: p.tracks, shelves: vec![], loading: false, error: String::new(), tint: 0, mosaic: vec![] }
                    }
                    CardKind::Genre => {
                        let (name, secs) = svc.yt.genre(&id).await?;
                        let shelves = secs.into_iter().map(|s| ShelfDef { title: s.title, data: ShelfData::Cards(s.cards) }).collect();
                        DetailView { kind, id: id.clone(), title: name, subtitle: tr("Playlists picked by YouTube Music", "Playlist scelte da YouTube Music").into(), thumb: String::new(), round: false, tracks: vec![], shelves, loading: false, error: String::new(), tint: 0, mosaic: vec![] }
                    }
                    _ => anyhow::bail!("tipo non supportato"),
                })
            }
            .await;
            ui(move |c| {
                if c.st.borrow().detail_gen != tok {
                    return;
                }
                match res {
                    Ok(d) => c.set_detail(d),
                    Err(e) => {
                        let mut d = c.st.borrow().detail.clone().unwrap();
                        d.loading = false;
                        d.error = tf!("Couldn't load this page ({e}).", "Non sono riuscito a caricare questa pagina ({e}).");
                        c.set_detail(d);
                    }
                }
            });
        });
    }

    fn set_detail(self: &Rc<Self>, d: DetailView) {
        self.enrich_years(&d.tracks);
        self.st.borrow_mut().detail = Some(d);
        self.render_detail();
    }

    fn render_detail(self: &Rc<Self>) {
        if self.win.borrow().is_none() {
            return;
        }
        let Some(d) = self.st.borrow().detail.clone() else { return };
        self.st.borrow_mut().lists.insert("detail".into(), d.tracks.clone());
        let numbered = matches!(d.kind, CardKind::Album);
        let numbered = numbered || matches!(d.kind, CardKind::LocalPlaylist | CardKind::Playlist | CardKind::Liked);
        let filter = self.st.borrow().filter.clone();
        let tm = if filter.is_empty() {
            self.track_model(&d.tracks, numbered)
        } else {
            let (nums, found): (Vec<i32>, Vec<Track>) =
                d.tracks.iter().enumerate().filter(|(_, t)| matches_filter(t, &filter)).map(|(i, t)| (i as i32 + 1, t.clone())).unzip();
            let m = self.track_model(&found, numbered);
            // il numero resta quello che il brano ha nella playlist
            for (i, n) in nums.into_iter().enumerate().filter(|_| numbered) {
                if let Some(mut r) = m.row_data(i) {
                    r.num = n;
                    m.set_row_data(i, r);
                }
            }
            self.st.borrow_mut().lists.insert("dfilter".into(), found);
            m
        };
        let shelves: Vec<ShelfDef> = d
            .shelves
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let mut s = s.clone();
                if let ShelfData::Tracks(_, t) = &s.data {
                    s.data = ShelfData::Tracks(format!("dshelf:{i}"), t.clone());
                }
                s
            })
            .collect();
        let sm = self.shelf_models(&shelves);
        self.with_app(|a| {
            a.set_d_kind(ss(d.kind.as_str()));
            a.set_d_tracks(ModelRc::from(tm.clone()));
            a.set_d_count(d.tracks.len() as i32);
            a.set_d_shelves(sm);
            a.set_d_loading(d.loading);
            a.set_d_error(ss(&d.error));
            a.set_d_editable(d.kind == CardKind::LocalPlaylist);
        });
        self.st.borrow_mut().models.d_tracks = Some(tm);
        self.render_detail_header();
    }

    /// Cerca dentro la playlist aperta (titolo, artisti, album).
    fn filter_detail(self: &Rc<Self>, q: &str) {
        self.st.borrow_mut().filter = q.trim().to_string();
        self.render_detail();
    }

    fn render_detail_header(self: &Rc<Self>) {
        let Some(d) = self.st.borrow().detail.clone() else { return };
        let img = if d.thumb.is_empty() { None } else { self.image(&d.thumb, SZ_BIG) };
        let mosaic: Vec<Image> = d.mosaic.iter().filter_map(|u| self.image(u, SZ_CARD)).collect();
        let mosaic = if mosaic.len() >= 4 {
            mosaic[..4].to_vec()
        } else if !mosaic.is_empty() && mosaic.len() == d.mosaic.len() {
            mosaic[..1].to_vec()
        } else {
            vec![]
        };
        let tint = if d.tint == 0 { ACCENTS[self.accent_index()].3 } else { d.tint };
        self.with_app(|a| {
            a.set_d_title(ss(&d.title));
            a.set_d_subtitle(ss(&d.subtitle));
            a.set_d_round(d.round);
            a.set_d_has_cover(img.is_some());
            a.set_d_cover(img.unwrap_or_default());
            a.set_d_mosaic(ModelRc::new(VecModel::from(mosaic)));
            a.set_d_tint(rgb(tint));
        });
    }

    fn play_detail(self: &Rc<Self>, shuffle: bool) {
        let n = self.st.borrow().lists.get("detail").map(|l| l.len()).unwrap_or(0);
        if n == 0 {
            return;
        }
        if shuffle {
            let i = (self.st.borrow_mut().rng.next() % n as u64) as usize;
            self.set_shuffle(true);
            self.play_in("detail", i);
        } else {
            self.set_shuffle(false);
            self.play_in("detail", 0);
        }
    }

    fn play_card(self: &Rc<Self>, kind: &str, id: &str) {
        let Some(k) = CardKind::parse(kind) else { return };
        let local = match k {
            CardKind::Liked => Some((self.svc.db.liked_tracks().unwrap_or_default(), "Preferiti".to_string())),
            CardKind::Downloads => Some((self.svc.db.downloaded_tracks().unwrap_or_default(), "Scaricati".to_string())),
            CardKind::LocalPlaylist => {
                let pid: i64 = id.parse().unwrap_or(0);
                Some((self.svc.db.playlist_tracks(pid).unwrap_or_default(), self.svc.db.playlist_name(pid).unwrap_or_default()))
            }
            _ => None,
        };
        if k == CardKind::Mix {
            let Some((_, title, _, seed, mine)) = self.mix_defs().into_iter().find(|m| m.0 == id) else { return };
            self.toast(tr("Starting…", "Avvio…"));
            let svc = self.svc.clone();
            let rs = self.st.borrow_mut().rng.next();
            self.rt.spawn(async move {
                let radio = svc.yt.radio(&seed.id).await.unwrap_or_default();
                let tracks = Ctl::blend(&seed, radio, &mine, rs);
                ui(move |c| c.play_tracks(tracks, 0, title));
            });
            return;
        }
        if let Some((tracks, name)) = local {
            if tracks.is_empty() {
                self.toast(tr("The playlist is empty", "La playlist è vuota"));
                return;
            }
            self.play_tracks(tracks, 0, name);
            return;
        }
        let svc = self.svc.clone();
        let id = id.to_string();
        self.toast(tr("Starting…", "Avvio…"));
        self.rt.spawn(async move {
            let r: anyhow::Result<(Vec<Track>, String)> = async {
                Ok(match k {
                    CardKind::Album => {
                        let a = svc.yt.album(&id).await?;
                        (a.tracks, a.title)
                    }
                    CardKind::Playlist => {
                        let p = svc.yt.playlist(&id).await?;
                        (p.tracks, p.title)
                    }
                    _ => anyhow::bail!("non riproducibile"),
                })
            }
            .await;
            ui(move |c| match r {
                Ok((t, name)) if !t.is_empty() => c.play_tracks(t, 0, name),
                _ => c.toast(tr("Couldn't start it", "Non sono riuscito ad avviarla")),
            });
        });
    }

    // -----------------------------------------------------------------------
    // Libreria: preferiti e playlist
    // -----------------------------------------------------------------------

    fn find_track(&self, id: &str) -> Option<Track> {
        let st = self.st.borrow();
        st.reg.get(id).cloned().or_else(|| st.cur.as_ref().filter(|t| t.id == id).cloned()).or_else(|| st.queue.iter().find(|t| t.id == id).cloned())
    }

    fn toggle_like(self: &Rc<Self>, id: &str) {
        let Some(t) = self.find_track(id) else { return };
        let liked = !self.st.borrow().liked.contains(id);
        if self.svc.db.set_liked(&t, liked).is_ok() {
            if liked {
                self.st.borrow_mut().liked.insert(id.to_string());
                self.toast(tr("Added to Favorites", "Aggiunto ai Preferiti"));
            } else {
                self.st.borrow_mut().liked.remove(id);
                self.toast(tr("Removed from Favorites", "Rimosso dai Preferiti"));
            }
        }
        self.refresh_flags();
        self.render_playlists();
        let on_liked = matches!(self.st.borrow().detail.as_ref().map(|d| d.kind), Some(CardKind::Liked)) && matches!(self.st.borrow().nav, Nav::Detail(..));
        if on_liked && !liked {
            self.load_detail(CardKind::Liked, "liked".into());
        }
    }

    fn add_to_playlist(self: &Rc<Self>, id: &str, pl: i64) {
        let Some(t) = self.find_track(id) else { return };
        let name = self.svc.db.playlist_name(pl).unwrap_or_default();
        match self.svc.db.add_to_playlist(pl, &t) {
            Ok(true) => self.toast(tf!("Added to {name}", "Aggiunto a {name}")),
            Ok(false) => self.toast(tf!("Already in {name}", "Già presente in {name}")),
            Err(_) => self.toast(tr("Error", "Errore")),
        }
        self.render_playlists();
        self.reload_local_detail(pl);
    }

    fn reload_local_detail(self: &Rc<Self>, pl: i64) {
        let is_it = matches!(&self.st.borrow().nav, Nav::Detail(CardKind::LocalPlaylist, i) if i == &pl.to_string());
        if is_it {
            self.load_detail_keep(CardKind::LocalPlaylist, pl.to_string());
        }
    }

    fn new_playlist(self: &Rc<Self>, id: &str, name: &str) {
        let name = name.trim();
        let name = if name.is_empty() { tr("My playlist", "La mia playlist") } else { name };
        let Ok(pl) = self.svc.db.create_playlist(name) else { return };
        if !id.is_empty() {
            if let Some(t) = self.find_track(id) {
                let _ = self.svc.db.add_to_playlist(pl, &t);
            }
            self.toast(tf!("Created \"{name}\" with the song", "Creata \"{name}\" con il brano"));
        } else {
            self.toast(tf!("Created \"{name}\"", "Creata \"{name}\""));
            self.go(Nav::Detail(CardKind::LocalPlaylist, pl.to_string()));
        }
        self.render_playlists();
    }

    fn current_local_playlist(&self) -> Option<i64> {
        match &self.st.borrow().nav {
            Nav::Detail(CardKind::LocalPlaylist, id) => id.parse().ok(),
            _ => None,
        }
    }

    fn remove_from_playlist(self: &Rc<Self>, id: &str) {
        if let Some(pl) = self.current_local_playlist() {
            let _ = self.svc.db.remove_from_playlist(pl, id);
            self.toast(tr("Removed from the playlist", "Rimosso dalla playlist"));
            self.reload_local_detail(pl);
            self.render_playlists();
        }
    }

    fn rename_playlist(self: &Rc<Self>, name: &str) {
        if let Some(pl) = self.current_local_playlist() {
            let name = name.trim();
            if !name.is_empty() {
                let _ = self.svc.db.rename_playlist(pl, name);
                self.reload_local_detail(pl);
                self.render_playlists();
            }
        }
    }

    fn delete_playlist(self: &Rc<Self>) {
        if let Some(pl) = self.current_local_playlist() {
            let _ = self.svc.db.delete_playlist(pl);
            self.toast(tr("Playlist deleted", "Playlist eliminata"));
            self.render_playlists();
            self.back();
        }
    }

    fn duplicate_playlist(self: &Rc<Self>) {
        let Some(pl) = self.current_local_playlist() else { return };
        let Some(name) = self.svc.db.playlist_name(pl) else { return };
        let taken: Vec<String> = self.svc.db.playlists().unwrap_or_default().into_iter().map(|p| p.name).collect();
        let name = copy_name(&name, tr("copy", "copia"), &taken);
        match self.svc.db.duplicate_playlist(pl, &name) {
            Ok(new) => {
                self.render_playlists();
                self.go(Nav::Detail(CardKind::LocalPlaylist, new.to_string()));
                self.toast(tf!("Created \"{name}\"", "Creata \"{name}\""));
            }
            Err(e) => {
                log::warn!("copia playlist: {e}");
                self.toast(tr("Error", "Errore"));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Backup (telefono): il file lo sceglie l'utente col selettore di Android
    // -----------------------------------------------------------------------

    fn backup_file(&self) -> PathBuf {
        self.svc.data_dir.join("drewzer-backup.json")
    }

    fn backup_save(self: &Rc<Self>) {
        let r = self.svc.db.export_backup().and_then(|t| Ok(std::fs::write(self.backup_file(), t)?));
        if let Err(e) = r {
            log::warn!("backup: {e}");
            self.toast(tr("Backup failed", "Backup non riuscito"));
            return;
        }
        #[cfg(target_os = "android")]
        crate::phone::backup(true, &self.backup_file());
        #[cfg(not(target_os = "android"))]
        self.backup_done(true);
    }

    fn backup_done(self: &Rc<Self>, ok: bool) {
        self.toast(if ok { tr("Backup saved", "Backup salvato") } else { tr("Backup failed", "Backup non riuscito") });
    }

    fn backup_restore(self: &Rc<Self>) {
        #[cfg(target_os = "android")]
        crate::phone::backup(false, &self.backup_file());
        #[cfg(not(target_os = "android"))]
        self.restore_backup();
    }

    /// Il file scelto è stato copiato in `backup_file`: unisce i dati a quelli presenti.
    fn restore_backup(self: &Rc<Self>) {
        let r = std::fs::read_to_string(self.backup_file()).map_err(anyhow::Error::from).and_then(|t| self.svc.db.import_backup(&t));
        let _ = std::fs::remove_file(self.backup_file());
        match r {
            Ok((p, l)) => {
                let liked = self.svc.db.liked_ids();
                self.st.borrow_mut().liked = liked;
                self.refresh_flags();
                self.render_playlists();
                self.toast(tf!("Restored: {p} playlists, {l} favorites", "Ripristinati: {p} playlist, {l} preferiti"));
            }
            Err(e) => {
                log::warn!("ripristino: {e}");
                self.toast(tr("This isn't a Drewzer backup", "Questo file non è un backup di Drewzer"));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Sessione (telefono): Android può chiudere l'app quando vuole; riaprendola si ritrovano
    // brano, coda e punto in cui si era, in pausa.
    // -----------------------------------------------------------------------

    fn save_session(&self) {
        if !self.phone {
            return;
        }
        let st = self.st.borrow();
        if st.cur.is_none() || st.queue.is_empty() {
            return;
        }
        let list = |v: &[Track]| v.iter().map(crate::db::track_json).collect::<Vec<_>>();
        let v = serde_json::json!({"queue": list(&st.queue), "qpos": st.qpos, "context": st.context});
        self.svc.db.set_setting("session", &v.to_string());
        self.svc.db.set_setting("session_pos", &format!("{:.1}", st.position));
    }

    fn save_session_pos(&self) {
        if self.phone {
            let pos = self.st.borrow().position;
            self.st.borrow_mut().pos_saved = std::time::Instant::now();
            self.svc.db.set_setting("session_pos", &format!("{pos:.1}"));
        }
    }

    fn restore_session(self: &Rc<Self>) {
        let db = &self.svc.db;
        let Some(v) = db.get_setting("session").and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return };
        let queue: Vec<Track> = v["queue"].as_array().into_iter().flatten().filter_map(crate::db::track_from_json).collect();
        let qpos = v["qpos"].as_u64().unwrap_or(0) as usize;
        let Some(t) = queue.get(qpos).cloned() else { return };
        let pos: f64 = db.get_setting("session_pos").and_then(|p| p.parse().ok()).unwrap_or(0.0);
        self.register(&queue);
        let key = self.new_key();
        {
            let mut st = self.st.borrow_mut();
            st.original = queue.clone();
            st.queue = queue;
            st.qpos = qpos;
            st.context = v["context"].as_str().unwrap_or("").to_string();
            st.cur_key = key;
            st.duration = t.duration as f64;
            st.position = if st.duration > 0.0 && pos > st.duration - 2.0 { 0.0 } else { pos.max(0.0) };
            st.cur = Some(t.clone());
            st.playing = false;
        }
        // l'audio si carica solo premendo play (vedi play_pause)
        self.render_now_playing();
        self.render_queue();
        self.refresh_flags();
        self.fetch_lyrics(&t);
    }

    fn go_album(self: &Rc<Self>, id: &str) {
        let Some(t) = self.find_track(id) else { return };
        match t.album_id {
            Some(a) => self.go(Nav::Detail(CardKind::Album, a)),
            None => self.toast(tr("Album not available", "Album non disponibile")),
        }
    }

    fn go_artist(self: &Rc<Self>, id: &str) {
        let Some(t) = self.find_track(id) else { return };
        if let Some(a) = t.artist_id.clone() {
            self.go(Nav::Detail(CardKind::Artist, a));
            return;
        }
        // nessun id: cerca l'artista per nome
        let name = t.artists.split(',').next().unwrap_or("").trim().to_string();
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let r = svc.yt.search_artists(&name).await;
            ui(move |c| match r.ok().and_then(|v| v.into_iter().next()) {
                Some(a) => c.go(Nav::Detail(CardKind::Artist, a.id)),
                None => c.toast(tr("Artist not found", "Artista non trovato")),
            });
        });
    }

    // -----------------------------------------------------------------------
    // Coda e riproduzione
    // -----------------------------------------------------------------------

    fn list_context_name(&self, list: &str) -> String {
        let st = self.st.borrow();
        if list == "search" {
            tf!("Search \"{}\"", "Ricerca \"{}\"", st.query)
        } else if list == "detail" || list.starts_with("dshelf:") {
            st.detail.as_ref().map(|d| d.title.clone()).unwrap_or_default()
        } else if list == "home:recent" {
            tr("Recently played", "Ascoltati di recente").into()
        } else if list == "home:most" {
            tr("Your most played", "I tuoi più ascoltati").into()
        } else if list == "home:top" || list == "explore:top" {
            tr("Top songs", "Top brani").into()
        } else if list == "explore:trend" {
            tr("Trending", "In tendenza").into()
        } else {
            String::new()
        }
    }

    fn play_in(self: &Rc<Self>, list: &str, idx: usize) {
        if list == "queue" {
            self.jump_queue(idx);
            return;
        }
        if list == "dfilter" {
            // brano trovato cercando nella playlist: suona tutta la playlist a partire da lì
            let st = self.st.borrow();
            let id = st.lists.get("dfilter").and_then(|l| l.get(idx)).map(|t| t.id.clone());
            let i = st.lists.get("detail").and_then(|l| l.iter().position(|t| Some(&t.id) == id.as_ref()));
            drop(st);
            if let Some(i) = i {
                self.play_in("detail", i);
            }
            return;
        }
        let tracks = self.st.borrow().lists.get(list).cloned().unwrap_or_default();
        if idx >= tracks.len() {
            return;
        }
        // un singolo brano cercato: coda = quel brano (poi "Quando finisce" decide)
        let (tracks, idx) = if list == "search" { (vec![tracks[idx].clone()], 0) } else { (tracks, idx) };
        let name = self.list_context_name(list);
        self.play_tracks(tracks, idx, name);
    }

    fn play_tracks(self: &Rc<Self>, tracks: Vec<Track>, idx: usize, context: String) {
        self.register(&tracks);
        {
            let mut st = self.st.borrow_mut();
            st.original = tracks.clone();
            let mut q = tracks;
            let mut pos = idx;
            if st.shuffle && q.len() > 1 {
                let first = q.remove(idx);
                st.rng.shuffle(&mut q);
                q.insert(0, first);
                pos = 0;
            }
            st.queue = q;
            st.qpos = pos;
            st.context = context;
            st.radio_for.clear();
            st.errors_in_row = 0;
        }
        self.start_current(true);
    }

    fn new_key(&self) -> u64 {
        let mut st = self.st.borrow_mut();
        st.key_seq += 1;
        st.key_seq
    }

    /// Avvia il brano in st.queue[st.qpos] (non gapless).
    fn start_current(self: &Rc<Self>, autoplay: bool) {
        let Some(t) = ({
            let st = self.st.borrow();
            st.queue.get(st.qpos).cloned()
        }) else {
            return;
        };
        let key = self.new_key();
        {
            let mut st = self.st.borrow_mut();
            st.cur_key = key;
            st.cur = Some(t.clone());
            st.pending = None;
            st.position = 0.0;
            st.duration = t.duration as f64;
            st.waveform.clear();
            st.lyric_index = -1;
            // ferma tutti i download dati al motore (anche il brano gapless in attesa):
            // un buffer abbandonato non deve mai tenere bloccato il motore
            for b in st.cur_buf.drain(..) {
                b.cancel();
            }
            st.playing = autoplay;
        }
        let _ = self.svc.db.add_history(&t);
        self.save_session();
        self.with_app(|a| a.set_buffering(true));
        self.render_now_playing();
        self.render_queue();
        self.refresh_flags();
        self.update_tray();
        self.enrich_years(std::slice::from_ref(&t));
        self.fetch_lyrics(&t);
        self.maybe_fetch_radio();

        if autoplay {
            self.eng.play();
        } else {
            self.eng.pause();
        }
        self.open_source(t, key, false, 0.0);
    }

    /// Trova la sorgente (download, cache, prefetch o rete) e la passa al motore.
    fn open_source(self: &Rc<Self>, t: Track, key: u64, gapless: bool, start: f64) {
        // 1) scaricato / cache su disco
        let local = self.svc.db.download_path(&t.id).map(PathBuf::from).filter(|p| p.exists()).or_else(|| {
            let p = self.svc.audio_dir.join(format!("{}.m4a", t.id));
            p.exists().then_some(p)
        });
        if let Some(p) = local {
            self.eng.load(key, Source::File(p.clone()), start, gapless);
            self.compute_waveform_file(t.id.clone(), p);
            return;
        }
        // 2) prefetch già pronto
        let pre = {
            let mut st = self.st.borrow_mut();
            match &st.prefetch {
                // il segnaposto (già annullato) vuol dire "prefetch in corso": non usarlo
                Some((id, b)) if id == &t.id && !b.is_cancelled() => st.prefetch.take().map(|x| x.1),
                Some((id, _)) if id == &t.id => {
                    st.prefetch = None;
                    None
                }
                _ => None,
            }
        };
        if let Some(buf) = pre {
            self.st.borrow_mut().cur_buf.push(buf.clone());
            self.eng.load(key, Source::Stream(buf.clone()), start, gapless);
            self.watch_buffer(t.id.clone(), buf);
            return;
        }
        // 3) rete
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            match svc.yt.stream(&t.id).await {
                Ok(info) => {
                    let buf = StreamBuf::new(info.size);
                    let b2 = buf.clone();
                    let (id, inf) = (t.id.clone(), info.clone());
                    let svc2 = svc.clone();
                    tokio::spawn(async move { svc2.yt.inner.fill(&id, &inf, b2).await });
                    ui(move |c| {
                        let still = c.st.borrow().cur_key == key || c.st.borrow().pending.as_ref().map(|p| p.key) == Some(key);
                        if !still {
                            buf.cancel();
                            return;
                        }
                        if info.duration > 0 {
                            let mut st = c.st.borrow_mut();
                            if st.cur_key == key && st.duration <= 0.0 {
                                st.duration = info.duration as f64;
                            }
                        }
                        c.st.borrow_mut().cur_buf.push(buf.clone());
                        c.eng.load(key, Source::Stream(buf.clone()), start, gapless);
                        c.watch_buffer(t.id.clone(), buf);
                    });
                }
                Err(e) => {
                    let msg = e.to_string();
                    ui(move |c| c.on_engine(Event::Error { key, msg }));
                }
            }
        });
    }

    /// Quando lo stream è completo: salva in cache e calcola la forma d'onda.
    fn watch_buffer(self: &Rc<Self>, id: String, buf: Arc<StreamBuf>) {
        let dir = self.svc.audio_dir.clone();
        std::thread::spawn(move || {
            loop {
                if buf.is_cancelled() || buf.error().is_some() {
                    return;
                }
                if buf.is_complete() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            // mix di ore: non riempire la cache (1.5 GB) né decodificare tutto per la forma d'onda
            if buf.is_large() {
                return;
            }
            let Some(data) = buf.snapshot() else { return };
            let tmp = dir.join(format!("{id}.part"));
            if std::fs::write(&tmp, &data).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join(format!("{id}.m4a")));
            }
            if let Some(peaks) = engine::compute_peaks(data, 120) {
                ui(move |c| c.set_waveform(&id, peaks));
            }
        });
    }

    fn compute_waveform_file(self: &Rc<Self>, id: String, p: PathBuf) {
        std::thread::spawn(move || {
            if std::fs::metadata(&p).map(|m| m.len() > crate::audio::stream::LARGE).unwrap_or(true) {
                return;
            }
            if let Ok(data) = std::fs::read(&p) {
                if let Some(peaks) = engine::compute_peaks(data, 120) {
                    ui(move |c| c.set_waveform(&id, peaks));
                }
            }
        });
    }

    fn set_waveform(self: &Rc<Self>, id: &str, peaks: Vec<f32>) {
        let is_cur = self.st.borrow().cur.as_ref().map(|t| t.id == id).unwrap_or(false);
        if is_cur {
            self.st.borrow_mut().waveform = peaks.clone();
            self.with_app(|a| a.set_waveform(ModelRc::new(VecModel::from(peaks))));
        }
    }

    fn on_engine(self: &Rc<Self>, ev: Event) {
        match ev {
            Event::Started { key } => {
                let pending = self.st.borrow().pending.as_ref().filter(|p| p.key == key).map(|p| p.qpos);
                if let Some(qpos) = pending {
                    // passaggio gapless completato: aggiorna lo stato al nuovo brano
                    let t = {
                        let mut st = self.st.borrow_mut();
                        st.pending = None;
                        st.qpos = qpos;
                        st.cur_key = key;
                        st.cur = st.queue.get(qpos).cloned();
                        st.position = 0.0;
                        st.duration = st.cur.as_ref().map(|t| t.duration as f64).unwrap_or(0.0);
                        st.waveform.clear();
                        st.lyric_index = -1;
                        st.cur.clone()
                    };
                    if let Some(t) = t {
                        let _ = self.svc.db.add_history(&t);
                        self.save_session();
                        self.render_now_playing();
                        self.render_queue();
                        self.refresh_flags();
                        self.update_tray();
                        self.fetch_lyrics(&t);
                        self.maybe_fetch_radio();
                        // forma d'onda dal file in cache se già c'è
                        let p = self.svc.audio_dir.join(format!("{}.m4a", t.id));
                        let p = self.svc.db.download_path(&t.id).map(PathBuf::from).filter(|x| x.exists()).unwrap_or(p);
                        if p.exists() {
                            self.compute_waveform_file(t.id.clone(), p);
                        }
                    }
                }
                if self.st.borrow().cur_key == key {
                    self.st.borrow_mut().errors_in_row = 0;
                    self.with_app(|a| a.set_buffering(false));
                    // l'audio parte adesso (dopo il caricamento): posizione giusta per auto/lock screen
                    self.update_tray();
                }
            }
            Event::Duration { key, secs } => {
                if self.st.borrow().cur_key == key && secs > 1.0 {
                    self.st.borrow_mut().duration = secs;
                    self.with_app(|a| {
                        a.set_duration(secs as f32);
                        a.set_dur_text(ss(fmt_duration(secs as u32)));
                    });
                    self.update_tray();
                }
            }
            Event::NearEnd { key } => {
                if self.st.borrow().cur_key == key {
                    self.queue_next_gapless();
                }
            }
            Event::Finished { key } => {
                let is_cur = self.st.borrow().cur_key == key && self.st.borrow().pending.is_none();
                if is_cur {
                    self.st.borrow_mut().playing = false;
                    self.eng.pause();
                    self.with_app(|a| {
                        a.set_playing(false);
                        a.set_buffering(false);
                    });
                    self.update_tray();
                }
            }
            Event::Error { key, msg } => {
                let is_cur = self.st.borrow().cur_key == key;
                let is_pending = self.st.borrow().pending.as_ref().map(|p| p.key) == Some(key);
                if is_pending {
                    self.st.borrow_mut().pending = None;
                    return;
                }
                if !is_cur {
                    return;
                }
                log::warn!("errore riproduzione: {msg}");
                let n = {
                    let mut st = self.st.borrow_mut();
                    st.errors_in_row += 1;
                    st.errors_in_row
                };
                self.with_app(|a| a.set_buffering(false));
                let title = self.st.borrow().cur.as_ref().map(|t| t.title.clone()).unwrap_or_default();
                self.toast(tf!("Can't play \"{title}\"", "Non riesco a riprodurre \"{title}\""));
                if n <= 3 {
                    let me = Rc::downgrade(self);
                    slint::Timer::single_shot(Duration::from_millis(900), move || {
                        if let Some(c) = me.upgrade() {
                            if c.st.borrow().cur_key == key {
                                c.next(false);
                            }
                        }
                    });
                } else {
                    self.st.borrow_mut().playing = false;
                    self.eng.pause();
                    self.with_app(|a| a.set_playing(false));
                }
            }
        }
    }

    /// Indice del prossimo brano secondo ripetizione / "quando finisce".
    fn next_index(&self, natural: bool) -> Option<usize> {
        let mut st = self.st.borrow_mut();
        let n = st.queue.len();
        if n == 0 {
            return None;
        }
        if natural && st.repeat_one {
            return Some(st.qpos);
        }
        if st.qpos + 1 < n {
            return Some(st.qpos + 1);
        }
        match st.end_mode {
            EndMode::Restart => {
                if st.shuffle && n > 2 {
                    let mut q = st.original.clone();
                    st.rng.shuffle(&mut q);
                    st.queue = q;
                }
                Some(0)
            }
            EndMode::Similar => None,
            EndMode::Stop => {
                if natural {
                    None
                } else {
                    Some(0)
                }
            }
        }
    }

    fn queue_next_gapless(self: &Rc<Self>) {
        let Some(i) = self.next_index(true) else {
            // "Brani simili" ma la radio non è ancora arrivata: riprova tra poco
            if self.st.borrow().end_mode == EndMode::Similar {
                self.maybe_fetch_radio();
                let me = Rc::downgrade(self);
                let key = self.st.borrow().cur_key;
                slint::Timer::single_shot(Duration::from_millis(1500), move || {
                    if let Some(c) = me.upgrade() {
                        let has_more = { let st = c.st.borrow(); st.qpos + 1 < st.queue.len() };
                        if c.st.borrow().cur_key == key && has_more {
                            c.next(false);
                        }
                    }
                });
            }
            return;
        };
        let Some(t) = self.st.borrow().queue.get(i).cloned() else { return };
        let key = self.new_key();
        self.st.borrow_mut().pending = Some(Pending { key, qpos: i });
        self.open_source(t, key, true, 0.0);
        self.render_queue();
    }

    fn next(self: &Rc<Self>, _user: bool) {
        let idx = {
            let (n, qpos, end) = {
                let st = self.st.borrow();
                (st.queue.len(), st.qpos, st.end_mode)
            };
            if n == 0 {
                return;
            }
            if qpos + 1 < n {
                Some(qpos + 1)
            } else if end == EndMode::Similar {
                None
            } else {
                self.next_index(false)
            }
        };
        match idx {
            Some(i) => {
                self.st.borrow_mut().qpos = i;
                self.start_current(true);
            }
            None => {
                self.toast(tr("Finding similar songs…", "Cerco brani simili…"));
                self.maybe_fetch_radio_force(true);
            }
        }
    }

    fn prev(self: &Rc<Self>) {
        let (pos, qpos, n) = {
            let st = self.st.borrow();
            (st.position, st.qpos, st.queue.len())
        };
        if n == 0 {
            return;
        }
        if pos > 3.0 || qpos == 0 {
            self.eng.seek(0.0);
            self.st.borrow_mut().position = 0.0;
            if !self.st.borrow().playing {
                self.play_pause();
            }
            return;
        }
        self.st.borrow_mut().qpos = qpos - 1;
        self.start_current(true);
    }

    fn jump_queue(self: &Rc<Self>, i: usize) {
        if i < self.st.borrow().queue.len() {
            self.st.borrow_mut().qpos = i;
            self.start_current(true);
        }
    }

    fn remove_queue(self: &Rc<Self>, i: usize) {
        {
            let mut st = self.st.borrow_mut();
            if i >= st.queue.len() || i == st.qpos {
                return;
            }
            st.queue.remove(i);
            if i < st.qpos {
                st.qpos -= 1;
            }
        }
        self.render_queue();
    }

    /// Sposta un brano della coda: delta -1 su, +1 giù, -2 subito dopo quello in corso.
    fn move_queue(self: &Rc<Self>, i: usize, delta: i32) {
        {
            let mut st = self.st.borrow_mut();
            let n = st.queue.len();
            if i >= n || i == st.qpos {
                return;
            }
            let q = st.qpos;
            // posizione finale nella lista dopo lo spostamento
            let to = match delta {
                -2 => {
                    if i > q { q + 1 } else { q }
                }
                -1 => i.saturating_sub(1),
                _ => (i + 1).min(n - 1),
            };
            if to == i {
                return;
            }
            let t = st.queue.remove(i);
            st.queue.insert(to, t);
            // aggiorna l'indice del brano in riproduzione
            if i < q && to >= q {
                st.qpos -= 1;
            } else if i > q && to <= q {
                st.qpos += 1;
            }
            // il prefetch del "prossimo" potrebbe non essere più valido
            st.prefetch = None;
        }
        if delta == -2 {
            self.toast(tr("Playing next", "Riproduco dopo questo brano"));
        }
        self.render_queue();
    }

    /// Copia l'album / la playlist aperta in una nuova playlist locale.
    fn save_detail_as_playlist(self: &Rc<Self>) {
        let Some(d) = self.st.borrow().detail.clone() else { return };
        if d.tracks.is_empty() {
            return;
        }
        let Ok(pl) = self.svc.db.create_playlist(&d.title) else { return };
        let mut n = 0;
        for t in &d.tracks {
            if self.svc.db.add_to_playlist(pl, t).unwrap_or(false) {
                n += 1;
            }
        }
        self.render_playlists();
        self.toast(tf!("Saved \"{}\" to your playlists ({n} songs)", "Salvata \"{}\" nelle tue playlist ({n} brani)", d.title));
    }

    fn add_queue(self: &Rc<Self>, id: &str, next: bool) {
        let Some(t) = self.find_track(id) else { return };
        let empty = self.st.borrow().queue.is_empty();
        if empty {
            self.play_tracks(vec![t], 0, String::new());
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            if next {
                let p = st.qpos + 1;
                st.queue.insert(p, t.clone());
            } else {
                st.queue.push(t.clone());
            }
            st.original.push(t);
        }
        self.toast(if next { tr("Playing next", "Riproduco dopo questo brano") } else { tr("Added to queue", "Aggiunto alla coda") });
        self.render_queue();
    }

    fn start_radio(self: &Rc<Self>, id: &str) {
        let Some(t) = self.find_track(id) else { return };
        let svc = self.svc.clone();
        let tid = t.id.clone();
        self.toast(tr("Preparing the radio…", "Preparo la radio…"));
        self.rt.spawn(async move {
            let r = svc.yt.radio(&tid).await;
            ui(move |c| {
                let mut list = vec![t.clone()];
                if let Ok(v) = r {
                    list.extend(v.into_iter().filter(|x| x.id != t.id));
                }
                c.play_tracks(list, 0, format!("Radio · {}", t.title));
            });
        });
    }

    /// Con "Brani simili": quando suona l'ultimo brano, aggiunge brani simili in coda.
    fn maybe_fetch_radio(self: &Rc<Self>) {
        self.maybe_fetch_radio_force(false);
    }

    fn maybe_fetch_radio_force(self: &Rc<Self>, play_after: bool) {
        let (seed, last) = {
            let st = self.st.borrow();
            if st.end_mode != EndMode::Similar {
                return;
            }
            let last = st.qpos + 1 >= st.queue.len();
            (st.cur.as_ref().map(|t| t.id.clone()).unwrap_or_default(), last)
        };
        if !last || seed.is_empty() {
            return;
        }
        if self.st.borrow().radio_for == seed && !play_after {
            return;
        }
        self.st.borrow_mut().radio_for = seed.clone();
        // i tuoi brani (preferiti e più ascoltati) degli artisti in coda, da mescolare alla radio
        let (seed_track, mine, rs) = {
            let first = |a: &str| a.split([',', '&']).next().unwrap_or("").trim().to_lowercase();
            let mut st = self.st.borrow_mut();
            let artists: HashSet<String> = st.queue.iter().rev().take(6).map(|t| first(&t.artists)).collect();
            let seed_track = st.cur.clone().unwrap_or_default();
            let rs = st.rng.next();
            drop(st);
            let mut mine: Vec<Track> = self.svc.db.liked_tracks().unwrap_or_default();
            mine.extend(self.svc.db.played_with_counts(200).into_iter().filter(|x| x.1 >= 2).map(|x| x.0));
            mine.retain(|t| artists.contains(&first(&t.artists)));
            (seed_track, mine, rs)
        };
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let r = svc.yt.radio(&seed).await;
            ui(move |c| {
                let Ok(v) = r else { return };
                let v = Ctl::blend(&seed_track, v, &mine, rs);
                let added = {
                    let mut st = c.st.borrow_mut();
                    let have: HashSet<String> = st.queue.iter().map(|t| t.id.clone()).collect();
                    let new: Vec<Track> = v.into_iter().filter(|t| !have.contains(&t.id)).take(30).collect();
                    let n = new.len();
                    for t in new {
                        st.reg.insert(t.id.clone(), t.clone());
                        st.queue.push(t.clone());
                        st.original.push(t);
                    }
                    n
                };
                if added > 0 {
                    c.render_queue();
                    if play_after {
                        c.next(false);
                    }
                }
            });
        });
    }

    fn play_pause(self: &Rc<Self>) {
        let (has, playing, finished) = {
            let st = self.st.borrow();
            (st.cur.is_some(), st.playing, st.duration > 0.0 && st.position >= st.duration - 0.6)
        };
        if !has {
            return;
        }
        if playing {
            self.eng.pause();
            self.st.borrow_mut().playing = false;
        } else {
            if finished || self.eng.position().map(|(k, _)| k) != Some(self.st.borrow().cur_key) {
                // brano finito (o sorgente scaricata): riparti
                let pos = if finished { 0.0 } else { self.st.borrow().position };
                let t = self.st.borrow().cur.clone();
                if let Some(t) = t {
                    let key = self.new_key();
                    self.st.borrow_mut().cur_key = key;
                    self.eng.play();
                    self.open_source(t, key, false, pos);
                }
            } else {
                self.eng.play();
            }
            self.st.borrow_mut().playing = true;
        }
        self.reset_stall();
        self.save_session();
        let p = self.st.borrow().playing;
        self.with_app(|a| a.set_playing(p));
        self.update_tray();
    }

    fn seek_frac(self: &Rc<Self>, f: f64) {
        let d = self.st.borrow().duration;
        if d > 0.0 {
            self.seek_to(f * d);
        }
    }

    fn seek_to(self: &Rc<Self>, secs: f64) {
        self.st.borrow_mut().position = secs;
        self.eng.seek(secs);
        #[cfg(target_os = "android")]
        self.update_tray();
        self.with_app(|a| {
            a.set_position(secs as f32);
            a.set_pos_text(ss(fmt_duration(secs as u32)));
        });
    }

    fn seek_lyric(self: &Rc<Self>, i: i32) {
        let ms = self.st.borrow().lyrics.lines.get(i as usize).map(|l| l.time_ms);
        if let Some(ms) = ms {
            self.seek_to(ms as f64 / 1000.0);
        }
    }

    fn set_volume(self: &Rc<Self>, v: f32) {
        let v = v.clamp(0.0, 1.0);
        {
            let mut st = self.st.borrow_mut();
            st.volume = v;
            if v > 0.0 {
                st.vol_unmute = v;
            }
        }
        self.eng.set_volume(v);
        self.with_app(|a| a.set_volume(v));
        #[cfg(not(target_os = "android"))]
        if let Some(t) = self.tray.borrow().as_ref() {
            t.set_volume(self.vol_pct());
        }
    }

    /// Passo di volume a multipli di 5% (scorciatoie e tray).
    fn volume_step(self: &Rc<Self>, d: f32) {
        let v = self.st.borrow().volume;
        // da muto, ↑ riparte da 5% (non dal vecchio volume)
        self.set_volume(((v + d) * 20.0).round() / 20.0);
    }

    fn toggle_mute(self: &Rc<Self>) {
        let (v, back) = {
            let st = self.st.borrow();
            (st.volume, st.vol_unmute)
        };
        self.set_volume(if v > 0.0 { 0.0 } else { back.max(0.05) });
    }

    fn set_shuffle(self: &Rc<Self>, on: bool) {
        let changed = self.st.borrow().shuffle != on;
        self.st.borrow_mut().shuffle = on;
        if changed {
            let mut st = self.st.borrow_mut();
            let cur = st.cur.clone();
            if on {
                // mescola solo i brani dopo quello attuale
                let p = st.qpos + 1;
                if p < st.queue.len() {
                    let mut rest: Vec<Track> = st.queue.split_off(p);
                    st.rng.shuffle(&mut rest);
                    st.queue.extend(rest);
                }
            } else if !st.original.is_empty() {
                st.queue = st.original.clone();
                if let Some(c) = cur {
                    st.qpos = st.queue.iter().position(|t| t.id == c.id).unwrap_or(0);
                }
            }
        }
        self.svc.db.set_setting("shuffle", if on { "1" } else { "0" });
        self.with_app(|a| a.set_shuffle(on));
        self.render_queue();
    }

    fn toggle_shuffle(self: &Rc<Self>) {
        let on = !self.st.borrow().shuffle;
        self.set_shuffle(on);
        self.toast(if on { tr("Shuffle on", "Riproduzione casuale attiva") } else { tr("Shuffle off", "Riproduzione casuale disattivata") });
    }

    fn toggle_repeat(self: &Rc<Self>) {
        let on = !self.st.borrow().repeat_one;
        self.st.borrow_mut().repeat_one = on;
        self.svc.db.set_setting("repeat_one", if on { "1" } else { "0" });
        self.with_app(|a| a.set_repeat_one(on));
        self.toast(if on { tr("Repeat this song", "Ripeti questo brano") } else { tr("Repeat off", "Ripetizione brano disattivata") });
    }

    fn set_end_mode(self: &Rc<Self>, i: i32) {
        let m = EndMode::from_index(i);
        self.st.borrow_mut().end_mode = m;
        self.svc.db.set_setting("end_mode", m.as_str());
        self.with_app(|a| a.set_end_mode(m.index()));
        self.toast(match m {
            EndMode::Restart => tr("When the queue ends: restart", "A fine coda: ricomincia"),
            EndMode::Similar => tr("When the queue ends: similar songs", "A fine coda: brani simili"),
            EndMode::Stop => tr("When the queue ends: stop", "A fine coda: fermati"),
        });
        self.maybe_fetch_radio();
        self.render_queue();
    }

    // -----------------------------------------------------------------------
    // Render player e coda
    // -----------------------------------------------------------------------

    fn render_now_playing(self: &Rc<Self>) {
        if self.win.borrow().is_none() {
            return;
        }
        let (cur, playing, pos, dur, color, ctx, wf) = {
            let st = self.st.borrow();
            (st.cur.clone(), st.playing, st.position, st.duration, st.np_color, st.context.clone(), st.waveform.clone())
        };
        let Some(t) = cur else {
            self.with_app(|a| a.set_has_track(false));
            return;
        };
        let img = self.image(&t.thumb_big(), SZ_BIG);
        let color = self.st.borrow().img_cache.get(&Self::img_key(&t.thumb_big(), SZ_BIG)).map(|e| e.1).unwrap_or(color);
        let (liked, dl) = {
            let st = self.st.borrow();
            (st.liked.contains(&t.id), st.downloaded.contains(&t.id))
        };
        self.with_app(|a| {
            a.set_has_track(true);
            a.set_np_id(ss(&t.id));
            a.set_np_title(ss(&t.title));
            a.set_np_artists(ss(&t.artists));
            a.set_np_album(ss(t.album.as_deref().unwrap_or("")));
            a.set_np_year(ss(self.year_of(&t).map(|y| y.to_string()).unwrap_or_default()));
            a.set_np_has_cover(img.is_some());
            a.set_np_cover(img.unwrap_or_default());
            a.set_np_color(rgb(color));
            a.set_np_liked(liked);
            a.set_np_downloaded(dl);
            a.set_playing(playing);
            a.set_position(pos as f32);
            a.set_duration(dur as f32);
            a.set_pos_text(ss(fmt_duration(pos as u32).if_empty("0:00")));
            a.set_dur_text(ss(fmt_duration(dur as u32).if_empty("0:00")));
            a.set_context_name(ss(ctx));
            a.set_waveform(ModelRc::new(VecModel::from(wf)));
        });
    }

    fn render_queue(self: &Rc<Self>) {
        if self.win.borrow().is_none() {
            return;
        }
        let (q, qpos) = {
            let st = self.st.borrow();
            (st.queue.clone(), st.qpos)
        };
        let pid = self.playing_id();
        let rows: Vec<TrackRow> = q.iter().enumerate().map(|(i, t)| {
            let mut r = self.track_row(t, i as i32 + 1, "");
            r.playing = i == qpos && t.id == pid;
            r
        }).collect();
        let m = Rc::new(VecModel::from(rows));
        self.st.borrow_mut().models.all_tracks.push(Rc::downgrade(&m));
        self.with_app(|a| {
            a.set_queue(ModelRc::from(m.clone()));
            a.set_queue_index(qpos as i32);
        });
        self.st.borrow_mut().models.queue = Some(m);
    }

    // -----------------------------------------------------------------------
    // Testi
    // -----------------------------------------------------------------------

    fn fetch_lyrics(self: &Rc<Self>, t: &Track) {
        if self.st.borrow().lyrics_for == t.id {
            self.render_lyrics();
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            st.lyrics_for = t.id.clone();
            st.lyrics = Lyrics::default();
            st.lyric_index = -1;
        }
        if let Some((synced, body, source)) = self.svc.db.cached_lyrics(&t.id) {
            self.st.borrow_mut().lyrics = Lyrics::from_cached(synced, &body, &source);
            self.render_lyrics();
            return;
        }
        self.with_app(|a| {
            a.set_lyrics_state(0);
            a.set_lyrics(ModelRc::default());
        });
        let svc = self.svc.clone();
        let t = t.clone();
        self.rt.spawn(async move {
            let mut l = lyrics::fetch_lrclib(&svc.http, &t).await;
            if l.is_none() {
                if let Some(body) = svc.yt.lyrics(&t.id).await {
                    l = Some(Lyrics { synced: false, lines: lyrics::plain_lines(&body), source: "YouTube Music".into() });
                }
            }
            let l = l.unwrap_or_default();
            if !l.is_empty() {
                let body = if l.synced { lyrics::to_lrc(&l.lines) } else { l.lines.iter().map(|x| x.text.clone()).collect::<Vec<_>>().join("\n") };
                svc.db.cache_lyrics(&t.id, l.synced, &body, &l.source);
            }
            let id = t.id.clone();
            ui(move |c| {
                if c.st.borrow().lyrics_for != id {
                    return;
                }
                c.st.borrow_mut().lyrics = l;
                c.render_lyrics();
            });
        });
    }

    fn render_lyrics(self: &Rc<Self>) {
        if self.win.borrow().is_none() {
            return;
        }
        let l = self.st.borrow().lyrics.clone();
        let loading = self.st.borrow().cur.as_ref().map(|t| t.id != self.st.borrow().lyrics_for).unwrap_or(false);
        let rows: Vec<LyricRow> = l.lines.iter().map(|x| LyricRow { text: ss(&x.text), ms: x.time_ms as i32 }).collect();
        let m = Rc::new(VecModel::from(rows));
        self.with_app(|a| {
            a.set_lyrics(ModelRc::from(m.clone()));
            a.set_lyrics_synced(l.synced);
            a.set_lyrics_source(ss(&l.source));
            a.set_lyrics_state(if loading { 0 } else if l.is_empty() { 2 } else { 1 });
            a.set_lyric_index(-1);
        });
        self.st.borrow_mut().models.lyrics = Some(m);
        self.st.borrow_mut().lyric_index = -1;
    }

    // -----------------------------------------------------------------------
    // Timer posizione (4 volte al secondo)
    // -----------------------------------------------------------------------

    fn start_timer(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.timer.start(slint::TimerMode::Repeated, Duration::from_millis(200), move || {
            if let Some(c) = me.upgrade() {
                c.tick();
            }
        });
    }

    fn tick(self: &Rc<Self>) {
        let (cur_key, playing) = {
            let st = self.st.borrow();
            (st.cur_key, st.playing)
        };
        if cur_key == 0 {
            return;
        }
        self.watch_stall(cur_key, playing);
        if playing && self.phone && self.st.borrow().pos_saved.elapsed() > Duration::from_secs(10) {
            self.save_session_pos();
        }
        let Some((key, pos)) = self.eng.position() else { return };
        if key != cur_key {
            return;
        }
        let (dur, idx_changed, idx) = {
            let mut st = self.st.borrow_mut();
            st.position = pos;
            let idx = st.lyrics.active_index((pos * 1000.0) as u32);
            let ch = idx != st.lyric_index;
            st.lyric_index = idx;
            (st.duration, ch, idx)
        };
        #[cfg(not(target_os = "android"))]
        if let Some(Win::Desk(w)) = self.win.borrow().as_ref() {
            let m = w.window().is_maximized();
            if w.get_is_max() != m {
                w.set_is_max(m);
            }
        }
        if self.win.borrow().is_some() {
            self.with_app(|a| {
                a.set_position(pos as f32);
                a.set_pos_text(ss(fmt_duration(pos as u32).if_empty("0:00")));
                if a.get_playing() != playing {
                    a.set_playing(playing);
                }
                if idx_changed {
                    a.set_lyric_index(idx);
                }
            });
        }
        // prefetch del prossimo brano negli ultimi 25 secondi
        if playing && dur > 0.0 && pos > dur - 25.0 {
            self.prefetch_next();
        }
    }

    fn reset_stall(&self) {
        let was = {
            let mut st = self.st.borrow_mut();
            st.last_move = std::time::Instant::now();
            st.last_pos = -1.0;
            std::mem::take(&mut st.stalled)
        };
        if was {
            self.with_app(|a| a.set_buffering(false));
        }
    }

    /// Musica "in riproduzione" ma posizione ferma = mancano i dati (rete): mostra il
    /// caricamento e ferma anche il tempo nella notifica, che altrimenti va avanti nel silenzio.
    fn watch_stall(self: &Rc<Self>, cur_key: u64, playing: bool) {
        let pos = self.eng.position().filter(|p| p.0 == cur_key).map(|p| p.1);
        let change = {
            let mut st = self.st.borrow_mut();
            let moved = pos.is_some_and(|p| (p - st.last_pos).abs() > 0.01);
            if let Some(p) = pos {
                st.last_pos = p;
            }
            if moved || !playing {
                st.last_move = std::time::Instant::now();
            }
            let stalled = playing && st.last_move.elapsed() > Duration::from_millis(1500);
            (stalled != st.stalled).then(|| {
                st.stalled = stalled;
                stalled
            })
        };
        if let Some(stalled) = change {
            self.with_app(|a| a.set_buffering(stalled));
            self.update_tray();
        }
    }

    fn prefetch_next(self: &Rc<Self>) {
        let next = {
            let st = self.st.borrow();
            if st.pending.is_some() {
                return;
            }
            let i = if st.repeat_one { st.qpos } else { st.qpos + 1 };
            st.queue.get(i).cloned()
        };
        let Some(t) = next else { return };
        if self.st.borrow().prefetch.as_ref().map(|p| p.0 == t.id).unwrap_or(false) {
            return;
        }
        if self.st.borrow().cur.as_ref().map(|c| c.id == t.id).unwrap_or(false) {
            return;
        }
        let cached = self.svc.audio_dir.join(format!("{}.m4a", t.id)).exists() || self.svc.db.download_path(&t.id).is_some();
        if cached {
            return;
        }
        // segnaposto per non ripetere la richiesta
        let placeholder = StreamBuf::new(1);
        placeholder.cancel();
        self.st.borrow_mut().prefetch = Some((t.id.clone(), placeholder));
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            if let Ok(info) = svc.yt.stream(&t.id).await {
                let buf = StreamBuf::new(info.size);
                let b2 = buf.clone();
                let svc2 = svc.clone();
                let (id, inf) = (t.id.clone(), info.clone());
                tokio::spawn(async move { svc2.yt.inner.fill(&id, &inf, b2).await });
                ui(move |c| {
                    let mut st = c.st.borrow_mut();
                    if st.prefetch.as_ref().map(|p| p.0 == t.id).unwrap_or(false) {
                        st.prefetch = Some((t.id.clone(), buf));
                    } else {
                        buf.cancel();
                    }
                });
            }
        });
    }

    // -----------------------------------------------------------------------
    // Download
    // -----------------------------------------------------------------------

    fn download_ids(self: &Rc<Self>, ids: Vec<String>) {
        let tracks: Vec<Track> = ids.iter().filter_map(|i| self.find_track(i)).collect();
        self.download_tracks(tracks);
    }

    fn download_detail(self: &Rc<Self>) {
        let t = self.st.borrow().lists.get("detail").cloned().unwrap_or_default();
        self.download_tracks(t);
    }

    fn download_tracks(self: &Rc<Self>, tracks: Vec<Track>) {
        let todo: Vec<Track> = {
            let st = self.st.borrow();
            tracks.into_iter().filter(|t| !st.downloaded.contains(&t.id) && !st.dl_queue.iter().any(|q| q.id == t.id)).collect()
        };
        if todo.is_empty() {
            self.toast(tr("Already downloaded", "Già scaricato"));
            return;
        }
        let n = todo.len();
        self.st.borrow_mut().dl_queue.extend(todo);
        self.toast(if n == 1 { tr("Download started", "Download avviato").to_string() } else { tf!("Downloading {n} songs…", "Scarico {n} brani…") });
        self.run_downloads();
    }

    fn run_downloads(self: &Rc<Self>) {
        let next = {
            let mut st = self.st.borrow_mut();
            if st.dl_running || st.dl_queue.is_empty() {
                return;
            }
            st.dl_running = true;
            st.dl_queue.remove(0)
        };
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let id = next.id.clone();
            let dest = svc.dl_dir.join(format!("{id}.m4a"));
            let cache = svc.audio_dir.join(format!("{id}.m4a"));
            let ok: anyhow::Result<u64> = async {
                if cache.exists() {
                    tokio::fs::copy(&cache, &dest).await?;
                } else {
                    let info = svc.yt.stream(&id).await?;
                    let buf = StreamBuf::new(info.size);
                    svc.yt.inner.fill(&id, &info, buf.clone()).await;
                    let (b, d) = (buf.clone(), dest.clone());
                    tokio::task::spawn_blocking(move || b.save_to(&d)).await??;
                }
                Ok(tokio::fs::metadata(&dest).await.map(|m| m.len()).unwrap_or(0))
            }
            .await;
            ui(move |c| {
                c.st.borrow_mut().dl_running = false;
                match ok {
                    Ok(size) => {
                        let _ = c.svc.db.add_download(&next, &dest.to_string_lossy(), size);
                        c.st.borrow_mut().downloaded.insert(next.id.clone());
                        c.refresh_flags();
                        let left = c.st.borrow().dl_queue.len();
                        if left == 0 {
                            c.toast(tf!("Downloaded: {}", "Scaricato: {}", next.title));
                            c.render_playlists();
                        }
                    }
                    Err(e) => {
                        log::warn!("download fallito: {e}");
                        c.toast(tf!("Download failed: {}", "Download non riuscito: {}", next.title));
                    }
                }
                c.run_downloads();
            });
        });
    }

    // -----------------------------------------------------------------------
    // Impostazioni
    // -----------------------------------------------------------------------

    fn apply_eq(&self) {
        let st = self.st.borrow();
        self.eng.set_eq(if st.eq_enabled { st.eq_gains } else { [0.0; 10] });
        let g = st.eq_gains.iter().map(|v| format!("{v:.1}")).collect::<Vec<_>>().join(",");
        self.svc.db.set_setting("eq_gains", &g);
        self.svc.db.set_setting("eq_preset", &st.eq_preset.to_string());
        self.svc.db.set_setting("eq_enabled", if st.eq_enabled { "1" } else { "0" });
        let gains = st.eq_gains.to_vec();
        let (preset, enabled) = (st.eq_preset, st.eq_enabled);
        drop(st);
        self.with_app(|a| {
            a.set_eq_gains(ModelRc::new(VecModel::from(gains)));
            a.set_eq_preset(preset);
            a.set_eq_enabled(enabled);
        });
    }

    fn set_eq_band(self: &Rc<Self>, i: usize, v: f32) {
        if i >= 10 {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            st.eq_gains[i] = (v * 2.0).round() / 2.0;
            st.eq_enabled = true;
            st.eq_preset = PRESETS.iter().position(|p| p.gains == st.eq_gains).map(|x| x as i32).unwrap_or(-1);
        }
        self.apply_eq();
    }

    fn set_eq_preset(self: &Rc<Self>, i: i32) {
        let Some(p) = PRESETS.get(i as usize) else { return };
        {
            let mut st = self.st.borrow_mut();
            st.eq_gains = p.gains;
            st.eq_preset = i;
            st.eq_enabled = true;
        }
        self.apply_eq();
    }

    fn set_eq_enabled(self: &Rc<Self>, on: bool) {
        self.st.borrow_mut().eq_enabled = on;
        self.apply_eq();
    }

    fn clear_cache(self: &Rc<Self>) {
        for d in [&self.svc.audio_dir, &self.svc.img_dir] {
            if let Ok(it) = std::fs::read_dir(d) {
                for e in it.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        self.toast(tr("Cache cleared", "Cache svuotata"));
        self.update_settings_info();
    }

    fn update_settings_info(self: &Rc<Self>) {
        let size = images::dir_size(&self.svc.audio_dir) + images::dir_size(&self.svc.img_dir);
        let ram = sys::memory_usage();
        self.with_app(|a| {
            a.set_cache_size(ss(images::fmt_bytes(size)));
            a.set_ram_text(ss(tf!("memory in use: {}", "memoria in uso: {}", images::fmt_bytes(ram))));
        });
    }
}

/// Minuscole e senza accenti, per cercare "perche" e trovare "Perché".
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            '’' => '\'',
            c => c,
        })
        .collect()
}

/// Tutte le parole cercate devono comparire (in qualsiasi ordine) in titolo, artisti o album.
fn matches_filter(t: &Track, q: &str) -> bool {
    let hay = fold(&format!("{} {} {}", t.title, t.artists, t.album.as_deref().unwrap_or("")));
    fold(q).split_whitespace().all(|w| hay.contains(w))
}

/// "Estate" → "Estate (copia)", poi "Estate (copia 2)", "Estate (copia 3)"…
fn copy_name(name: &str, word: &str, taken: &[String]) -> String {
    // la copia di una copia non diventa "Estate (copia) (copia)"
    let base = match name.rfind(&format!(" ({word}")) {
        Some(i) if name.ends_with(')') => &name[..i],
        _ => name,
    };
    (1..)
        .map(|n| if n == 1 { format!("{base} ({word})") } else { format!("{base} ({word} {n})") })
        .find(|c| !taken.contains(c))
        .unwrap()
}

/// Fino a 4 copertine diverse (per i mosaici).
fn accent_name(i: usize) -> &'static str {
    const EN: [&str; 8] = ["Purple", "Blue", "Aqua", "Green", "Pink", "Orange", "Red", "Gold"];
    tr(EN[i.min(7)], ACCENTS[i.min(ACCENTS.len() - 1)].0)
}

fn distinct_thumbs(tracks: &[Track]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for t in tracks {
        if !t.thumb.is_empty() && !seen.contains(&t.thumb) {
            seen.push(t.thumb.clone());
            if seen.len() == 4 {
                break;
            }
        }
    }
    seen
}

fn st_path(p: &std::path::Path) -> String {
    p.to_string_lossy().to_string()
}

trait IfEmpty {
    fn if_empty(self, d: &str) -> String;
}
impl IfEmpty for String {
    fn if_empty(self, d: &str) -> String {
        if self.is_empty() { d.to_string() } else { self }
    }
}

impl Track {
    /// Copertina grande per il player.
    pub fn thumb_big(&self) -> String {
        yt::resize_google(&self.thumb, 544)
    }
}
