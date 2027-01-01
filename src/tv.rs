//! Drewzer per Google TV: controller dell'interfaccia a telecomando.
//! Stesso motore della versione desktop (YouTube Music, audio, testi, libreria);
//! qui ci sono navigazione col telecomando, scorciatoie e schermate TV.

use crate::audio::engine::{self, Engine, Event, Source};
use crate::audio::stream::StreamBuf;
use crate::db::Db;
use crate::i18n::t as tr;
use crate::lyrics::{self, Lyrics};
use crate::mixes::{self, Rng};
use crate::model::*;
use crate::yt::{self, Yt};
use crate::{CardRow, LyricRow, TrackRow, Tv, TvRow, TvWindow, images, sys};
use slint::platform::Key;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Svc {
    yt: Yt,
    db: Db,
    http: reqwest::Client,
    img_dir: PathBuf,
    audio_dir: PathBuf,
}

thread_local! {
    static CTL: RefCell<Option<Rc<TvCtl>>> = const { RefCell::new(None) };
}

fn ui<F: FnOnce(&Rc<TvCtl>) + Send + 'static>(f: F) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(c) = CTL.with(|c| c.borrow().clone()) {
            f(&c);
        }
    });
}

fn ss(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

fn rgb(c: u32) -> slint::Color {
    slint::Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn big_thumb(t: &Track) -> String {
    yt::resize_google(&t.thumb, 544)
}

fn new_playlist_card() -> Item {
    Item::Card(Card {
        kind: CardKind::LocalPlaylist,
        id: NEW_PLAYLIST_ID.into(),
        title: tr("New playlist", "Nuova playlist").into(),
        subtitle: tr("Create one with the remote", "Creala col telecomando").into(),
        thumb: String::new(),
        color: 0,
    })
}

const SZ_CARD: u32 = 320;
const SZ_ROW: u32 = 96;
const SZ_BIG: u32 = 560;
const SCR_HOME: i32 = 0;
const SCR_SEARCH: i32 = 1;
const SCR_ROWS: i32 = 2;
const SCR_DETAIL: i32 = 3;
const SCR_PLAYER: i32 = 4;

// tasti multimediali del telecomando (Android): testi privati, non digitabili
pub const KEY_PLAY_PAUSE: &str = "\u{F8F0}";
pub const KEY_PLAY: &str = "\u{F8F1}";
pub const KEY_PAUSE: &str = "\u{F8F2}";
pub const KEY_NEXT: &str = "\u{F8F3}";
pub const KEY_PREV: &str = "\u{F8F4}";
pub const KEY_FWD: &str = "\u{F8F5}";
pub const KEY_REW: &str = "\u{F8F6}";

/// Elemento di una riga: card (album, playlist, mix…) o brano.
#[derive(Clone)]
enum Item {
    Card(Card),
    Track(Track),
}

#[derive(Clone)]
struct RowDef {
    title: String,
    items: Vec<Item>,
}

#[derive(Clone)]
struct Detail {
    kind: CardKind,
    id: String,
    title: String,
    subtitle: String,
    thumb: String,
    round: bool,
    tracks: Vec<Track>,
}

#[derive(Clone)]
enum MenuAction {
    Play(Item, Vec<Item>),
    Open(Card),
    PlayNext(Track),
    AddQueue(Track),
    Like(Track),
    Radio(Track),
    AddTo(Track, i64),
    PickPlaylist(Track),
    NewPlaylist(Option<Track>),
    RenamePlaylist(i64),
    AskDelete(i64),
    DeletePlaylist(i64),
    RemoveFrom(i64, String),
    Cancel,
}

/// Finestra per scrivere un nome con la tastiera a schermo.
#[derive(Clone)]
enum DlgPurpose {
    NewPlaylist(Option<Track>),
    Rename(i64),
}

struct Dlg {
    text: String,
    key: i32,
    purpose: DlgPurpose,
}

/// Card speciale "Nuova playlist" (id riservato).
const NEW_PLAYLIST_ID: &str = "new";

struct Pending {
    key: u64,
    qpos: usize,
}

struct St {
    screen: i32,
    prev_screen: i32,
    rail: bool,
    rail_idx: i32,

    // righe della schermata corrente (home / libreria / genere)
    rows: Vec<RowDef>,
    row: i32,
    cols: Vec<i32>,
    rows_heading: String,
    home_rows: Vec<RowDef>,
    explore: Vec<RowDef>,
    explore_loading: bool,

    // ricerca
    query: String,
    key_idx: i32,
    search_rows: Vec<RowDef>,
    search_row: i32,
    search_cols: Vec<i32>,
    search_gen: u64,
    search_loading: bool,
    search_msg: String,
    search_timer: Option<slint::Timer>,

    // dettaglio
    detail: Option<Detail>,
    d_focus: i32,
    detail_gen: u64,

    // coda e riproduzione
    queue: Vec<Track>,
    original: Vec<Track>,
    qpos: usize,
    key_seq: u64,
    cur_key: u64,
    cur: Option<Track>,
    playing: bool,
    position: f64,
    duration: f64,
    pending: Option<Pending>,
    prefetch: Option<(String, Arc<StreamBuf>)>,
    cur_buf: Vec<Arc<StreamBuf>>,
    errors: u32,
    np_color: u32,
    waveform: Vec<f32>,
    lyrics: Lyrics,
    lyrics_for: String,
    lyric_idx: i32,
    end_mode: EndMode,
    shuffle: bool,
    repeat_one: bool,
    radio_for: String,
    liked: HashSet<String>,

    // player
    p_area: i32,
    p_index: i32,
    show_queue: bool,
    queue_focus: i32,
    moving: bool,

    // tasti
    ok_down: bool,
    ok_long_fired: bool,
    ok_timer: Option<slint::Timer>,
    last_lr: Option<(String, Instant, f64)>,
    hold_steps: u32,
    last_key: Instant,
    ambient: bool,
    help: bool,
    menu: Option<(String, Vec<(String, MenuAction)>)>,
    menu_idx: i32,
    dlg: Option<Dlg>,

    // copertine
    img_cache: HashMap<String, (Image, u32)>,
    img_pending: HashSet<String>,
    card_models: Vec<std::rc::Weak<VecModel<CardRow>>>,
    track_models: Vec<std::rc::Weak<VecModel<TrackRow>>>,

    rng: Rng,
}

pub struct TvCtl {
    svc: Arc<Svc>,
    rt: tokio::runtime::Handle,
    eng: Engine,
    st: RefCell<St>,
    win: TvWindow,
    tick: slint::Timer,
}

pub fn run(data: PathBuf) -> anyhow::Result<()> {
    let img_dir = data.join("cache").join("img");
    let audio_dir = data.join("cache").join("audio");
    std::fs::create_dir_all(&img_dir)?;
    std::fs::create_dir_all(&audio_dir)?;
    crate::audio::stream::set_spill_dir(data.join("cache").join("tmp"));
    {
        let (a, i) = (audio_dir.clone(), img_dir.clone());
        std::thread::spawn(move || {
            images::trim_dir(&a, 768 << 20);
            images::trim_dir(&i, 150 << 20);
        });
    }
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let db = Db::open(&data.join("drewzer.db"))?;
    crate::i18n::set_it(crate::i18n::resolve(&db.get_setting("lang").unwrap_or_default()));
    let yt = Yt::new(&data.join("cache"), crate::i18n::it(), &sys::system_locale().1)?;
    let http = yt.http().clone();
    let svc = Arc::new(Svc { yt, db, http, img_dir, audio_dir });

    let (ev_tx, ev_rx) = crossbeam_channel::unbounded::<Event>();
    let eng = Engine::start(ev_tx);
    std::thread::spawn(move || {
        while let Ok(ev) = ev_rx.recv() {
            ui(move |c| c.on_engine(ev));
        }
    });
    let vol: f32 = svc.db.get_setting("volume").and_then(|v| v.parse().ok()).unwrap_or(1.0);
    eng.set_volume(vol.max(0.2));

    let win = TvWindow::new()?;
    let _ = slint::select_bundled_translation(if crate::i18n::it() { "it" } else { "" });
    // la versione TV è verde
    win.set_logo(Image::from_rgba8(sys::logo_pixels_green(96)));
    {
        let th = win.global::<crate::Theme>();
        th.set_accent(rgb(0x4ADE80));
        th.set_accent_hi(rgb(0xA7F0C2));
        th.set_accent_lo(rgb(0x12351F));
    }

    let end_mode = EndMode::parse(&svc.db.get_setting("end_mode").unwrap_or_default());
    let st = St {
        screen: SCR_HOME,
        prev_screen: SCR_HOME,
        rail: false,
        rail_idx: 1,
        rows: vec![],
        row: 0,
        cols: vec![],
        rows_heading: String::new(),
        home_rows: vec![],
        explore: vec![],
        explore_loading: false,
        query: String::new(),
        key_idx: 0,
        search_rows: vec![],
        search_row: 0,
        search_cols: vec![],
        search_gen: 0,
        search_loading: false,
        search_msg: String::new(),
        search_timer: None,
        detail: None,
        d_focus: -1,
        detail_gen: 0,
        queue: vec![],
        original: vec![],
        qpos: 0,
        key_seq: 0,
        cur_key: 0,
        cur: None,
        playing: false,
        position: 0.0,
        duration: 0.0,
        pending: None,
        prefetch: None,
        cur_buf: Vec::new(),
        errors: 0,
        np_color: 0x6B3FA0,
        waveform: vec![],
        lyrics: Lyrics::default(),
        lyrics_for: String::new(),
        lyric_idx: -1,
        end_mode,
        shuffle: svc.db.get_setting("shuffle").as_deref() == Some("1"),
        repeat_one: false,
        radio_for: String::new(),
        liked: svc.db.liked_ids(),
        p_area: 0,
        p_index: 2,
        show_queue: false,
        queue_focus: 0,
        moving: false,
        ok_down: false,
        ok_long_fired: false,
        ok_timer: None,
        last_lr: None,
        hold_steps: 0,
        last_key: Instant::now(),
        ambient: false,
        help: false,
        menu: None,
        menu_idx: 0,
        dlg: None,
        img_cache: HashMap::new(),
        img_pending: HashSet::new(),
        card_models: vec![],
        track_models: vec![],
        rng: Rng::new(),
    };
    let ctl = Rc::new(TvCtl { svc, rt: rt.handle().clone(), eng, st: RefCell::new(st), win, tick: slint::Timer::default() });
    CTL.with(|c| *c.borrow_mut() = Some(ctl.clone()));

    {
        let me = Rc::downgrade(&ctl);
        ctl.win.global::<Tv>().on_key(move |text, pressed, rep| me.upgrade().map(|c| c.on_key(text.as_str(), pressed, rep)).unwrap_or(false));
    }
    // su Android i tasti del telecomando arrivano qui direttamente dalla piattaforma
    #[cfg(target_os = "android")]
    {
        let me = Rc::downgrade(&ctl);
        crate::android::set_key_hook(move |text, pressed, rep| me.upgrade().map(|c| c.on_key(text, pressed, rep)).unwrap_or(false));
    }
    {
        let me = Rc::downgrade(&ctl);
        ctl.tick.start(slint::TimerMode::Repeated, Duration::from_millis(250), move || {
            if let Some(c) = me.upgrade() {
                c.on_tick();
            }
        });
    }
    let h = sys::local_hour();
    let g = if h < 5 { tr("Good night", "Buonanotte") } else if h < 13 { tr("Good morning", "Buongiorno") } else if h < 18 { tr("Good afternoon", "Buon pomeriggio") } else { tr("Good evening", "Buonasera") };
    ctl.tv(|t| {
        t.set_greeting(ss(g));
        t.set_end_mode(end_mode.index());
    });
    ctl.load_home();
    ctl.fetch_explore();
    if std::env::args().any(|a| a == "--tvtour") {
        ctl.eng.set_volume(0.0);
        tour::start(&ctl, data.join("shots"));
    }
    ctl.win.run()?;
    ctl.eng.shutdown(Duration::from_millis(1200));
    rt.shutdown_timeout(Duration::from_millis(400));
    Ok(())
}

// ---------------------------------------------------------------------------
// Tasti
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum K {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Long,
    Back,
    PlayPause,
    Play,
    Pause,
    Next,
    Prev,
    Fwd,
    Rew,
    Help,
    Search,
}

fn key_str(k: Key) -> SharedString {
    SharedString::from(k)
}

impl TvCtl {
    fn tv(&self, f: impl FnOnce(&Tv)) {
        f(&self.win.global::<Tv>());
    }

    fn toast(&self, m: impl AsRef<str>) {
        self.tv(|t| {
            t.set_toast(ss(m));
            t.set_toast_serial(t.get_toast_serial() + 1);
        });
    }

    fn osd(&self, m: impl AsRef<str>) {
        self.tv(|t| {
            t.set_osd(ss(m));
            t.set_osd_serial(t.get_osd_serial() + 1);
        });
    }

    fn on_key(self: &Rc<Self>, text: &str, pressed: bool, rep: bool) -> bool {
        let is = |k: Key| text == key_str(k).as_str();
        let k = if is(Key::UpArrow) {
            Some(K::Up)
        } else if is(Key::DownArrow) {
            Some(K::Down)
        } else if is(Key::LeftArrow) {
            Some(K::Left)
        } else if is(Key::RightArrow) {
            Some(K::Right)
        } else if is(Key::Return) {
            Some(K::Ok)
        } else if is(Key::Back) || is(Key::Escape) || is(Key::Backspace) {
            Some(K::Back)
        } else if is(Key::Menu) || text == "h" || text == "H" {
            Some(K::Help)
        } else if text == " " || text == KEY_PLAY_PAUSE {
            Some(K::PlayPause)
        } else if text == KEY_PLAY {
            Some(K::Play)
        } else if text == KEY_PAUSE {
            Some(K::Pause)
        } else if text == KEY_NEXT {
            Some(K::Next)
        } else if text == KEY_PREV {
            Some(K::Prev)
        } else if text == KEY_FWD {
            Some(K::Fwd)
        } else if text == KEY_REW {
            Some(K::Rew)
        } else if text == "m" || text == "M" {
            Some(K::Search)
        } else {
            None
        };

        // lettere/cifre: scrivi nella ricerca (tastiera fisica o del telecomando)
        if k.is_none() {
            if pressed && self.st.borrow().dlg.is_some() && text.chars().count() == 1 && text.chars().all(|c| c.is_alphanumeric()) {
                self.dlg_type(&text.to_lowercase());
                return true;
            }
            if pressed && self.st.borrow().screen == SCR_SEARCH && text.chars().count() == 1 && text.chars().all(|c| c.is_alphanumeric()) {
                self.type_char(&text.to_lowercase());
                return true;
            }
            return false;
        }
        let k = k.unwrap();

        // OK: distinguere pressione breve e lunga
        if k == K::Ok {
            if pressed {
                if rep {
                    // la ripetizione automatica del telecomando (~400 ms) vale già come "tenuto premuto"
                    let fire = {
                        let mut st = self.st.borrow_mut();
                        let f = st.ok_down && !st.ok_long_fired;
                        if f {
                            st.ok_long_fired = true;
                            st.ok_timer = None;
                        }
                        f
                    };
                    if fire {
                        self.tv(|t| t.set_holding(false));
                        self.dispatch(K::Long, false);
                    }
                    return true;
                }
                if self.wake() {
                    return true;
                }
                {
                    let mut st = self.st.borrow_mut();
                    st.ok_down = true;
                    st.ok_long_fired = false;
                }
                self.tv(|t| t.set_holding(true));
                let t = slint::Timer::default();
                let me = Rc::downgrade(self);
                t.start(slint::TimerMode::SingleShot, Duration::from_millis(520), move || {
                    if let Some(c) = me.upgrade() {
                        let fire = {
                            let mut st = c.st.borrow_mut();
                            if st.ok_down && !st.ok_long_fired {
                                st.ok_long_fired = true;
                                true
                            } else {
                                false
                            }
                        };
                        c.tv(|t| t.set_holding(false));
                        if fire {
                            c.dispatch(K::Long, false);
                        }
                    }
                });
                self.st.borrow_mut().ok_timer = Some(t);
            } else {
                let short = {
                    let mut st = self.st.borrow_mut();
                    let s = st.ok_down && !st.ok_long_fired;
                    st.ok_down = false;
                    st.ok_timer = None;
                    s
                };
                self.tv(|t| t.set_holding(false));
                if short {
                    self.dispatch(K::Ok, false);
                }
            }
            return true;
        }
        if !pressed {
            return true;
        }
        if self.wake() {
            return true;
        }
        if !rep {
            self.st.borrow_mut().hold_steps = 0;
        }
        let handled = self.dispatch(k, rep);
        handled
    }

    /// Prima pressione dopo la modalità Ambient: la sveglia soltanto.
    fn wake(&self) -> bool {
        let mut st = self.st.borrow_mut();
        st.last_key = Instant::now();
        if st.ambient {
            st.ambient = false;
            drop(st);
            self.tv(|t| t.set_ambient(false));
            return true;
        }
        false
    }

    fn dispatch(self: &Rc<Self>, k: K, rep: bool) -> bool {
        if self.st.borrow().help {
            if matches!(k, K::Back | K::Help | K::Ok) {
                self.st.borrow_mut().help = false;
                self.tv(|t| t.set_help(false));
            }
            return true;
        }
        if k == K::Help {
            self.st.borrow_mut().help = true;
            self.tv(|t| t.set_help(true));
            return true;
        }
        if self.st.borrow().dlg.is_some() {
            self.dlg_key(k);
            return true;
        }
        if self.st.borrow().menu.is_some() {
            self.menu_key(k);
            return true;
        }
        match k {
            K::PlayPause => {
                self.play_pause();
                return true;
            }
            K::Play | K::Pause => {
                let playing = self.st.borrow().playing;
                if playing != (k == K::Play) {
                    self.play_pause();
                }
                return true;
            }
            K::Next => {
                self.next();
                return true;
            }
            K::Prev => {
                self.prev();
                return true;
            }
            K::Fwd | K::Rew => {
                if self.st.borrow().cur.is_some() {
                    self.seek_rel(if k == K::Fwd { 10.0 } else { -10.0 });
                }
                return true;
            }
            K::Search => {
                self.go_screen(SCR_SEARCH);
                return true;
            }
            _ => {}
        }
        let scr = self.st.borrow().screen;
        match scr {
            SCR_PLAYER => self.player_key(k, rep),
            SCR_DETAIL => self.detail_key(k),
            _ => self.list_key(k),
        }
    }

    // -----------------------------------------------------------------------
    // Barra laterale e schermate
    // -----------------------------------------------------------------------

    fn go_screen(self: &Rc<Self>, scr: i32) {
        {
            let mut st = self.st.borrow_mut();
            if scr != st.screen && st.screen != SCR_PLAYER && st.screen != SCR_DETAIL {
                st.prev_screen = st.screen;
            }
            st.screen = scr;
            st.rail = false;
        }
        match scr {
            SCR_HOME => self.load_home(),
            SCR_ROWS => self.load_library(),
            SCR_SEARCH => self.render_search(),
            SCR_PLAYER => {
                let mut st = self.st.borrow_mut();
                st.p_area = 0;
                st.p_index = 2;
                drop(st);
                self.render_player();
            }
            _ => {}
        }
        self.tv(|t| {
            t.set_screen(scr);
            t.set_rail_focus(false);
        });
    }

    fn rail_key(self: &Rc<Self>, k: K) -> bool {
        let mut st = self.st.borrow_mut();
        match k {
            K::Up => st.rail_idx = (st.rail_idx - 1).max(0),
            K::Down => st.rail_idx = (st.rail_idx + 1).min(4),
            K::Right => st.rail = false,
            K::Ok => {
                let i = st.rail_idx;
                drop(st);
                match i {
                    0 => self.go_screen(SCR_SEARCH),
                    1 => self.go_screen(SCR_HOME),
                    2 => self.go_screen(SCR_ROWS),
                    4 => {
                        self.st.borrow_mut().help = true;
                        self.tv(|t| t.set_help(true));
                    }
                    _ => {
                        if self.st.borrow().cur.is_some() {
                            self.go_screen(SCR_PLAYER);
                        } else {
                            self.toast(tr("Nothing is playing yet", "Non stai ascoltando niente"));
                        }
                    }
                }
                return true;
            }
            K::Back => st.rail = false,
            _ => {}
        }
        let (r, i) = (st.rail, st.rail_idx);
        drop(st);
        self.tv(|t| {
            t.set_rail_focus(r);
            t.set_rail_index(i);
        });
        true
    }

    // -----------------------------------------------------------------------
    // Righe di card (home, libreria, genere, risultati)
    // -----------------------------------------------------------------------

    fn list_key(self: &Rc<Self>, k: K) -> bool {
        if self.st.borrow().rail {
            return self.rail_key(k);
        }
        if self.st.borrow().screen == SCR_SEARCH {
            return self.search_key(k);
        }
        let (row, nrows) = {
            let st = self.st.borrow();
            (st.row, st.rows.len() as i32)
        };
        if nrows == 0 {
            if k == K::Left {
                self.open_rail();
                return true;
            }
            return k != K::Back || self.back_from_list();
        }
        let ncols = self.st.borrow().rows.get(row as usize).map(|r| r.items.len() as i32).unwrap_or(0);
        let col = self.st.borrow().cols.get(row as usize).copied().unwrap_or(0);
        match k {
            K::Left => {
                if col == 0 {
                    self.open_rail();
                } else {
                    self.set_col(row, col - 1);
                }
            }
            K::Right => self.set_col(row, (col + 1).min(ncols - 1)),
            K::Up => {
                if row > 0 {
                    self.set_row(row - 1);
                }
            }
            K::Down => {
                if row + 1 < nrows {
                    self.set_row(row + 1);
                }
            }
            K::Ok => {
                if let Some((it, all)) = self.focused_item() {
                    self.activate(it, all);
                }
            }
            K::Long => {
                if let Some((it, all)) = self.focused_item() {
                    self.open_menu(it, all);
                }
            }
            K::Back => return self.back_from_list(),
            _ => {}
        }
        true
    }

    fn back_from_list(self: &Rc<Self>) -> bool {
        let (scr, row) = {
            let st = self.st.borrow();
            (st.screen, st.row)
        };
        if row > 0 {
            self.set_row(0);
            return true;
        }
        if scr != SCR_HOME {
            self.go_screen(SCR_HOME);
            return true;
        }
        if self.st.borrow().cur.is_some() {
            self.go_screen(SCR_PLAYER);
            return true;
        }
        // Home, in cima, niente in riproduzione: esci dall'app
        false
    }

    fn open_rail(&self) {
        let mut st = self.st.borrow_mut();
        st.rail = true;
        st.rail_idx = match st.screen {
            SCR_SEARCH => 0,
            SCR_ROWS => 2,
            _ => 1,
        };
        let i = st.rail_idx;
        drop(st);
        self.tv(|t| {
            t.set_rail_focus(true);
            t.set_rail_index(i);
        });
    }

    fn focused_item(&self) -> Option<(Item, Vec<Item>)> {
        let st = self.st.borrow();
        let (rows, row, cols) = if st.screen == SCR_SEARCH {
            (&st.search_rows, st.search_row - 1, &st.search_cols)
        } else {
            (&st.rows, st.row, &st.cols)
        };
        let r = rows.get(row.max(0) as usize)?;
        let c = cols.get(row.max(0) as usize).copied().unwrap_or(0);
        Some((r.items.get(c as usize)?.clone(), r.items.clone()))
    }

    fn set_row(self: &Rc<Self>, r: i32) {
        self.st.borrow_mut().row = r;
        self.tv(|t| t.set_row(r));
    }

    fn set_col(self: &Rc<Self>, row: i32, c: i32) {
        let search = self.st.borrow().screen == SCR_SEARCH;
        {
            let mut st = self.st.borrow_mut();
            let cols = if search { &mut st.search_cols } else { &mut st.cols };
            if let Some(x) = cols.get_mut(row as usize) {
                *x = c;
            }
        }
        // aggiorna solo la riga interessata
        let m = self.win.global::<Tv>().get_rows();
        if let Some(mut r) = m.row_data(row as usize) {
            r.col = c;
            m.set_row_data(row as usize, r);
        }
    }

    /// OK su una card o su un brano.
    fn activate(self: &Rc<Self>, it: Item, all: Vec<Item>) {
        match it {
            Item::Track(t) => {
                let tracks: Vec<Track> = all.iter().filter_map(|x| if let Item::Track(t) = x { Some(t.clone()) } else { None }).collect();
                let idx = tracks.iter().position(|x| x.id == t.id).unwrap_or(0);
                let from_search = self.st.borrow().screen == SCR_SEARCH;
                if from_search {
                    self.play_tracks(vec![t], 0);
                } else {
                    self.play_tracks(tracks, idx);
                }
            }
            Item::Card(c) => self.open_card(c),
        }
    }

    fn card_rows(self: &Rc<Self>, rows: &[RowDef], cols: &[i32]) -> ModelRc<TvRow> {
        let mut out = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let cards: Vec<CardRow> = r.items.iter().map(|it| self.item_card(it)).collect();
            let m = Rc::new(VecModel::from(cards));
            self.st.borrow_mut().card_models.push(Rc::downgrade(&m));
            out.push(TvRow { title: ss(&r.title), cards: ModelRc::from(m), col: cols.get(i).copied().unwrap_or(0) });
        }
        ModelRc::new(VecModel::from(out))
    }

    fn item_card(self: &Rc<Self>, it: &Item) -> CardRow {
        match it {
            Item::Card(c) => {
                let img = if c.thumb.is_empty() { None } else { self.image(&c.thumb, SZ_CARD) };
                CardRow {
                    kind: ss(if c.kind == CardKind::LocalPlaylist && c.id == NEW_PLAYLIST_ID { "new" } else { c.kind.as_str() }),
                    id: ss(&c.id),
                    title: ss(&c.title),
                    subtitle: ss(&c.subtitle),
                    has_cover: img.is_some(),
                    cover: img.unwrap_or_default(),
                    cover_url: ss(format!("{SZ_CARD}|{}", c.thumb)),
                    round: c.kind == CardKind::Artist,
                    tint: if c.color != 0 { rgb(c.color) } else { rgb(0x241D2F) },
                    mosaic: ModelRc::default(),
                }
            }
            Item::Track(t) => {
                let img = self.image(&big_thumb(t), SZ_CARD);
                CardRow {
                    kind: ss("track"),
                    id: ss(&t.id),
                    title: ss(&t.title),
                    subtitle: ss(&t.artists),
                    has_cover: img.is_some(),
                    cover: img.unwrap_or_default(),
                    cover_url: ss(format!("{SZ_CARD}|{}", big_thumb(t))),
                    round: false,
                    tint: rgb(0x241D2F),
                    mosaic: ModelRc::default(),
                }
            }
        }
    }

    fn show_rows(self: &Rc<Self>, rows: Vec<RowDef>, keep_focus: bool) {
        let (row, cols) = {
            let mut st = self.st.borrow_mut();
            let n = rows.len();
            if !keep_focus || st.cols.len() != n {
                st.cols = vec![0; n];
                st.row = 0;
            }
            st.row = st.row.min(n.saturating_sub(1) as i32);
            st.rows = rows.clone();
            (st.row, st.cols.clone())
        };
        let m = self.card_rows(&rows, &cols);
        self.tv(|t| {
            t.set_rows(m);
            t.set_row(row);
            t.set_message(ss(""));
        });
    }

    fn load_home(self: &Rc<Self>) {
        let db = &self.svc.db;
        let mut rows = Vec::new();
        let mixes = {
            let mut st = self.st.borrow_mut();
            mixes::mix_defs(db, &mut st.rng)
        };
        if !mixes.is_empty() {
            rows.push(RowDef {
                title: tr("Your mixes", "I tuoi mix").into(),
                items: mixes
                    .into_iter()
                    .map(|m| Item::Card(Card { kind: CardKind::Mix, id: m.id, title: m.title, subtitle: m.subtitle, thumb: big_thumb(&m.seed), color: 0 }))
                    .collect(),
            });
        }
        let mut lib = vec![Item::Card(Card { kind: CardKind::Liked, id: "liked".into(), title: tr("Favorites", "Preferiti").into(), subtitle: tf!("{} songs", "{} brani", db.liked_count()), thumb: String::new(), color: 0 })];
        for p in db.playlists().unwrap_or_default() {
            lib.push(Item::Card(Card { kind: CardKind::LocalPlaylist, id: p.id.to_string(), title: p.name, subtitle: tf!("Playlist · {} songs", "Playlist · {} brani", p.count), thumb: p.covers.first().cloned().unwrap_or_default(), color: 0 }));
        }
        lib.push(new_playlist_card());
        rows.push(RowDef { title: tr("Your playlists", "Le tue playlist").into(), items: lib });
        let recent = db.recent(14).unwrap_or_default();
        if !recent.is_empty() {
            rows.push(RowDef { title: tr("Recently played", "Ascoltati di recente").into(), items: recent.into_iter().map(Item::Track).collect() });
        }
        rows.extend(self.st.borrow().explore.iter().cloned());
        let keep = self.st.borrow().screen == SCR_HOME && !self.st.borrow().home_rows.is_empty() && self.st.borrow().home_rows.len() == rows.len();
        self.st.borrow_mut().home_rows = rows.clone();
        if self.st.borrow().screen == SCR_HOME {
            self.show_rows(rows, keep);
        }
    }

    fn load_library(self: &Rc<Self>) {
        let db = &self.svc.db;
        let mut rows = Vec::new();
        let mut lib = vec![Item::Card(Card { kind: CardKind::Liked, id: "liked".into(), title: tr("Favorites", "Preferiti").into(), subtitle: tf!("{} songs", "{} brani", db.liked_count()), thumb: String::new(), color: 0 })];
        for p in db.playlists().unwrap_or_default() {
            lib.push(Item::Card(Card { kind: CardKind::LocalPlaylist, id: p.id.to_string(), title: p.name, subtitle: tf!("Playlist · {} songs", "Playlist · {} brani", p.count), thumb: p.covers.first().cloned().unwrap_or_default(), color: 0 }));
        }
        lib.push(new_playlist_card());
        rows.push(RowDef { title: tr("Playlists", "Playlist").into(), items: lib });
        let liked = db.liked_tracks().unwrap_or_default();
        if !liked.is_empty() {
            rows.push(RowDef { title: tr("Favorite songs", "Brani preferiti").into(), items: liked.into_iter().map(Item::Track).collect() });
        }
        let most = db.most_played(14).unwrap_or_default();
        if !most.is_empty() {
            rows.push(RowDef { title: tr("Your most played", "I tuoi più ascoltati").into(), items: most.into_iter().map(Item::Track).collect() });
        }
        self.st.borrow_mut().rows_heading = tr("Your library", "La tua libreria").into();
        self.tv(|t| t.set_heading(ss(tr("Your library", "La tua libreria"))));
        self.show_rows(rows, false);
    }

    fn fetch_explore(self: &Rc<Self>) {
        if self.st.borrow().explore_loading {
            return;
        }
        self.st.borrow_mut().explore_loading = true;
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let ex = svc.yt.explore().await;
            ui(move |c| {
                let mut rows = Vec::new();
                if !ex.top_tracks.is_empty() {
                    rows.push(RowDef { title: tr("Top songs", "Top brani").into(), items: ex.top_tracks.into_iter().map(Item::Track).collect() });
                }
                if !ex.new_albums.is_empty() {
                    rows.push(RowDef { title: tr("New releases", "Nuove uscite").into(), items: ex.new_albums.into_iter().map(Item::Card).collect() });
                }
                if !ex.moods.is_empty() {
                    rows.push(RowDef { title: tr("Moods & moments", "Mood e momenti").into(), items: ex.moods.into_iter().map(Item::Card).collect() });
                }
                if !ex.chart_playlists.is_empty() {
                    rows.push(RowDef { title: tr("Charts", "Classifiche").into(), items: ex.chart_playlists.into_iter().map(Item::Card).collect() });
                }
                if !ex.genres.is_empty() {
                    rows.push(RowDef { title: tr("Genres", "Generi").into(), items: ex.genres.into_iter().map(Item::Card).collect() });
                }
                {
                    let mut st = c.st.borrow_mut();
                    st.explore = rows;
                    st.explore_loading = false;
                }
                c.load_home();
            });
        });
    }

    // -----------------------------------------------------------------------
    // Ricerca con tastiera a schermo
    // -----------------------------------------------------------------------

    const KEYS: &'static str = "abcdefghijklmnopqrstuvwxyz1234567890";

    fn search_key(self: &Rc<Self>, k: K) -> bool {
        let (row, key) = {
            let st = self.st.borrow();
            (st.search_row, st.key_idx)
        };
        if row == 0 {
            // tastiera: 36 tasti in 10 colonne + Spazio (36) e Cancella (37)
            let mut ki = key;
            match k {
                K::Left => {
                    if ki == 36 {
                        ki = 35;
                    } else if ki == 37 {
                        ki = 36;
                    } else if ki % 10 == 0 {
                        self.open_rail();
                        return true;
                    } else {
                        ki -= 1;
                    }
                }
                K::Right => {
                    ki = match ki {
                        35 => 36,
                        36 => 37,
                        37 => 37,
                        x if x % 10 == 9 => x,
                        x => x + 1,
                    }
                }
                K::Up => {
                    ki = match ki {
                        36 => 26,
                        37 => 28,
                        x if x >= 10 => x - 10,
                        x => x,
                    }
                }
                K::Down => {
                    if ki < 26 {
                        ki += 10;
                    } else if ki < 36 {
                        if ki >= 30 { ki = if ki < 32 { 36 } else { 37 } } else { ki += 10 }
                        if ki >= 36 && !(ki == 36 || ki == 37) {
                            ki = 36;
                        }
                    } else if !self.st.borrow().search_rows.is_empty() {
                        self.st.borrow_mut().search_row = 1;
                        self.tv(|t| t.set_row(1));
                        return true;
                    }
                    ki = ki.min(37);
                }
                K::Ok => {
                    match ki {
                        36 => self.type_char(" "),
                        37 => self.backspace(),
                        x => {
                            let c: String = Self::KEYS.chars().nth(x as usize).map(|c| c.to_string()).unwrap_or_default();
                            self.type_char(&c);
                        }
                    }
                    return true;
                }
                K::Back => {
                    if self.st.borrow().query.is_empty() {
                        self.go_screen(SCR_HOME);
                    } else {
                        self.backspace();
                    }
                    return true;
                }
                _ => {}
            }
            self.st.borrow_mut().key_idx = ki;
            self.tv(|t| t.set_key_index(ki));
            return true;
        }
        // righe dei risultati
        let r = row - 1;
        let nrows = self.st.borrow().search_rows.len() as i32;
        let ncols = self.st.borrow().search_rows.get(r as usize).map(|x| x.items.len() as i32).unwrap_or(0);
        let col = self.st.borrow().search_cols.get(r as usize).copied().unwrap_or(0);
        match k {
            K::Left => {
                if col == 0 {
                    self.open_rail();
                } else {
                    self.set_col(r, col - 1);
                }
            }
            K::Right => self.set_col(r, (col + 1).min(ncols - 1)),
            K::Up => {
                self.st.borrow_mut().search_row = row - 1;
                self.tv(|t| t.set_row(row - 1));
            }
            K::Down => {
                if r + 1 < nrows {
                    self.st.borrow_mut().search_row = row + 1;
                    self.tv(|t| t.set_row(row + 1));
                }
            }
            K::Ok => {
                if let Some((it, all)) = self.focused_item() {
                    self.activate(it, all);
                }
            }
            K::Long => {
                if let Some((it, all)) = self.focused_item() {
                    self.open_menu(it, all);
                }
            }
            K::Back => {
                self.st.borrow_mut().search_row = 0;
                self.tv(|t| t.set_row(0));
            }
            _ => {}
        }
        true
    }

    fn type_char(self: &Rc<Self>, c: &str) {
        self.st.borrow_mut().query.push_str(c);
        self.query_changed();
    }

    fn backspace(self: &Rc<Self>) {
        self.st.borrow_mut().query.pop();
        self.query_changed();
    }

    fn query_changed(self: &Rc<Self>) {
        let q = self.st.borrow().query.clone();
        self.tv(|t| t.set_query(ss(&q)));
        if q.trim().is_empty() {
            self.st.borrow_mut().search_rows.clear();
            self.render_search();
            return;
        }
        let t = slint::Timer::default();
        t.start(slint::TimerMode::SingleShot, Duration::from_millis(650), move || ui(|c| c.run_search()));
        self.st.borrow_mut().search_timer = Some(t);
    }

    fn run_search(self: &Rc<Self>) {
        let q = self.st.borrow().query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let tok = {
            let mut st = self.st.borrow_mut();
            st.search_gen += 1;
            st.search_loading = true;
            st.search_gen
        };
        self.tv(|t| t.set_loading(true));
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let (tr_, vi, al, ar) = tokio::join!(svc.yt.search_tracks(&q), svc.yt.search_videos(&q), svc.yt.search_albums(&q), svc.yt.search_artists(&q));
            ui(move |c| {
                if c.st.borrow().search_gen != tok {
                    return;
                }
                let mut rows = Vec::new();
                if let Ok(v) = tr_ {
                    if !v.is_empty() {
                        rows.push(RowDef { title: tr("Songs", "Brani").into(), items: v.into_iter().take(20).map(Item::Track).collect() });
                    }
                }
                if let Ok(v) = vi {
                    if !v.is_empty() {
                        rows.push(RowDef { title: tr("Videos & uploads", "Video e upload").into(), items: v.into_iter().take(20).map(Item::Track).collect() });
                    }
                }
                if let Ok(v) = ar {
                    if !v.is_empty() {
                        rows.push(RowDef { title: tr("Artists", "Artisti").into(), items: v.into_iter().take(15).map(Item::Card).collect() });
                    }
                }
                if let Ok(v) = al {
                    if !v.is_empty() {
                        rows.push(RowDef { title: tr("Albums", "Album").into(), items: v.into_iter().take(15).map(Item::Card).collect() });
                    }
                }
                let empty = rows.is_empty();
                {
                    let mut st = c.st.borrow_mut();
                    st.search_loading = false;
                    st.search_cols = vec![0; rows.len()];
                    st.search_rows = rows;
                    st.search_msg = if empty { tf!("No results for \"{q}\"", "Nessun risultato per \"{q}\"") } else { String::new() };
                    if st.search_row > st.search_rows.len() as i32 {
                        st.search_row = 0;
                    }
                }
                c.render_search();
            });
        });
    }

    fn render_search(self: &Rc<Self>) {
        let (rows, cols, row, key, q, loading, msg) = {
            let st = self.st.borrow();
            (st.search_rows.clone(), st.search_cols.clone(), st.search_row, st.key_idx, st.query.clone(), st.search_loading, st.search_msg.clone())
        };
        let m = self.card_rows(&rows, &cols);
        self.tv(|t| {
            t.set_rows(m);
            t.set_row(row);
            t.set_key_index(key);
            t.set_query(ss(&q));
            t.set_loading(loading);
            t.set_message(ss(&msg));
        });
    }

    // -----------------------------------------------------------------------
    // Menu "tieni premuto OK"
    // -----------------------------------------------------------------------

    fn open_menu(self: &Rc<Self>, it: Item, all: Vec<Item>) {
        let mut items: Vec<(String, MenuAction)> = Vec::new();
        let title;
        match &it {
            Item::Track(t) => {
                title = t.title.clone();
                items.push((tr("Play", "Riproduci").into(), MenuAction::Play(it.clone(), all)));
                items.push((tr("Play next", "Suona dopo").into(), MenuAction::PlayNext(t.clone())));
                items.push((tr("Add to queue", "Aggiungi alla coda").into(), MenuAction::AddQueue(t.clone())));
                let liked = self.st.borrow().liked.contains(&t.id);
                items.push((if liked { tr("Remove from Favorites", "Rimuovi dai Preferiti") } else { tr("Add to Favorites", "Aggiungi ai Preferiti") }.into(), MenuAction::Like(t.clone())));
                items.push((tr("Song radio", "Radio dal brano").into(), MenuAction::Radio(t.clone())));
                items.push((tr("Add to playlist…", "Aggiungi a playlist…").into(), MenuAction::PickPlaylist(t.clone())));
                // nel dettaglio di una tua playlist: togli il brano
                let in_pl = self.st.borrow().detail.as_ref().filter(|d| d.kind == CardKind::LocalPlaylist && self.st.borrow().screen == SCR_DETAIL).and_then(|d| d.id.parse::<i64>().ok());
                if let Some(pl) = in_pl {
                    items.push((tr("Remove from this playlist", "Togli da questa playlist").into(), MenuAction::RemoveFrom(pl, t.id.clone())));
                }
            }
            Item::Card(c) => {
                if c.kind == CardKind::LocalPlaylist && c.id == NEW_PLAYLIST_ID {
                    self.open_dlg(DlgPurpose::NewPlaylist(None));
                    return;
                }
                title = c.title.clone();
                items.push((tr("Open", "Apri").into(), MenuAction::Open(c.clone())));
                items.push((tr("Play", "Riproduci").into(), MenuAction::Play(it.clone(), vec![])));
                if c.kind == CardKind::LocalPlaylist {
                    if let Ok(id) = c.id.parse::<i64>() {
                        items.push((tr("Rename", "Rinomina").into(), MenuAction::RenamePlaylist(id)));
                        items.push((tr("Delete playlist", "Elimina playlist").into(), MenuAction::AskDelete(id)));
                    }
                }
            }
        }
        self.show_menu(title, items);
    }

    fn show_menu(self: &Rc<Self>, title: String, items: Vec<(String, MenuAction)>) {
        {
            let mut st = self.st.borrow_mut();
            st.menu = Some((title.clone(), items.clone()));
            st.menu_idx = 0;
        }
        let labels: Vec<SharedString> = items.iter().map(|x| ss(&x.0)).collect();
        self.tv(|t| {
            t.set_menu_title(ss(&title));
            t.set_menu_items(ModelRc::new(VecModel::from(labels)));
            t.set_menu_index(0);
            t.set_menu_open(true);
        });
    }

    fn menu_key(self: &Rc<Self>, k: K) {
        let n = self.st.borrow().menu.as_ref().map(|m| m.1.len() as i32).unwrap_or(0);
        let mut i = self.st.borrow().menu_idx;
        match k {
            K::Up => i = (i - 1).max(0),
            K::Down => i = (i + 1).min(n - 1),
            K::Back | K::Left => {
                self.close_menu();
                return;
            }
            K::Ok => {
                let action = self.st.borrow().menu.as_ref().and_then(|m| m.1.get(i as usize).map(|x| x.1.clone()));
                self.close_menu();
                if let Some(a) = action {
                    self.run_action(a);
                }
                return;
            }
            _ => {}
        }
        self.st.borrow_mut().menu_idx = i;
        self.tv(|t| t.set_menu_index(i));
    }

    fn close_menu(&self) {
        self.st.borrow_mut().menu = None;
        self.tv(|t| t.set_menu_open(false));
    }

    fn run_action(self: &Rc<Self>, a: MenuAction) {
        match a {
            MenuAction::Play(it, all) => match it {
                Item::Card(c) => self.play_card(c),
                t => self.activate(t, all),
            },
            MenuAction::Open(c) => self.open_card(c),
            MenuAction::PlayNext(t) => {
                if self.st.borrow().queue.is_empty() {
                    self.play_tracks(vec![t], 0);
                } else {
                    let mut st = self.st.borrow_mut();
                    let p = st.qpos + 1;
                    st.queue.insert(p, t);
                    drop(st);
                    self.toast(tr("Playing next", "Suona dopo questo brano"));
                }
            }
            MenuAction::AddQueue(t) => {
                if self.st.borrow().queue.is_empty() {
                    self.play_tracks(vec![t], 0);
                } else {
                    self.st.borrow_mut().queue.push(t);
                    self.toast(tr("Added to queue", "Aggiunto alla coda"));
                }
            }
            MenuAction::Like(t) => self.toggle_like(&t),
            MenuAction::Radio(t) => self.start_radio(t),
            MenuAction::AddTo(t, pl) => {
                let name = self.svc.db.playlist_name(pl).unwrap_or_default();
                match self.svc.db.add_to_playlist(pl, &t) {
                    Ok(true) => self.toast(tf!("Added to {name}", "Aggiunto a {name}")),
                    _ => self.toast(tf!("Already in {name}", "Già presente in {name}")),
                }
                self.refresh_lists();
            }
            MenuAction::PickPlaylist(t) => {
                let mut items = vec![(tr("+  New playlist", "+  Nuova playlist").to_string(), MenuAction::NewPlaylist(Some(t.clone())))];
                for p in self.svc.db.playlists().unwrap_or_default() {
                    items.push((p.name.clone(), MenuAction::AddTo(t.clone(), p.id)));
                }
                self.show_menu(tr("Add to playlist", "Aggiungi a playlist").into(), items);
            }
            MenuAction::NewPlaylist(t) => self.open_dlg(DlgPurpose::NewPlaylist(t)),
            MenuAction::RenamePlaylist(id) => self.open_dlg(DlgPurpose::Rename(id)),
            MenuAction::AskDelete(id) => {
                let name = self.svc.db.playlist_name(id).unwrap_or_default();
                let items = vec![
                    (tr("Cancel", "Annulla").to_string(), MenuAction::Cancel),
                    (tr("Delete", "Elimina").to_string(), MenuAction::DeletePlaylist(id)),
                ];
                self.show_menu(tf!("Delete \"{name}\"?", "Eliminare \"{name}\"?"), items);
            }
            MenuAction::DeletePlaylist(id) => {
                if self.svc.db.delete_playlist(id).is_ok() {
                    self.toast(tr("Playlist deleted", "Playlist eliminata"));
                    let open = self.st.borrow().detail.as_ref().is_some_and(|d| d.kind == CardKind::LocalPlaylist && d.id == id.to_string());
                    if open && self.st.borrow().screen == SCR_DETAIL {
                        let prev = self.st.borrow().prev_screen;
                        self.go_screen(if prev == SCR_DETAIL || prev == SCR_PLAYER { SCR_HOME } else { prev });
                    } else {
                        self.refresh_lists();
                    }
                }
            }
            MenuAction::RemoveFrom(pl, track_id) => {
                if self.svc.db.remove_from_playlist(pl, &track_id).is_ok() {
                    self.toast(tr("Removed from the playlist", "Tolto dalla playlist"));
                    let mut st = self.st.borrow_mut();
                    if let Some(d) = st.detail.as_mut() {
                        d.tracks.retain(|t| t.id != track_id);
                        let n = d.tracks.len() as i32;
                        st.d_focus = st.d_focus.min(n - 1).max(-1);
                    }
                    drop(st);
                    self.render_detail();
                }
            }
            MenuAction::Cancel => {}
        }
    }

    // -----------------------------------------------------------------------
    // Dettaglio (album, playlist, artista, mix, preferiti, genere)
    // -----------------------------------------------------------------------

    fn open_card(self: &Rc<Self>, c: Card) {
        if c.kind == CardKind::LocalPlaylist && c.id == NEW_PLAYLIST_ID {
            self.open_dlg(DlgPurpose::NewPlaylist(None));
            return;
        }
        if c.kind == CardKind::Genre {
            self.open_genre(c);
            return;
        }
        let tok = {
            let mut st = self.st.borrow_mut();
            st.detail_gen += 1;
            if st.screen != SCR_DETAIL && st.screen != SCR_PLAYER {
                st.prev_screen = st.screen;
            }
            st.screen = SCR_DETAIL;
            st.d_focus = -1;
            st.detail = Some(Detail { kind: c.kind, id: c.id.clone(), title: c.title.clone(), subtitle: c.subtitle.clone(), thumb: c.thumb.clone(), round: c.kind == CardKind::Artist, tracks: vec![] });
            st.detail_gen
        };
        self.render_detail();
        self.tv(|t| {
            t.set_screen(SCR_DETAIL);
            t.set_rail_focus(false);
        });
        let local: Option<Vec<Track>> = match c.kind {
            CardKind::Liked => Some(self.svc.db.liked_tracks().unwrap_or_default()),
            CardKind::LocalPlaylist => Some(self.svc.db.playlist_tracks(c.id.parse().unwrap_or(0)).unwrap_or_default()),
            CardKind::Downloads => Some(self.svc.db.downloaded_tracks().unwrap_or_default()),
            _ => None,
        };
        if let Some(t) = local {
            self.set_detail_tracks(tok, t, None, None);
            return;
        }
        let mix = if c.kind == CardKind::Mix {
            let mut st = self.st.borrow_mut();
            mixes::mix_defs(&self.svc.db, &mut st.rng).into_iter().find(|m| m.id == c.id)
        } else {
            None
        };
        let rs = self.st.borrow_mut().rng.next();
        let svc = self.svc.clone();
        let kind = c.kind;
        let id = c.id.clone();
        self.rt.spawn(async move {
            let r: anyhow::Result<(Vec<Track>, Option<String>, Option<String>)> = async {
                Ok(match kind {
                    CardKind::Album => {
                        let a = svc.yt.album(&id).await?;
                        (a.tracks, Some(a.subtitle), Some(a.thumb))
                    }
                    CardKind::Playlist => {
                        let p = svc.yt.playlist(&id).await?;
                        (p.tracks, Some(p.subtitle), Some(p.thumb))
                    }
                    CardKind::Artist => {
                        let a = svc.yt.artist(&id).await?;
                        (a.tracks, Some(a.subtitle), Some(a.thumb))
                    }
                    CardKind::Mix => {
                        let m = mix.ok_or_else(|| anyhow::anyhow!("mix"))?;
                        let radio = svc.yt.radio(&m.seed.id).await.unwrap_or_default();
                        (mixes::blend(&m.seed, radio, &m.mine, rs), None, None)
                    }
                    _ => anyhow::bail!("tipo"),
                })
            }
            .await;
            ui(move |c| match r {
                Ok((t, sub, thumb)) => c.set_detail_tracks(tok, t, sub, thumb),
                Err(e) => {
                    c.toast(tf!("Couldn't load it ({e})", "Non sono riuscito a caricarlo ({e})"));
                }
            });
        });
    }

    fn set_detail_tracks(self: &Rc<Self>, tok: u64, tracks: Vec<Track>, sub: Option<String>, thumb: Option<String>) {
        {
            let mut st = self.st.borrow_mut();
            if st.detail_gen != tok {
                return;
            }
            if let Some(d) = st.detail.as_mut() {
                d.tracks = tracks;
                if let Some(s) = sub {
                    d.subtitle = s;
                }
                if let Some(t) = thumb.filter(|t| !t.is_empty()) {
                    d.thumb = t;
                }
                if d.thumb.is_empty() {
                    d.thumb = d.tracks.first().map(big_thumb).unwrap_or_default();
                }
            }
        }
        self.render_detail();
    }

    fn render_detail(self: &Rc<Self>) {
        let Some(d) = self.st.borrow().detail.clone() else { return };
        let img = if d.thumb.is_empty() { None } else { self.image(&d.thumb, SZ_BIG) };
        let pid = self.st.borrow().cur.as_ref().map(|t| t.id.clone()).unwrap_or_default();
        let rows: Vec<TrackRow> = d.tracks.iter().enumerate().map(|(i, t)| self.track_row(t, i as i32 + 1, &pid)).collect();
        let m = Rc::new(VecModel::from(rows));
        self.st.borrow_mut().track_models.push(Rc::downgrade(&m));
        let f = self.st.borrow().d_focus;
        let local = matches!(d.kind, CardKind::Liked | CardKind::LocalPlaylist | CardKind::Downloads);
        let empty = if !local || !d.tracks.is_empty() {
            String::new()
        } else if d.kind == CardKind::Liked {
            tr("No songs yet. Hold OK on any song to add it to Favorites.", "Ancora nessun brano. Tieni premuto OK su un brano per aggiungerlo ai Preferiti.").to_string()
        } else {
            tr("This playlist is empty.", "Questa playlist è vuota.").to_string()
        };
        self.tv(|t| {
            t.set_d_empty(ss(empty));
            t.set_d_can_save(!local);
            t.set_d_title(ss(&d.title));
            t.set_d_subtitle(ss(&d.subtitle));
            t.set_d_round(d.round);
            t.set_d_has_cover(img.is_some());
            t.set_d_cover(img.unwrap_or_default());
            t.set_d_tracks(ModelRc::from(m));
            t.set_d_focus(f);
        });
    }

    fn track_row(self: &Rc<Self>, t: &Track, num: i32, pid: &str) -> TrackRow {
        let img = self.image(&t.thumb, SZ_ROW);
        let liked = self.st.borrow().liked.contains(&t.id);
        TrackRow {
            id: ss(&t.id),
            title: ss(&t.title),
            artists: ss(&t.artists),
            album: ss(t.album.as_deref().unwrap_or("")),
            duration: ss(fmt_duration(t.duration)),
            year: ss(if t.year > 0 { t.year.to_string() } else { String::new() }),
            has_cover: img.is_some(),
            cover: img.unwrap_or_default(),
            cover_url: ss(format!("{SZ_ROW}|{}", t.thumb)),
            liked,
            downloaded: false,
            video: t.is_video,
            playing: !pid.is_empty() && t.id == pid,
            num,
        }
    }

    fn detail_key(self: &Rc<Self>, k: K) -> bool {
        let n = self.st.borrow().detail.as_ref().map(|d| d.tracks.len() as i32).unwrap_or(0);
        let mut f = self.st.borrow().d_focus;
        match k {
            K::Up => {
                if f > 0 {
                    f -= 1;
                } else if f == 0 {
                    f = -1;
                }
            }
            K::Down => {
                if f < 0 {
                    if n > 0 {
                        f = 0;
                    }
                } else {
                    f = (f + 1).min(n - 1);
                }
            }
            K::Left => {
                if f < 0 {
                    if f == -1 {
                        self.open_rail_from_detail();
                        return true;
                    }
                    f += 1;
                } else {
                    self.open_rail_from_detail();
                    return true;
                }
            }
            K::Right => {
                if f < 0 {
                    let can_save = !self.st.borrow().detail.as_ref().is_some_and(|d| matches!(d.kind, CardKind::Liked | CardKind::LocalPlaylist | CardKind::Downloads));
                    f = (f - 1).max(if can_save { -3 } else { -2 });
                }
            }
            K::Ok => {
                let d = self.st.borrow().detail.clone();
                if let Some(d) = d {
                    match f {
                        -1 => {
                            if !d.tracks.is_empty() {
                                self.st.borrow_mut().shuffle = false;
                                self.play_tracks(d.tracks.clone(), 0);
                            }
                        }
                        -2 => {
                            if !d.tracks.is_empty() {
                                self.st.borrow_mut().shuffle = true;
                                let i = (self.st.borrow_mut().rng.next() % d.tracks.len() as u64) as usize;
                                self.play_tracks(d.tracks.clone(), i);
                            }
                        }
                        -3 => self.save_detail(),
                        i => {
                            if let Some(_t) = d.tracks.get(i as usize) {
                                self.play_tracks(d.tracks.clone(), i as usize);
                            }
                        }
                    }
                }
                return true;
            }
            K::Long => {
                if f >= 0 {
                    let d = self.st.borrow().detail.clone();
                    if let Some(t) = d.and_then(|d| d.tracks.get(f as usize).cloned()) {
                        self.open_menu(Item::Track(t), vec![]);
                    }
                }
                return true;
            }
            K::Back => {
                let prev = self.st.borrow().prev_screen;
                self.go_screen(if prev == SCR_DETAIL || prev == SCR_PLAYER { SCR_HOME } else { prev });
                return true;
            }
            _ => {}
        }
        self.st.borrow_mut().d_focus = f;
        self.tv(|t| t.set_d_focus(f));
        true
    }

    fn open_rail_from_detail(self: &Rc<Self>) {
        let prev = self.st.borrow().prev_screen;
        self.go_screen(if prev == SCR_DETAIL || prev == SCR_PLAYER { SCR_HOME } else { prev });
        self.open_rail();
    }

    fn save_detail(self: &Rc<Self>) {
        let Some(d) = self.st.borrow().detail.clone() else { return };
        if matches!(d.kind, CardKind::Liked | CardKind::LocalPlaylist) {
            self.toast(tr("It's already in your library", "È già nella tua libreria"));
            return;
        }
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
        self.toast(tf!("Saved \"{}\" ({n} songs)", "Salvata \"{}\" ({n} brani)", d.title));
    }

    // -----------------------------------------------------------------------
    // Playlist: nuova / rinomina (tastiera a schermo)
    // -----------------------------------------------------------------------

    fn refresh_lists(self: &Rc<Self>) {
        let scr = self.st.borrow().screen;
        match scr {
            SCR_HOME => self.load_home(),
            SCR_ROWS => self.load_library(),
            _ => {
                // la Home si ricarica comunque quando ci si torna
                self.st.borrow_mut().home_rows.clear();
            }
        }
    }

    fn open_dlg(self: &Rc<Self>, purpose: DlgPurpose) {
        let text = match &purpose {
            DlgPurpose::NewPlaylist(_) => String::new(),
            DlgPurpose::Rename(id) => self.svc.db.playlist_name(*id).unwrap_or_default(),
        };
        self.st.borrow_mut().dlg = Some(Dlg { text, key: 0, purpose });
        self.render_dlg();
    }

    fn render_dlg(&self) {
        let st = self.st.borrow();
        let Some(d) = st.dlg.as_ref() else {
            drop(st);
            self.tv(|t| t.set_dlg_open(false));
            return;
        };
        let (title, ok, ph) = match &d.purpose {
            DlgPurpose::NewPlaylist(_) => (tr("New playlist", "Nuova playlist"), tr("Create", "Crea"), self.default_playlist_name()),
            DlgPurpose::Rename(_) => (tr("Rename playlist", "Rinomina playlist"), tr("Save", "Salva"), String::new()),
        };
        let (text, key) = (d.text.clone(), d.key);
        drop(st);
        self.tv(|t| {
            t.set_dlg_title(ss(title));
            t.set_dlg_ok(ss(ok));
            t.set_dlg_placeholder(ss(ph));
            t.set_dlg_text(ss(text));
            t.set_dlg_key(key);
            t.set_dlg_open(true);
        });
    }

    fn default_playlist_name(&self) -> String {
        let names: HashSet<String> = self.svc.db.playlists().unwrap_or_default().into_iter().map(|p| p.name).collect();
        let base = tr("My playlist", "La mia playlist");
        (1..).map(|n| if n == 1 { base.to_string() } else { format!("{base} {n}") }).find(|n| !names.contains(n)).unwrap_or_default()
    }

    fn dlg_type(self: &Rc<Self>, c: &str) {
        if let Some(d) = self.st.borrow_mut().dlg.as_mut() {
            if d.text.chars().count() < 40 {
                // iniziale maiuscola, come si scrive un titolo
                if d.text.is_empty() || d.text.ends_with(' ') && d.text.trim().is_empty() {
                    d.text.push_str(&c.to_uppercase());
                } else {
                    d.text.push_str(c);
                }
            }
        }
        self.render_dlg();
    }

    fn dlg_key(self: &Rc<Self>, k: K) {
        let Some(mut ki) = self.st.borrow().dlg.as_ref().map(|d| d.key) else { return };
        // 0..=35 lettere e cifre (10 colonne), 36 Spazio, 37 Cancella, 38 Conferma
        match k {
            K::Left => {
                ki = match ki {
                    36 => 35,
                    37 => 36,
                    38 => 38,
                    x if x % 10 == 0 => x,
                    x => x - 1,
                }
            }
            K::Right => {
                ki = match ki {
                    35 => 36,
                    36 | 37 => 37,
                    38 => 38,
                    x if x % 10 == 9 => x,
                    x => x + 1,
                }
            }
            K::Up => {
                ki = match ki {
                    36 => 26,
                    37 => 28,
                    38 => 36,
                    x if x >= 10 => x - 10,
                    x => x,
                }
            }
            K::Down => {
                ki = match ki {
                    x if x < 20 => x + 10,
                    x if x < 30 => match x % 10 {
                        c if c < 6 => x + 10,
                        6 | 7 => 36,
                        _ => 37,
                    },
                    _ => 38,
                }
            }
            K::Ok => {
                match ki {
                    36 => self.dlg_type(" "),
                    37 => {
                        if let Some(d) = self.st.borrow_mut().dlg.as_mut() {
                            d.text.pop();
                        }
                        self.render_dlg();
                    }
                    38 => self.dlg_confirm(),
                    x => {
                        let c: String = Self::KEYS.chars().nth(x as usize).map(|c| c.to_string()).unwrap_or_default();
                        self.dlg_type(&c);
                    }
                }
                return;
            }
            K::Long => {
                // OK tenuto su Cancella: svuota tutto
                if ki == 37 {
                    if let Some(d) = self.st.borrow_mut().dlg.as_mut() {
                        d.text.clear();
                    }
                    self.render_dlg();
                }
                return;
            }
            K::Back => {
                self.st.borrow_mut().dlg = None;
                self.render_dlg();
                return;
            }
            _ => return,
        }
        if let Some(d) = self.st.borrow_mut().dlg.as_mut() {
            d.key = ki;
        }
        self.tv(|t| t.set_dlg_key(ki));
    }

    fn dlg_confirm(self: &Rc<Self>) {
        let Some(d) = self.st.borrow_mut().dlg.take() else { return };
        self.render_dlg();
        let mut name = d.text.trim().to_string();
        match d.purpose {
            DlgPurpose::NewPlaylist(track) => {
                if name.is_empty() {
                    name = self.default_playlist_name();
                }
                let Ok(id) = self.svc.db.create_playlist(&name) else { return };
                if let Some(t) = track {
                    let _ = self.svc.db.add_to_playlist(id, &t);
                    self.toast(tf!("Created \"{name}\" with this song", "Creata \"{name}\" con questo brano"));
                } else {
                    self.toast(tf!("Created \"{name}\"", "Creata \"{name}\""));
                }
            }
            DlgPurpose::Rename(id) => {
                if name.is_empty() {
                    return;
                }
                if self.svc.db.rename_playlist(id, &name).is_ok() {
                    let open = {
                        let mut st = self.st.borrow_mut();
                        match st.detail.as_mut().filter(|d| d.kind == CardKind::LocalPlaylist && d.id == id.to_string()) {
                            Some(d) => {
                                d.title = name.clone();
                                true
                            }
                            None => false,
                        }
                    };
                    if open {
                        self.render_detail();
                    }
                    self.toast(tf!("Renamed to \"{name}\"", "Rinominata in \"{name}\""));
                }
            }
        }
        self.refresh_lists();
    }

    fn open_genre(self: &Rc<Self>, c: Card) {
        {
            let mut st = self.st.borrow_mut();
            st.prev_screen = st.screen;
            st.screen = SCR_ROWS;
            st.rows_heading = c.title.clone();
        }
        self.tv(|t| {
            t.set_screen(SCR_ROWS);
            t.set_heading(ss(&c.title));
            t.set_loading(true);
        });
        self.show_rows(vec![], false);
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let r = svc.yt.genre(&c.id).await;
            ui(move |c2| {
                c2.tv(|t| t.set_loading(false));
                if let Ok((_, secs)) = r {
                    let rows = secs.into_iter().map(|s| RowDef { title: s.title, items: s.cards.into_iter().map(Item::Card).collect() }).collect();
                    c2.show_rows(rows, false);
                }
            });
        });
    }

    fn play_card(self: &Rc<Self>, c: Card) {
        if c.kind == CardKind::LocalPlaylist && c.id == NEW_PLAYLIST_ID {
            self.open_dlg(DlgPurpose::NewPlaylist(None));
            return;
        }
        let local: Option<Vec<Track>> = match c.kind {
            CardKind::Liked => Some(self.svc.db.liked_tracks().unwrap_or_default()),
            CardKind::LocalPlaylist => Some(self.svc.db.playlist_tracks(c.id.parse().unwrap_or(0)).unwrap_or_default()),
            _ => None,
        };
        if let Some(t) = local {
            if !t.is_empty() {
                self.play_tracks(t, 0);
            }
            return;
        }
        let mix = if c.kind == CardKind::Mix {
            let mut st = self.st.borrow_mut();
            mixes::mix_defs(&self.svc.db, &mut st.rng).into_iter().find(|m| m.id == c.id)
        } else {
            None
        };
        let rs = self.st.borrow_mut().rng.next();
        let svc = self.svc.clone();
        self.toast(tr("Starting…", "Avvio…"));
        self.rt.spawn(async move {
            let t: Vec<Track> = match c.kind {
                CardKind::Album => svc.yt.album(&c.id).await.map(|a| a.tracks).unwrap_or_default(),
                CardKind::Playlist => svc.yt.playlist(&c.id).await.map(|p| p.tracks).unwrap_or_default(),
                CardKind::Artist => svc.yt.artist(&c.id).await.map(|a| a.tracks).unwrap_or_default(),
                CardKind::Mix => match mix {
                    Some(m) => {
                        let radio = svc.yt.radio(&m.seed.id).await.unwrap_or_default();
                        mixes::blend(&m.seed, radio, &m.mine, rs)
                    }
                    None => vec![],
                },
                _ => vec![],
            };
            ui(move |c2| {
                if !t.is_empty() {
                    c2.play_tracks(t, 0);
                }
            });
        });
    }

    // -----------------------------------------------------------------------
    // Player
    // -----------------------------------------------------------------------

    fn player_key(self: &Rc<Self>, k: K, rep: bool) -> bool {
        let area = self.st.borrow().p_area;
        if area == 3 {
            return self.queue_key(k);
        }
        if area == 1 || area == 2 {
            let mut idx = self.st.borrow().p_index;
            let max = if area == 1 { 4 } else { 2 };
            match k {
                K::Left => idx = (idx - 1).max(0),
                K::Right => idx = (idx + 1).min(max),
                K::Down => {
                    if area == 1 {
                        let em = self.st.borrow().end_mode.index();
                        self.set_parea(2, em);
                        return true;
                    }
                }
                K::Up => {
                    if area == 2 {
                        self.set_parea(1, 2);
                    } else {
                        self.set_parea(0, 2);
                    }
                    return true;
                }
                K::Ok => {
                    if area == 2 {
                        self.set_end_mode(idx);
                    } else {
                        match idx {
                            0 => self.toggle_shuffle(),
                            1 => self.prev(),
                            2 => self.play_pause(),
                            3 => self.next(),
                            _ => self.toggle_repeat(),
                        }
                    }
                    return true;
                }
                K::Back => {
                    self.set_parea(0, 2);
                    return true;
                }
                _ => {}
            }
            self.set_parea(area, idx);
            return true;
        }
        // area principale: scorciatoie
        match k {
            K::Ok => self.play_pause(),
            K::Long => {
                let t = self.st.borrow().cur.clone();
                if let Some(t) = t {
                    self.toggle_like(&t);
                }
            }
            K::Up => {
                let qp = self.st.borrow().qpos as i32;
                {
                    let mut st = self.st.borrow_mut();
                    st.show_queue = true;
                    st.queue_focus = qp;
                }
                self.render_queue();
                self.tv(|t| t.set_show_queue(true));
                self.set_parea(3, 0);
            }
            K::Down => self.set_parea(1, 2),
            K::Back => {
                let prev = self.st.borrow().prev_screen;
                self.go_screen(if prev == SCR_PLAYER || prev == SCR_DETAIL { SCR_HOME } else { prev });
            }
            K::Left | K::Right => {
                let dir = if k == K::Right { 1.0 } else { -1.0 };
                if rep {
                    // tenuto premuto: avanti/indietro veloce, sempre più rapido
                    let step = {
                        let mut st = self.st.borrow_mut();
                        st.hold_steps += 1;
                        st.last_lr = None;
                        (4 + st.hold_steps.min(26)) as f64
                    };
                    self.seek_rel(dir * step);
                    return true;
                }
                let name = if k == K::Right { "R" } else { "L" };
                let now = Instant::now();
                let double = {
                    let st = self.st.borrow();
                    st.last_lr.as_ref().filter(|(n, t, _)| n == name && now.duration_since(*t) < Duration::from_millis(380)).map(|x| x.2)
                };
                if let Some(before) = double {
                    // doppio tocco: annulla il salto di 10 s e cambia brano
                    self.st.borrow_mut().last_lr = None;
                    self.seek_abs(before, false);
                    if k == K::Right {
                        self.next();
                    } else {
                        self.prev();
                    }
                    return true;
                }
                let before = self.st.borrow().position;
                self.st.borrow_mut().last_lr = Some((name.to_string(), now, before));
                self.seek_rel(dir * 10.0);
            }
            _ => {}
        }
        true
    }

    fn set_parea(&self, area: i32, idx: i32) {
        {
            let mut st = self.st.borrow_mut();
            st.p_area = area;
            st.p_index = idx;
            if area != 3 {
                st.moving = false;
            }
        }
        self.tv(|t| {
            t.set_p_area(area);
            t.set_p_index(idx);
            if area != 3 {
                t.set_moving(false);
            }
        });
    }

    fn queue_key(self: &Rc<Self>, k: K) -> bool {
        let n = self.st.borrow().queue.len() as i32;
        let (mut f, moving) = {
            let st = self.st.borrow();
            (st.queue_focus, st.moving)
        };
        match k {
            K::Up | K::Down => {
                let to = if k == K::Up { f - 1 } else { f + 1 };
                if to < 0 || to >= n {
                    return true;
                }
                if moving {
                    let mut st = self.st.borrow_mut();
                    let item = st.queue.remove(f as usize);
                    st.queue.insert(to as usize, item);
                    let q = st.qpos as i32;
                    if q == f {
                        st.qpos = to as usize;
                    } else if q == to {
                        st.qpos = f as usize;
                    }
                    st.prefetch = None;
                }
                f = to;
                self.st.borrow_mut().queue_focus = f;
                if moving {
                    self.render_queue();
                }
                self.tv(|t| t.set_queue_focus(f));
            }
            K::Ok => {
                if moving {
                    self.st.borrow_mut().moving = false;
                    self.tv(|t| t.set_moving(false));
                    self.toast(tr("Position saved", "Posizione salvata"));
                } else {
                    self.st.borrow_mut().qpos = f as usize;
                    self.start_current();
                }
            }
            K::Long => {
                self.st.borrow_mut().moving = true;
                self.tv(|t| t.set_moving(true));
                self.toast(tr("Move with ▲ ▼, confirm with OK", "Sposta con ▲ ▼, conferma con OK"));
            }
            K::Back | K::Left => {
                self.st.borrow_mut().show_queue = false;
                self.tv(|t| t.set_show_queue(false));
                self.set_parea(0, 2);
            }
            _ => {}
        }
        true
    }

    fn render_player(self: &Rc<Self>) {
        let (cur, playing, pos, dur, color, wf, liked, shuffle, rep, em, area, idx, showq) = {
            let st = self.st.borrow();
            (
                st.cur.clone(),
                st.playing,
                st.position,
                st.duration,
                st.np_color,
                st.waveform.clone(),
                st.cur.as_ref().map(|t| st.liked.contains(&t.id)).unwrap_or(false),
                st.shuffle,
                st.repeat_one,
                st.end_mode.index(),
                st.p_area,
                st.p_index,
                st.show_queue,
            )
        };
        let Some(t) = cur else {
            self.tv(|t| t.set_has_track(false));
            return;
        };
        let img = self.image(&big_thumb(&t), SZ_BIG);
        let color = self.st.borrow().img_cache.get(&format!("{SZ_BIG}|{}", big_thumb(&t))).map(|e| e.1).unwrap_or(color);
        let mut sub = vec![t.artists.clone()];
        if let Some(a) = &t.album {
            sub.push(a.clone());
        }
        if t.year > 0 {
            sub.push(t.year.to_string());
        }
        self.tv(|x| {
            x.set_has_track(true);
            x.set_np_title(ss(&t.title));
            x.set_np_sub(ss(sub.join(" · ")));
            x.set_np_has_cover(img.is_some());
            x.set_np_cover(img.unwrap_or_default());
            x.set_np_color(rgb(color));
            x.set_np_liked(liked);
            x.set_playing(playing);
            x.set_position(pos as f32);
            x.set_duration(dur as f32);
            x.set_pos_text(ss(fmt_or_zero(pos)));
            x.set_dur_text(ss(fmt_or_zero(dur)));
            x.set_waveform(ModelRc::new(VecModel::from(wf)));
            x.set_shuffle(shuffle);
            x.set_repeat_one(rep);
            x.set_end_mode(em);
            x.set_p_area(area);
            x.set_p_index(idx);
            x.set_show_queue(showq);
        });
        self.render_queue();
    }

    fn render_queue(self: &Rc<Self>) {
        let (q, qpos, qf, mv) = {
            let st = self.st.borrow();
            (st.queue.clone(), st.qpos, st.queue_focus, st.moving)
        };
        let rows: Vec<TrackRow> = q.iter().enumerate().map(|(i, t)| self.track_row(t, i as i32 + 1, "")).collect();
        let m = Rc::new(VecModel::from(rows));
        self.st.borrow_mut().track_models.push(Rc::downgrade(&m));
        self.tv(|t| {
            t.set_queue(ModelRc::from(m));
            t.set_queue_index(qpos as i32);
            t.set_queue_focus(qf);
            t.set_moving(mv);
        });
    }

    fn render_lyrics(self: &Rc<Self>) {
        let l = self.st.borrow().lyrics.clone();
        let rows: Vec<LyricRow> = l.lines.iter().map(|x| LyricRow { text: ss(&x.text), ms: x.time_ms as i32 }).collect();
        self.tv(|t| {
            t.set_lyrics(ModelRc::new(VecModel::from(rows)));
            t.set_lyrics_synced(l.synced);
            t.set_lyric_index(-1);
        });
        self.st.borrow_mut().lyric_idx = -1;
    }

    // -----------------------------------------------------------------------
    // Riproduzione (stesso motore della versione desktop)
    // -----------------------------------------------------------------------

    fn play_tracks(self: &Rc<Self>, tracks: Vec<Track>, idx: usize) {
        if tracks.is_empty() {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            st.original = tracks.clone();
            let mut q = tracks;
            let mut pos = idx.min(q.len() - 1);
            if st.shuffle && q.len() > 1 {
                let first = q.remove(pos);
                st.rng.shuffle(&mut q);
                q.insert(0, first);
                pos = 0;
            }
            st.queue = q;
            st.qpos = pos;
            st.radio_for.clear();
            st.errors = 0;
        }
        self.start_current();
        self.go_screen(SCR_PLAYER);
    }

    fn new_key(&self) -> u64 {
        let mut st = self.st.borrow_mut();
        st.key_seq += 1;
        st.key_seq
    }

    fn start_current(self: &Rc<Self>) {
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
            st.lyric_idx = -1;
            // ferma tutti i download dati al motore (anche il brano gapless in attesa)
            for b in st.cur_buf.drain(..) {
                b.cancel();
            }
            st.playing = true;
        }
        let _ = self.svc.db.add_history(&t);
        self.eng.play();
        self.render_player();
        self.fetch_lyrics(&t);
        self.maybe_radio(false);
        self.open_source(t, key, false, 0.0);
    }

    fn open_source(self: &Rc<Self>, t: Track, key: u64, gapless: bool, start: f64) {
        let cached = self.svc.audio_dir.join(format!("{}.m4a", t.id));
        if cached.exists() {
            self.eng.load(key, Source::File(cached.clone()), start, gapless);
            self.waveform_file(t.id.clone(), cached);
            return;
        }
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
                        c.st.borrow_mut().cur_buf.push(buf.clone());
                        if c.st.borrow().cur_key == key {
                            let mut st = c.st.borrow_mut();
                            if st.duration <= 0.0 && info.duration > 0 {
                                st.duration = info.duration as f64;
                            }
                        }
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
                std::thread::sleep(Duration::from_millis(300));
            }
            if buf.is_large() {
                return;
            }
            let Some(data) = buf.snapshot() else { return };
            let tmp = dir.join(format!("{id}.part"));
            if std::fs::write(&tmp, &data).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join(format!("{id}.m4a")));
            }
            if let Some(p) = engine::compute_peaks(data, 90) {
                ui(move |c| c.set_waveform(&id, p));
            }
        });
    }

    fn waveform_file(&self, id: String, p: PathBuf) {
        std::thread::spawn(move || {
            if let Ok(data) = std::fs::read(&p) {
                if let Some(w) = engine::compute_peaks(data, 90) {
                    ui(move |c| c.set_waveform(&id, w));
                }
            }
        });
    }

    fn set_waveform(&self, id: &str, w: Vec<f32>) {
        if self.st.borrow().cur.as_ref().map(|t| t.id == id).unwrap_or(false) {
            self.st.borrow_mut().waveform = w.clone();
            self.tv(|t| t.set_waveform(ModelRc::new(VecModel::from(w))));
        }
    }

    fn on_engine(self: &Rc<Self>, ev: Event) {
        match ev {
            Event::Started { key } => {
                let pending = self.st.borrow().pending.as_ref().filter(|p| p.key == key).map(|p| p.qpos);
                if let Some(qp) = pending {
                    let t = {
                        let mut st = self.st.borrow_mut();
                        st.pending = None;
                        st.qpos = qp;
                        st.cur_key = key;
                        st.cur = st.queue.get(qp).cloned();
                        st.position = 0.0;
                        st.duration = st.cur.as_ref().map(|t| t.duration as f64).unwrap_or(0.0);
                        st.waveform.clear();
                        st.cur.clone()
                    };
                    if let Some(t) = t {
                        let _ = self.svc.db.add_history(&t);
                        self.render_player();
                        self.fetch_lyrics(&t);
                        self.maybe_radio(false);
                        let p = self.svc.audio_dir.join(format!("{}.m4a", t.id));
                        if p.exists() {
                            self.waveform_file(t.id.clone(), p);
                        }
                    }
                }
                if self.st.borrow().cur_key == key {
                    self.st.borrow_mut().errors = 0;
                }
            }
            Event::Duration { key, secs } => {
                if self.st.borrow().cur_key == key && secs > 1.0 {
                    self.st.borrow_mut().duration = secs;
                    self.tv(|t| {
                        t.set_duration(secs as f32);
                        t.set_dur_text(ss(fmt_or_zero(secs)));
                    });
                }
            }
            Event::NearEnd { key } => {
                if self.st.borrow().cur_key == key {
                    self.queue_next_gapless();
                }
            }
            Event::Finished { key } => {
                if self.st.borrow().cur_key == key && self.st.borrow().pending.is_none() {
                    self.st.borrow_mut().playing = false;
                    self.eng.pause();
                    self.tv(|t| t.set_playing(false));
                }
            }
            Event::Error { key, msg } => {
                if self.st.borrow().pending.as_ref().map(|p| p.key) == Some(key) {
                    self.st.borrow_mut().pending = None;
                    return;
                }
                if self.st.borrow().cur_key != key {
                    return;
                }
                log::warn!("errore riproduzione: {msg}");
                let n = {
                    let mut st = self.st.borrow_mut();
                    st.errors += 1;
                    st.errors
                };
                let title = self.st.borrow().cur.as_ref().map(|t| t.title.clone()).unwrap_or_default();
                self.toast(tf!("Can't play \"{title}\"", "Non riesco a riprodurre \"{title}\""));
                if n <= 3 {
                    let me = Rc::downgrade(self);
                    slint::Timer::single_shot(Duration::from_millis(900), move || {
                        if let Some(c) = me.upgrade() {
                            if c.st.borrow().cur_key == key {
                                c.next();
                            }
                        }
                    });
                }
            }
        }
    }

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
            if self.st.borrow().end_mode == EndMode::Similar {
                self.maybe_radio(true);
            }
            return;
        };
        let Some(t) = self.st.borrow().queue.get(i).cloned() else { return };
        let key = self.new_key();
        self.st.borrow_mut().pending = Some(Pending { key, qpos: i });
        self.open_source(t, key, true, 0.0);
    }

    fn next(self: &Rc<Self>) {
        let (n, q, em) = {
            let st = self.st.borrow();
            (st.queue.len(), st.qpos, st.end_mode)
        };
        if n == 0 {
            return;
        }
        let idx = if q + 1 < n {
            Some(q + 1)
        } else if em == EndMode::Similar {
            None
        } else {
            self.next_index(false)
        };
        match idx {
            Some(i) => {
                self.st.borrow_mut().qpos = i;
                self.start_current();
                self.osd(tf!("▶▶  {}", "▶▶  {}", self.st.borrow().cur.as_ref().map(|t| t.title.clone()).unwrap_or_default()));
            }
            None => {
                self.toast(tr("Finding similar songs…", "Cerco brani simili…"));
                self.maybe_radio(true);
            }
        }
    }

    fn prev(self: &Rc<Self>) {
        let (pos, q) = {
            let st = self.st.borrow();
            (st.position, st.qpos)
        };
        if pos > 3.0 || q == 0 {
            self.seek_abs(0.0, true);
            return;
        }
        self.st.borrow_mut().qpos = q - 1;
        self.start_current();
        self.osd(tf!("◀◀  {}", "◀◀  {}", self.st.borrow().cur.as_ref().map(|t| t.title.clone()).unwrap_or_default()));
    }

    fn play_pause(self: &Rc<Self>) {
        let (has, playing) = {
            let st = self.st.borrow();
            (st.cur.is_some(), st.playing)
        };
        if !has {
            return;
        }
        if playing {
            self.eng.pause();
        } else {
            let alive = self.eng.position().map(|(k, _)| k) == Some(self.st.borrow().cur_key);
            if !alive {
                let (t, pos) = {
                    let st = self.st.borrow();
                    (st.cur.clone(), if st.duration > 0.0 && st.position >= st.duration - 0.6 { 0.0 } else { st.position })
                };
                if let Some(t) = t {
                    let key = self.new_key();
                    self.st.borrow_mut().cur_key = key;
                    self.eng.play();
                    self.open_source(t, key, false, pos);
                }
            } else {
                self.eng.play();
            }
        }
        self.st.borrow_mut().playing = !playing;
        self.tv(|t| t.set_playing(!playing));
        self.osd(if playing { tr("▮▮  Pause", "▮▮  Pausa") } else { tr("▶  Play", "▶  Riproduzione") });
    }

    fn seek_rel(&self, d: f64) {
        let (pos, dur) = {
            let st = self.st.borrow();
            (st.position, st.duration)
        };
        let target = (pos + d).clamp(0.0, (dur - 1.0).max(0.0));
        self.seek_abs(target, false);
        self.osd(if d > 0.0 { format!("+{} s", d as i64) } else { format!("−{} s", (-d) as i64) });
    }

    fn seek_abs(&self, secs: f64, show: bool) {
        self.st.borrow_mut().position = secs;
        self.eng.seek(secs);
        self.tv(|t| {
            t.set_position(secs as f32);
            t.set_pos_text(ss(fmt_or_zero(secs)));
        });
        if show {
            self.osd(tr("◀◀  From the start", "◀◀  Dall'inizio"));
        }
    }

    fn toggle_like(self: &Rc<Self>, t: &Track) {
        let liked = !self.st.borrow().liked.contains(&t.id);
        if self.svc.db.set_liked(t, liked).is_ok() {
            if liked {
                self.st.borrow_mut().liked.insert(t.id.clone());
                self.toast(tr("Added to Favorites", "Aggiunto ai Preferiti"));
            } else {
                self.st.borrow_mut().liked.remove(&t.id);
                self.toast(tr("Removed from Favorites", "Rimosso dai Preferiti"));
            }
        }
        let is_cur = self.st.borrow().cur.as_ref().map(|c| c.id == t.id).unwrap_or(false);
        if is_cur {
            self.tv(|x| x.set_np_liked(liked));
        }
    }

    fn toggle_shuffle(self: &Rc<Self>) {
        let on = !self.st.borrow().shuffle;
        {
            let mut st = self.st.borrow_mut();
            st.shuffle = on;
            if on {
                let p = st.qpos + 1;
                if p < st.queue.len() {
                    let mut rest = st.queue.split_off(p);
                    st.rng.shuffle(&mut rest);
                    st.queue.extend(rest);
                }
            } else if !st.original.is_empty() {
                let cur = st.cur.clone();
                st.queue = st.original.clone();
                if let Some(c) = cur {
                    st.qpos = st.queue.iter().position(|t| t.id == c.id).unwrap_or(0);
                }
            }
            st.prefetch = None;
        }
        self.svc.db.set_setting("shuffle", if on { "1" } else { "0" });
        self.tv(|t| t.set_shuffle(on));
        self.render_queue();
        self.toast(if on { tr("Shuffle on", "Casuale attivo") } else { tr("Shuffle off", "Casuale disattivato") });
    }

    fn toggle_repeat(&self) {
        let on = !self.st.borrow().repeat_one;
        self.st.borrow_mut().repeat_one = on;
        self.tv(|t| t.set_repeat_one(on));
        self.toast(if on { tr("Repeat this song", "Ripeti questo brano") } else { tr("Repeat off", "Ripetizione disattivata") });
    }

    fn set_end_mode(self: &Rc<Self>, i: i32) {
        let m = EndMode::from_index(i);
        self.st.borrow_mut().end_mode = m;
        self.svc.db.set_setting("end_mode", m.as_str());
        self.tv(|t| t.set_end_mode(m.index()));
        self.toast(match m {
            EndMode::Restart => tr("When the queue ends: restart", "A fine coda: ricomincia"),
            EndMode::Similar => tr("When the queue ends: similar songs", "A fine coda: brani simili"),
            EndMode::Stop => tr("When the queue ends: stop", "A fine coda: fermati"),
        });
        self.maybe_radio(false);
    }

    fn start_radio(self: &Rc<Self>, t: Track) {
        let svc = self.svc.clone();
        self.toast(tr("Preparing the radio…", "Preparo la radio…"));
        self.rt.spawn(async move {
            let r = svc.yt.radio(&t.id).await;
            ui(move |c| {
                let mut list = vec![t.clone()];
                if let Ok(v) = r {
                    list.extend(v.into_iter().filter(|x| x.id != t.id));
                }
                c.play_tracks(list, 0);
            });
        });
    }

    /// "Brani simili": quando suona l'ultimo brano, aggiunge radio + tuoi brani.
    fn maybe_radio(self: &Rc<Self>, play_after: bool) {
        let (seed, last, cur) = {
            let st = self.st.borrow();
            if st.end_mode != EndMode::Similar {
                return;
            }
            (st.cur.as_ref().map(|t| t.id.clone()).unwrap_or_default(), st.qpos + 1 >= st.queue.len(), st.cur.clone())
        };
        if !last || seed.is_empty() || (self.st.borrow().radio_for == seed && !play_after) {
            return;
        }
        self.st.borrow_mut().radio_for = seed.clone();
        let first = |a: &str| a.split([',', '&']).next().unwrap_or("").trim().to_lowercase();
        let artists: HashSet<String> = self.st.borrow().queue.iter().rev().take(6).map(|t| first(&t.artists)).collect();
        let mut mine = self.svc.db.liked_tracks().unwrap_or_default();
        mine.extend(self.svc.db.played_with_counts(200).into_iter().filter(|x| x.1 >= 2).map(|x| x.0));
        mine.retain(|t| artists.contains(&first(&t.artists)));
        let rs = self.st.borrow_mut().rng.next();
        let seed_track = cur.unwrap_or_default();
        let svc = self.svc.clone();
        self.rt.spawn(async move {
            let r = svc.yt.radio(&seed).await;
            ui(move |c| {
                let Ok(v) = r else { return };
                let v = mixes::blend(&seed_track, v, &mine, rs);
                let added = {
                    let mut st = c.st.borrow_mut();
                    let have: HashSet<String> = st.queue.iter().map(|t| t.id.clone()).collect();
                    let new: Vec<Track> = v.into_iter().filter(|t| !have.contains(&t.id)).take(30).collect();
                    let n = new.len();
                    for t in new {
                        st.queue.push(t.clone());
                        st.original.push(t);
                    }
                    n
                };
                if added > 0 {
                    c.render_queue();
                    if play_after {
                        c.next();
                    }
                }
            });
        });
    }

    fn fetch_lyrics(self: &Rc<Self>, t: &Track) {
        if self.st.borrow().lyrics_for == t.id {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            st.lyrics_for = t.id.clone();
            st.lyrics = Lyrics::default();
        }
        if let Some((synced, body, source)) = self.svc.db.cached_lyrics(&t.id) {
            self.st.borrow_mut().lyrics = Lyrics::from_cached(synced, &body, &source);
            self.render_lyrics();
            return;
        }
        self.render_lyrics();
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
                if c.st.borrow().lyrics_for == id {
                    c.st.borrow_mut().lyrics = l;
                    c.render_lyrics();
                }
            });
        });
    }

    // -----------------------------------------------------------------------
    // Timer: posizione, testo, prefetch, Ambient
    // -----------------------------------------------------------------------

    fn on_tick(self: &Rc<Self>) {
        let (cur_key, playing, screen, last_key, ambient) = {
            let st = self.st.borrow();
            (st.cur_key, st.playing, st.screen, st.last_key, st.ambient)
        };
        if !ambient && screen == SCR_PLAYER && playing && last_key.elapsed() > Duration::from_secs(30) {
            self.st.borrow_mut().ambient = true;
            self.tv(|t| t.set_ambient(true));
        }
        if cur_key == 0 {
            return;
        }
        let Some((key, pos)) = self.eng.position() else { return };
        if key != cur_key {
            return;
        }
        let (dur, idx, changed, line) = {
            let mut st = self.st.borrow_mut();
            st.position = pos;
            let idx = st.lyrics.active_index((pos * 1000.0) as u32);
            let ch = idx != st.lyric_idx;
            st.lyric_idx = idx;
            let line = if idx >= 0 { st.lyrics.lines.get(idx as usize).map(|l| l.text.clone()).unwrap_or_default() } else { String::new() };
            (st.duration, idx, ch, line)
        };
        self.tv(|t| {
            t.set_position(pos as f32);
            t.set_pos_text(ss(fmt_or_zero(pos)));
            if changed {
                t.set_lyric_index(idx);
                t.set_lyric_line(ss(if line == "♪" { String::new() } else { line }));
            }
        });
        if playing && dur > 0.0 && pos > dur - 25.0 {
            self.prefetch_next();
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
        if self.st.borrow().prefetch.as_ref().map(|p| p.0 == t.id).unwrap_or(false) || self.st.borrow().cur.as_ref().map(|c| c.id == t.id).unwrap_or(false) {
            return;
        }
        if self.svc.audio_dir.join(format!("{}.m4a", t.id)).exists() {
            return;
        }
        let ph = StreamBuf::new(1);
        ph.cancel();
        self.st.borrow_mut().prefetch = Some((t.id.clone(), ph));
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
    // Copertine
    // -----------------------------------------------------------------------

    fn image(self: &Rc<Self>, url: &str, size: u32) -> Option<Image> {
        if url.is_empty() {
            return None;
        }
        let key = format!("{size}|{url}");
        if let Some(e) = self.st.borrow().img_cache.get(&key) {
            return Some(e.0.clone());
        }
        if self.st.borrow_mut().img_pending.insert(key.clone()) {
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
        self.st.borrow_mut().img_pending.remove(&key);
        let Some(l) = r else { return };
        let img = Image::from_rgba8(l.pixels);
        {
            let mut st = self.st.borrow_mut();
            if st.img_cache.len() > 260 {
                st.img_cache.clear();
            }
            st.img_cache.insert(key.clone(), (img.clone(), l.color));
        }
        let k = ss(&key);
        let (cards, tracks) = {
            let mut st = self.st.borrow_mut();
            st.card_models.retain(|w| w.strong_count() > 0);
            st.track_models.retain(|w| w.strong_count() > 0);
            (st.card_models.clone(), st.track_models.clone())
        };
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
        let np = self.st.borrow().cur.as_ref().map(|t| format!("{SZ_BIG}|{}", big_thumb(t)));
        if np.as_deref() == Some(key.as_str()) {
            self.st.borrow_mut().np_color = l.color;
            self.tv(|t| {
                t.set_np_cover(img.clone());
                t.set_np_has_cover(true);
                t.set_np_color(rgb(l.color));
            });
        }
        let d = self.st.borrow().detail.as_ref().map(|d| format!("{SZ_BIG}|{}", d.thumb));
        if d.as_deref() == Some(key.as_str()) {
            self.tv(|t| {
                t.set_d_cover(img.clone());
                t.set_d_has_cover(true);
            });
        }
    }
}

/// Giro automatico col "telecomando" (solo per i test sul PC): preme i tasti
/// e salva uno screenshot di ogni schermata.
mod tour {
    use super::*;

    enum Step {
        Press(Key),
        Long,
        Double(Key),
        Type(&'static str),
        Snap(&'static str),
        Wait,
        Quit,
    }

    pub fn start(ctl: &Rc<TvCtl>, dir: PathBuf) {
        let _ = std::fs::create_dir_all(&dir);
        use Step::*;
        let steps: Vec<(u64, Step)> = vec![
            (7000, Snap("01_home")),
            (300, Press(Key::RightArrow)),
            (300, Press(Key::RightArrow)),
            (700, Snap("02_home_focus")),
            (300, Press(Key::DownArrow)),
            (700, Snap("03_second_row")),
            (300, Press(Key::DownArrow)),
            (300, Press(Key::DownArrow)),
            (900, Snap("04_rows_scrolled")),
            (300, Press(Key::LeftArrow)),
            (300, Press(Key::LeftArrow)),
            (300, Press(Key::LeftArrow)),
            (700, Snap("05_rail")),
            (300, Press(Key::UpArrow)),
            (300, Press(Key::UpArrow)),
            (300, Press(Key::Return)),
            (900, Snap("06_search")),
            (300, Press(Key::DownArrow)),
            (300, Press(Key::RightArrow)),
            (300, Press(Key::Return)),
            (300, Type("fera ebbasta")),
            (5000, Snap("07_search_results")),
            (300, Press(Key::DownArrow)),
            (300, Press(Key::DownArrow)),
            (300, Press(Key::DownArrow)),
            (300, Press(Key::DownArrow)),
            (300, Press(Key::RightArrow)),
            (900, Snap("08_results_focus")),
            (300, Press(Key::Return)),
            (6000, Snap("09_player")),
            (300, Press(Key::RightArrow)),
            (250, Snap("10_seek_osd")),
            (1500, Double(Key::RightArrow)),
            (3500, Snap("11_next_track")),
            (300, Long),
            (900, Snap("12_liked")),
            (2000, Press(Key::UpArrow)),
            (900, Snap("13_queue")),
            (300, Press(Key::DownArrow)),
            (300, Press(Key::DownArrow)),
            (300, Long),
            (900, Press(Key::DownArrow)),
            (300, Snap("14_queue_moving")),
            (300, Press(Key::Return)),
            (300, Press(Key::Escape)),
            (300, Press(Key::DownArrow)),
            (700, Snap("15_controls")),
            (300, Press(Key::DownArrow)),
            (700, Snap("16_end_mode")),
            (300, Press(Key::Escape)),
            (300, Press(Key::Escape)),
            (1200, Snap("17_back_home")),
            (300, Press(Key::DownArrow)),
            (300, Long),
            (900, Snap("18_menu")),
            (300, Press(Key::Escape)),
            (300, Wait),
            (300, Snap_help()),
            (900, Snap("19_help")),
            (300, Press(Key::Escape)),
            (300, Press(Key::UpArrow)),
            (300, Press(Key::LeftArrow)),
            (300, Press(Key::LeftArrow)),
            (300, Press(Key::LeftArrow)),
            (300, Press(Key::DownArrow)),
            (300, Press(Key::Return)),
            (2000, Snap("20_library")),
            (300, Press(Key::Return)),
            (2500, Snap("21_detail")),
            (300, Press(Key::DownArrow)),
            (300, Press(Key::DownArrow)),
            (900, Snap("22_detail_tracks")),
            (500, Quit),
        ];
        run_steps(Rc::downgrade(ctl), steps.into_iter().collect(), dir);
    }

    #[allow(non_snake_case)]
    fn Snap_help() -> Step {
        Step::Press(Key::Menu)
    }

    fn run_steps(me: std::rc::Weak<TvCtl>, mut steps: std::collections::VecDeque<(u64, Step)>, dir: PathBuf) {
        let Some((delay, step)) = steps.pop_front() else { return };
        slint::Timer::single_shot(Duration::from_millis(delay), move || {
            let Some(c) = me.upgrade() else { return };
            let s = |k: Key| SharedString::from(k);
            match step {
                Step::Press(k) => {
                    let t = s(k);
                    c.on_key(t.as_str(), true, false);
                    c.on_key(t.as_str(), false, false);
                }
                Step::Double(k) => {
                    let t = s(k);
                    c.on_key(t.as_str(), true, false);
                    c.on_key(t.as_str(), false, false);
                    c.on_key(t.as_str(), true, false);
                    c.on_key(t.as_str(), false, false);
                }
                Step::Long => {
                    let t = s(Key::Return);
                    c.on_key(t.as_str(), true, false);
                    let me2 = Rc::downgrade(&c);
                    slint::Timer::single_shot(Duration::from_millis(700), move || {
                        if let Some(c) = me2.upgrade() {
                            c.on_key(SharedString::from(Key::Return).as_str(), false, false);
                        }
                    });
                }
                Step::Type(txt) => {
                    for ch in txt.chars() {
                        c.type_char(&ch.to_string());
                    }
                }
                Step::Snap(name) => {
                    if let Ok(px) = c.win.window().take_snapshot() {
                        let (w, h) = (px.width(), px.height());
                        if let Some(img) = image::RgbaImage::from_raw(w, h, px.as_bytes().to_vec()) {
                            let _ = img.save(dir.join(format!("{name}.png")));
                        }
                    }
                    let st = c.st.borrow();
                    eprintln!("[tour] {name}: screen={} row={} rail={} p_area={} queue={} cur={:?}", st.screen, st.row, st.rail, st.p_area, st.queue.len(), st.cur.as_ref().map(|t| t.title.clone()));
                }
                Step::Wait => {}
                Step::Quit => {
                    let _ = slint::quit_event_loop();
                    return;
                }
            }
            run_steps(me, steps, dir);
        });
    }
}

fn fmt_or_zero(s: f64) -> String {
    let f = fmt_duration(s.max(0.0) as u32);
    if f.is_empty() { "0:00".into() } else { f }
}
