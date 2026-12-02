//! Piattaforma Slint per Android TV, senza Skia/OpenGL.
//!
//! Disegna con il renderer software di Slint (lo stesso della versione PC) in un buffer
//! nostro, poi lo copia sulla superficie della finestra Android. Il compositore della TV
//! scala l'immagine a schermo intero, quindi anche sulle TV 4K disegniamo al massimo a 1080p.
//! I tasti del telecomando vanno direttamente all'interfaccia TV (`KEY_HOOK`), così sappiamo
//! se "Indietro" è stato gestito o se l'app deve chiudersi.

use android_activity::input::{InputEvent, KeyAction, Keycode};
use android_activity::{ndk, ndk_sys};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent, WindowManagerFlags};
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, PlatformError, WindowAdapter};
use slint::{EventLoopError, PhysicalSize};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Fase del giro del loop principale (diagnostica: un watchdog la stampa se il loop si blocca).
static STAGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static BEAT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn stage(s: u32) {
    STAGE.store(s, Ordering::Relaxed);
    BEAT.fetch_add(1, Ordering::Relaxed);
}

/// Altezza massima del disegno (le TV 4K vengono scalate dal compositore).
const MAX_H: i32 = 1080;

type KeyFn = Box<dyn Fn(&str, bool, bool) -> bool>;

thread_local! {
    /// Gestore dei tasti dell'interfaccia TV: (testo, premuto, ripetizione) -> gestito.
    pub static KEY_HOOK: RefCell<Option<KeyFn>> = const { RefCell::new(None) };
}

pub fn set_key_hook(f: impl Fn(&str, bool, bool) -> bool + 'static) {
    KEY_HOOK.with(|h| *h.borrow_mut() = Some(Box::new(f)));
}

type Job = Box<dyn FnOnce() + Send>;

struct Shared {
    jobs: Mutex<VecDeque<Job>>,
    quit: AtomicBool,
}

struct Proxy {
    shared: Arc<Shared>,
    waker: android_activity::AndroidAppWaker,
}

impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        self.shared.quit.store(true, Ordering::SeqCst);
        self.waker.wake();
        Ok(())
    }
    fn invoke_from_event_loop(&self, event: Job) -> Result<(), EventLoopError> {
        self.shared.jobs.lock().unwrap().push_back(event);
        self.waker.wake();
        Ok(())
    }
}

pub struct TvPlatform {
    app: AndroidApp,
    window: Rc<MinimalSoftwareWindow>,
    shared: Arc<Shared>,
    start: Instant,
}

impl TvPlatform {
    pub fn install(app: AndroidApp) -> Result<(), PlatformError> {
        app.set_window_flags(WindowManagerFlags::KEEP_SCREEN_ON | WindowManagerFlags::FULLSCREEN, WindowManagerFlags::empty());
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        let shared = Arc::new(Shared { jobs: Mutex::new(VecDeque::new()), quit: AtomicBool::new(false) });
        slint::platform::set_platform(Box::new(TvPlatform { app, window, shared, start: Instant::now() })).map_err(|e| PlatformError::Other(e.to_string()))
    }
}

/// Stato della superficie Android e del nostro buffer.
struct Surface {
    nw: Option<ndk::native_window::NativeWindow>,
    w: usize,
    h: usize,
    buf: Vec<PremultipliedRgbaColor>,
    dirty: bool,
}

