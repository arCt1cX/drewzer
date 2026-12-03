//! Funzioni di sistema Windows: memoria, ora locale, barra del titolo scura,
//! istanza singola.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

const PORT: u16 = 47_821;

/// Riduce il working set del processo (la "Memoria" del Task Manager).
pub fn trim_memory() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
        use windows::Win32::System::Threading::GetCurrentProcess;
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}

/// Memoria privata in uso (byte).
pub fn memory_usage() -> u64 {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut c = PROCESS_MEMORY_COUNTERS::default();
        let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c, cb).is_ok() {
            return c.WorkingSetSize as u64;
        }
    }
    0
}

/// Stato della sessione audio di Drewzer nel mixer di Windows:
/// (volume 0..1, muto, picco attuale 0..1). None se la sessione non esiste.
pub fn mixer_session() -> Option<(f32, bool, f32)> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
        use windows::Win32::Media::Audio::{IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender};
        use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
        use windows::core::Interface;
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None).ok()?;
        let list = mgr.GetSessionEnumerator().ok()?;
        let n = list.GetCount().ok()?;
        let me = std::process::id();
        for i in 0..n {
            let Ok(ctl) = list.GetSession(i) else { continue };
            let Ok(c2) = ctl.cast::<IAudioSessionControl2>() else { continue };
            if c2.GetProcessId().ok() != Some(me) {
                continue;
            }
            let vol = ctl.cast::<ISimpleAudioVolume>().ok()?;
            let v = vol.GetMasterVolume().unwrap_or(-1.0);
            let m = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let p = ctl.cast::<IAudioMeterInformation>().ok().and_then(|x| x.GetPeakValue().ok()).unwrap_or(-1.0);
            return Some((v, m, p));
        }
    }
    None
}

/// Scorciatoie globali (funzionano anche con la finestra chiusa e un gioco in primo piano).
#[derive(Clone, Copy, Debug)]
pub enum Hotkey {
    VolumeUp,
    VolumeDown,
    Mute,
}

/// Registra Ctrl+Alt+↑/↓/M (= AltGr+↑/↓/M) su un thread dedicato.
/// Una combinazione già usata da un'altra app viene solo saltata.
#[allow(unused_variables)]
pub fn global_hotkeys(on: impl Fn(Hotkey) + Send + 'static) {
    #[cfg(windows)]
    std::thread::Builder::new()
        .name("drewzer-hotkeys".into())
        .spawn(move || unsafe {
            use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, VK_DOWN, VK_M, VK_UP};
            use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
            let mods = MOD_CONTROL | MOD_ALT;
            // su/giù senza NOREPEAT: tenendo premuto continua a salire/scendere
            let keys = [(1, mods, VK_UP, "Ctrl+Alt+Up"), (2, mods, VK_DOWN, "Ctrl+Alt+Down"), (3, mods | MOD_NOREPEAT, VK_M, "Ctrl+Alt+M")];
            for (id, m, vk, name) in keys {
                if RegisterHotKey(None, id, m, vk.0 as u32).is_err() {
                    eprintln!("[hotkeys] {name} già occupata da un'altra app");
                }
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY {
                    match msg.wParam.0 {
                        1 => on(Hotkey::VolumeUp),
                        2 => on(Hotkey::VolumeDown),
                        3 => on(Hotkey::Mute),
                        _ => {}
                    }
                }
            }
        })
        .ok();
}

static LOCALE: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();

/// Imposta la lingua del sistema (Android la legge dalla configurazione dell'attività).
pub fn set_locale(lang: Option<String>, country: Option<String>) {
    let lang = lang.filter(|l| l.len() == 2).unwrap_or_else(|| "en".into()).to_lowercase();
    let country = country.filter(|c| c.len() == 2).unwrap_or_else(|| "US".into()).to_uppercase();
    let _ = LOCALE.set((lang, country));
}

/// (lingua, paese) di sistema, es. ("it", "IT"). Default ("en", "US").
pub fn system_locale() -> (String, String) {
    if let Some(l) = LOCALE.get() {
        return l.clone();
    }
    #[cfg(windows)]
    unsafe {
        let mut buf = [0u16; 85];
        let n = windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf);
        if n > 1 {
            let s = String::from_utf16_lossy(&buf[..(n as usize - 1)]);
            let mut it = s.split('-');
            let lang = it.next().unwrap_or("en").to_lowercase();
            let country = s.rsplit('-').next().filter(|c| c.len() == 2).unwrap_or("US").to_uppercase();
            return (lang, country);
        }
    }
    ("en".into(), "US".into())
}

pub fn local_hour() -> u32 {
    #[cfg(windows)]
    unsafe {
        let t = windows::Win32::System::SystemInformation::GetLocalTime();
        return t.wHour as u32;
    }
    #[cfg(target_os = "android")]
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if !libc::localtime_r(&now, &mut tm).is_null() {
            return tm.tm_hour as u32;
        }
    }
    #[allow(unreachable_code)]
    12
}

