//! Drewzer — player musicale leggero (YouTube Music) per Windows e Google TV.

#[macro_use]
mod i18n;
pub mod audio;
mod db;
mod images;
mod lyrics;
mod mixes;
mod model;
mod sys;
mod tv;
mod yt;

#[cfg(target_os = "android")]
mod android;

#[cfg(not(target_os = "android"))]
mod app;
#[cfg(not(target_os = "android"))]
mod media;

slint::include_modules!();

/// Avvio su Windows: app desktop, oppure interfaccia TV con `--tv` (per provarla col PC).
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
        app::run()
    };
    if let Err(e) = r {
        eprintln!("Drewzer: {e:#}");
    }
}

/// Avvio su Android / Google TV.
#[cfg(target_os = "android")]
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