impl Platform for TvPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxy { shared: self.shared.clone(), waker: self.app.create_waker() }))
    }

    fn run_event_loop(&self) -> Result<(), PlatformError> {
        let surf = RefCell::new(Surface { nw: None, w: 0, h: 0, buf: Vec::new(), dirty: true });
        let mut destroyed = false;
        self.shared.quit.store(false, Ordering::SeqCst);
        std::thread::Builder::new()
            .name("drewzer-watchdog".into())
            .spawn(|| {
                let mut last = u64::MAX;
                loop {
                    std::thread::sleep(Duration::from_millis(1500));
                    let b = BEAT.load(Ordering::Relaxed);
                    let st = STAGE.load(Ordering::Relaxed);
                    // 5 = attesa eventi: normale restare fermi lì
                    if b == last && st != 5 {
                        log::warn!("loop fermo nella fase {st}");
                    }
                    last = b;
                }
            })
            .ok();

        while !destroyed && !self.shared.quit.load(Ordering::SeqCst) {
            stage(1);
            slint::platform::update_timers_and_animations();
            stage(2);

            // lavori da altri thread (risultati di rete, eventi audio…)
            loop {
                let job = self.shared.jobs.lock().unwrap().pop_front();
                match job {
                    Some(j) => j(),
                    None => break,
                }
            }

            // disegno
            stage(3);
            {
                let mut s = surf.borrow_mut();
                if s.nw.is_some() {
                    let Surface { nw, w, h, buf, dirty } = &mut *s;
                    let (w, h) = (*w, *h);
                    let drawn = self.window.draw_if_needed(|r| {
                        r.render(buf, w);
                    });
                    if drawn || *dirty {
                        // se la superficie non è pronta riprova al giro successivo
                        stage(4);
                        *dirty = !nw.as_ref().is_some_and(|nw| blit(nw, buf, w, h));
                    }
                }
            }

            // attesa del prossimo evento
            let timeout = if self.window.has_active_animations() {
                Some(Duration::from_millis(8))
            } else {
                slint::platform::duration_until_next_timer_update().map(|d| d.min(Duration::from_secs(1)))
            };
            let timeout = if self.shared.jobs.lock().unwrap().is_empty() { timeout } else { Some(Duration::ZERO) };

            stage(5);
            self.app.poll_events(timeout, |ev| match ev {
                PollEvent::Main(MainEvent::InitWindow { .. }) | PollEvent::Main(MainEvent::WindowResized { .. }) | PollEvent::Main(MainEvent::ConfigChanged { .. }) => {
                    stage(7);
                    self.attach(&mut surf.borrow_mut());
                    stage(5);
                }
                PollEvent::Main(MainEvent::RedrawNeeded { .. }) => {
                    surf.borrow_mut().dirty = true;
                }
                PollEvent::Main(MainEvent::TerminateWindow { .. }) => {
                    surf.borrow_mut().nw = None;
                }
                PollEvent::Main(MainEvent::GainedFocus) => {
                    // NB: niente set_window_flags qui: dentro il callback va in deadlock col thread Java
                    surf.borrow_mut().dirty = true;
                    stage(5);
                }
                PollEvent::Main(MainEvent::Destroy) => destroyed = true,
                PollEvent::Main(MainEvent::InputAvailable) | PollEvent::Wake | PollEvent::Timeout => {}
                _ => {}
            });

            // tasti del telecomando
            stage(6);
            if let Ok(mut it) = self.app.input_events_iter() {
                while it.next(|e| self.on_input(e)) {}
            }
        }
        Ok(())
    }
}

impl TvPlatform {
    fn attach(&self, s: &mut Surface) {
        let Some(nw) = self.app.native_window() else { return };
        let (ww, wh) = (nw.width().max(1), nw.height().max(1));
        // stessa proporzione dello schermo, altezza ≤ 1080
        let (rw, rh) = if wh > MAX_H { ((ww as i64 * MAX_H as i64 / wh as i64) as i32, MAX_H) } else { (ww, wh) };
        let _ = nw.set_buffers_geometry(rw, rh, Some(ndk::hardware_buffer_format::HardwareBufferFormat::R8G8B8X8_UNORM));
        let (w, h) = (rw as usize, rh as usize);
        if w != s.w || h != s.h {
            s.w = w;
            s.h = h;
            s.buf = vec![PremultipliedRgbaColor { red: 0, green: 0, blue: 0, alpha: 255 }; w * h];
            self.window.set_size(PhysicalSize::new(w as u32, h as u32));
        }
        log::info!("superficie {ww}x{wh} → disegno {w}x{h}");
        s.nw = Some(nw);
        s.dirty = true;
        self.window.request_redraw();
    }

