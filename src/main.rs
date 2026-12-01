#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Drewzer — player musicale leggero (YouTube Music) per Windows.

#[macro_use]
mod i18n;
mod app;
mod audio;
mod db;
mod images;
mod lyrics;
mod media;
mod model;
mod sys;
mod yt;

slint::include_modules!();

fn main() {
    // Renderer software: nessun driver OpenGL caricato → molta meno RAM, resa identica.
    if std::env::var_os("SLINT_BACKEND").is_none() {
        // SAFETY: all'avvio, prima di creare qualsiasi thread.
        unsafe { std::env::set_var("SLINT_BACKEND", "winit-software") };
    }
    if let Err(e) = app::run() {
        eprintln!("Drewzer: {e:#}");
    }
}
