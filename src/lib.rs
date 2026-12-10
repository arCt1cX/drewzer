//! Drewzer — player musicale leggero (YouTube Music) per Windows, Google TV e telefoni Android.

#[macro_use]
mod i18n;
pub mod audio;
#[cfg(not(target_os = "android"))]
mod bridge;
mod db;
mod images;
mod lyrics;
mod mixes;
mod model;
mod sys;
#[cfg(not(all(target_os = "android", feature = "phone")))]
mod tv;
mod yt;

// APK per TV: piattaforma Slint nostra (renderer software, telecomando)
#[cfg(all(target_os = "android", not(feature = "phone")))]
mod android;

// app "normale": PC, e telefono (stesso controller, interfaccia PhoneWindow)
#[cfg(any(not(target_os = "android"), feature = "phone"))]
mod app;
#[cfg(not(target_os = "android"))]
mod media;
#[cfg(all(target_os = "android", feature = "phone"))]
mod phone;

slint::include_modules!();

/// Avvio su Windows: app desktop, oppure interfaccia TV con `--tv` / telefono con `--phone`
/// (per provarle col PC).
#[cfg(not(target_os = "android"))]
pub fn desktop_main() {
    // Renderer software: nessun driver OpenGL caricato → molta meno RAM, resa identica.
    if std::env::var_os("SLINT_BACKEND").is_none() {
        // SAFETY: all'avvio, prima di creare qualsiasi thread.
        unsafe { std::env::set_var("SLINT_BACKEND", "winit-software") };
    }
    let r = if std::env::args().any(|a| a == "--tv") {
        let dir = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.join("DrewzerTvData")))
            .unwrap_or_else(|| std::path::PathBuf::from("DrewzerTvData"));
        tv::run(dir)
    } else {
        app::run(std::env::args().any(|a| a == "--phone"), None)
    };
    if let Err(e) = r {
        eprintln!("Drewzer: {e:#}");
    }
}

/// Avvio su Android / Google TV.
#[cfg(all(target_os = "android", not(feature = "phone")))]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("drewzer"));
    sys::set_locale(app.config().language(), app.config().country());
    let dir = app.internal_data_path().unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp/drewzer"));
    if let Err(e) = android::TvPlatform::install(app) {
        log::error!("piattaforma: {e}");
        return;
    }
    if let Err(e) = tv::run(dir) {
        log::error!("Drewzer TV: {e:#}");
    }
}

#[cfg(all(target_os = "android", feature = "phone"))]
static ANDROID_APP: std::sync::OnceLock<android_activity::AndroidApp> = std::sync::OnceLock::new();

/// Avvio sul telefono: backend Android di Slint (GPU, tastiera di sistema, gesti).
#[cfg(all(target_os = "android", feature = "phone"))]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("drewzer"));
    // un panic altrimenti chiude l'app senza lasciare traccia in logcat
    std::panic::set_hook(Box::new(|info| {
        log::error!("PANIC: {info}\n{}", std::backtrace::Backtrace::force_capture());
    }));
    sys::set_locale(app.config().language(), app.config().country());
    let dir = app.internal_data_path().unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp/drewzer"));
    let _ = ANDROID_APP.set(app.clone());
    if let Err(e) = slint::android::init(app) {
        log::error!("slint android: {e}");
        return;
    }
    if let Err(e) = app::run(true, Some(dir)) {
        log::error!("Drewzer: {e:#}");
    }
}

/// `std::__hash_memory` di libc++ (LLVM 20+, NDK 29): Skia precompilato la chiama, la libc++
/// statica dell'NDK 27/28 non ce l'ha → senza questa l'APK si chiude appena aperto
/// ("cannot locate symbol _ZNSt6__ndk113__hash_memoryEPKvm"). Basta un hash coerente: FNV-1a.
#[cfg(all(target_os = "android", feature = "phone"))]
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "C" fn _ZNSt6__ndk113__hash_memoryEPKvm(p: *const u8, len: usize) -> usize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    if !p.is_null() {
        // SAFETY: libc++ passa un puntatore a `len` byte leggibili
        for &b in unsafe { std::slice::from_raw_parts(p, len) } {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h as usize
}

/// "Indietro" dalla home con la musica accesa: l'app va in secondo piano invece di chiudersi.
#[cfg(all(target_os = "android", feature = "phone"))]
pub(crate) fn move_to_back() {
    let Some(app) = ANDROID_APP.get() else { return };
    let r = (|| -> jni::errors::Result<()> {
        // SAFETY: puntatori validi finché l'Activity esiste (siamo sul suo thread nativo).
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM)? };
        let mut env = vm.attach_current_thread()?;
        let act = unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
        env.call_method(&act, "moveTaskToBack", "(Z)Z", &[true.into()])?;
        Ok(())
    })();
    if let Err(e) = r {
        log::warn!("moveTaskToBack: {e}");
    }
}