    fn on_input(&self, e: &InputEvent) -> InputStatus {
        let InputEvent::KeyEvent(k) = e else { return InputStatus::Unhandled };
        let pressed = match k.action() {
            KeyAction::Down => true,
            KeyAction::Up => false,
            _ => return InputStatus::Unhandled,
        };
        let code = k.key_code();
        let Some(text) = key_text(code) else {
            // volume, tasto Home, ecc.: al sistema
            return InputStatus::Unhandled;
        };
        let rep = pressed && k.repeat_count() > 0;
        log::info!("tasto {code:?} premuto={pressed} rip={rep}");
        let handled = KEY_HOOK.with(|h| h.borrow().as_ref().map(|f| f(&text, pressed, rep)).unwrap_or(false));
        let is_back = matches!(code, Keycode::Back | Keycode::Escape | Keycode::ButtonB);
        if is_back && pressed && !rep && !handled {
            // "Indietro" nella schermata principale senza musica: chiudi l'app come le altre app TV
            log::info!("Indietro non gestito → chiusura");
            unsafe { ndk_sys::ANativeActivity_finish(self.app.activity_as_ptr() as *mut ndk_sys::ANativeActivity) };
        }
        InputStatus::Handled
    }
}

/// Testo del tasto come lo intende `tv.rs` (stessi valori di `slint::platform::Key`).
fn key_text(code: Keycode) -> Option<String> {
    use slint::platform::Key;
    let k = |k: Key| Some(slint::SharedString::from(k).to_string());
    match code {
        Keycode::DpadUp => k(Key::UpArrow),
        Keycode::DpadDown => k(Key::DownArrow),
        Keycode::DpadLeft => k(Key::LeftArrow),
        Keycode::DpadRight => k(Key::RightArrow),
        Keycode::DpadCenter | Keycode::Enter | Keycode::NumpadEnter | Keycode::ButtonA | Keycode::ButtonSelect => k(Key::Return),
        Keycode::Back | Keycode::Escape | Keycode::ButtonB => k(Key::Escape),
        Keycode::Del => k(Key::Backspace),
        Keycode::Menu | Keycode::Info | Keycode::Guide | Keycode::Settings => k(Key::Menu),
        Keycode::Search => Some("m".into()),
        Keycode::Space => Some(" ".into()),
        Keycode::MediaPlayPause | Keycode::Headsethook => Some(crate::tv::KEY_PLAY_PAUSE.into()),
        Keycode::MediaPlay => Some(crate::tv::KEY_PLAY.into()),
        Keycode::MediaPause | Keycode::MediaStop => Some(crate::tv::KEY_PAUSE.into()),
        Keycode::MediaNext | Keycode::ChannelUp => Some(crate::tv::KEY_NEXT.into()),
        Keycode::MediaPrevious | Keycode::ChannelDown => Some(crate::tv::KEY_PREV.into()),
        Keycode::MediaFastForward => Some(crate::tv::KEY_FWD.into()),
        Keycode::MediaRewind => Some(crate::tv::KEY_REW.into()),
        c => {
            let n: u32 = c.into();
            let a: u32 = Keycode::A.into();
            let z: u32 = Keycode::Z.into();
            let d0: u32 = Keycode::Keycode0.into();
            let d9: u32 = Keycode::Keycode9.into();
            if (a..=z).contains(&n) {
                Some(char::from(b'a' + (n - a) as u8).to_string())
            } else if (d0..=d9).contains(&n) {
                Some(char::from(b'0' + (n - d0) as u8).to_string())
            } else {
                None
            }
        }
    }
}

/// Copia il nostro buffer sulla superficie Android.
fn blit(nw: &ndk::native_window::NativeWindow, buf: &[PremultipliedRgbaColor], w: usize, h: usize) -> bool {
    let Ok(mut lock) = nw.lock(None) else { return false };
    let (lw, lh, stride) = (lock.width(), lock.height(), lock.stride());
    if lw < w || lh < h || buf.len() < w * h {
        return false; // geometria non ancora applicata: il prossimo giro ridisegna
    }
    let dst = lock.bits() as *mut u32;
    let src = buf.as_ptr() as *const u32;
    for y in 0..h {
        // SAFETY: il buffer bloccato è lh righe da `stride` pixel a 4 byte (formato RGBX8888).
        unsafe { std::ptr::copy_nonoverlapping(src.add(y * w), dst.add(y * stride), w) };
    }
    true
}