/// Barra del titolo scura con il colore di sfondo dell'app (Windows 11).
#[allow(unused_variables)]
pub fn style_titlebar(window: &slint::Window) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::{COLORREF, HWND};
        use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
        let wh = window.window_handle();
        let Ok(h) = wh.window_handle() else { return };
        let RawWindowHandle::Win32(w) = h.as_raw() else { return };
        let hwnd = HWND(w.hwnd.get() as *mut _);
        unsafe {
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
            // COLORREF = 0x00BBGGRR
            let cap = COLORREF(0x000D090A);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &cap as *const _ as _, 4);
            let txt = COLORREF(0x00F8EEF2);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, &txt as *const _ as _, 4);
            // angoli arrotondati + bordo sottile viola scuro (Windows 11)
            let round: i32 = 2; // DWMWCP_ROUND
            let _ = DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
            let border = COLORREF(0x0036222A);
            let _ = DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR, &border as *const _ as _, 4);
        }
    }
}

/// Se Drewzer è già aperto, gli chiede di mostrarsi e ritorna true.
pub fn signal_existing() -> bool {
    if let Ok(mut s) = TcpStream::connect_timeout(&([127, 0, 0, 1], PORT).into(), Duration::from_millis(300)) {
        let _ = s.write_all(b"DREWZER:SHOW");
        let mut b = [0u8; 2];
        let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = s.read(&mut b);
        return true;
    }
    false
}

/// Ascolta richieste "mostrati" da nuove istanze.
pub fn listen_instances(on_show: impl Fn() + Send + 'static) {
    let Ok(l) = TcpListener::bind(("127.0.0.1", PORT)) else { return };
    std::thread::Builder::new()
        .name("drewzer-instance".into())
        .spawn(move || {
            for s in l.incoming().flatten() {
                let mut s = s;
                let mut b = [0u8; 16];
                let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                if let Ok(n) = s.read(&mut b) {
                    if &b[..n] == b"DREWZER:SHOW" {
                        let _ = s.write_all(b"OK");
                        on_show();
                    }
                }
            }
        })
        .ok();
}

/// Icona dell'app disegnata via codice (niente file esterni): quadrato viola con barre.
pub fn logo_pixels(size: u32) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    logo_pixels_colored(size, (185.0, 140.0, 255.0), (122.0, 63.0, 242.0))
}

/// Variante verde (versione TV).
pub fn logo_pixels_green(size: u32) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    logo_pixels_colored(size, (134.0, 239.0, 172.0), (34.0, 197.0, 94.0))
}

fn logo_pixels_colored(size: u32, c0: (f32, f32, f32), c1: (f32, f32, f32)) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(size, size);
    let s = size as f32;
    let px = buf.make_mut_slice();
    let radius = s * 0.25;
    let bars = [(0.227, 0.406, 0.594), (0.367, 0.273, 0.727), (0.508, 0.344, 0.656), (0.648, 0.227, 0.773)];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // rettangolo arrotondato con antialias
            let m = s * 0.03;
            let dx = (fx - s / 2.0).abs() - (s / 2.0 - m - radius);
            let dy = (fy - s / 2.0).abs() - (s / 2.0 - m - radius);
            let d = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - radius;
            let a = (0.5 - d).clamp(0.0, 1.0);
            if a <= 0.0 {
                px[(y * size + x) as usize] = slint::Rgba8Pixel { r: 0, g: 0, b: 0, a: 0 };
                continue;
            }
            // gradiente viola
            let t = (fx + fy) / (2.0 * s);
            let (r0, g0, b0) = c0;
            let (r1, g1, b1) = c1;
            let mut r = r0 + (r1 - r0) * t;
            let mut g = g0 + (g1 - g0) * t;
            let mut b = b0 + (b1 - b0) * t;
            let bw = 0.086 * s;
            for (cx, top, bot) in bars {
                let x0 = cx * s;
                let (t0, b0y) = (top * s, bot * s);
                let inside_x = fx >= x0 && fx <= x0 + bw;
                let rr = bw / 2.0;
                let cy = fy.clamp(t0 + rr, b0y - rr);
                let ddx = fx - (x0 + rr);
                let ddy = fy - cy;
                let dist = (ddx * ddx + ddy * ddy).sqrt() - rr;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if inside_x || cov > 0.0 {
                    r += (10.0 - r) * cov;
                    g += (9.0 - g) * cov;
                    b += (13.0 - b) * cov;
                }
            }
            px[(y * size + x) as usize] = slint::Rgba8Pixel { r: r as u8, g: g as u8, b: b as u8, a: (a * 255.0) as u8 };
        }
    }
    buf
}
