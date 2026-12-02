#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Drewzer per Windows. Il motore vive nella libreria (src/lib.rs).

fn main() {
    #[cfg(not(target_os = "android"))]
    drewzer::desktop_main();
}
