//! Copertine: download, cache su disco, ridimensionamento/ritaglio quadrato,
//! colore dominante. Restituisce pixel buffer pronti per Slint.

use image::imageops::FilterType;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::path::{Path, PathBuf};

pub struct Loaded {
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    /// Colore dominante 0xRRGGBB.
    pub color: u32,
}

fn cache_path(dir: &Path, url: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    dir.join(format!("{:016x}.img", h.finish()))
}

pub async fn load(http: &reqwest::Client, dir: &Path, url: &str, px: u32, want_color: bool) -> Option<Loaded> {
    if url.is_empty() {
        return None;
    }
    let path = cache_path(dir, url);
    let bytes = match tokio::fs::read(&path).await {
        Ok(b) => b,
        Err(_) => {
            let r = http.get(url).send().await.ok()?;
            if !r.status().is_success() {
                return None;
            }
            let b = r.bytes().await.ok()?.to_vec();
            let _ = tokio::fs::write(&path, &b).await;
            b
        }
    };
    tokio::task::spawn_blocking(move || decode(&bytes, px, want_color)).await.ok().flatten()
}

fn decode(bytes: &[u8], px: u32, want_color: bool) -> Option<Loaded> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    // ritaglio centrale quadrato (le miniature dei video sono 16:9 con bande)
    let side = w.min(h);
    let mut img = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    // le miniature hqdefault hanno bande nere: se ci sono, ritaglia ancora
    if w > h {
        img = trim_letterbox(img);
    }
    let img = img.resize_exact(px, px, FilterType::Triangle).to_rgba8();
    let color = if want_color { dominant(&img) } else { 0 };
    let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(img.as_raw(), px, px);
    Some(Loaded { pixels: buf, color })
}

fn trim_letterbox(img: image::DynamicImage) -> image::DynamicImage {
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let dark_row = |y: u32| (0..w).step_by(8).all(|x| {
        let p = rgb.get_pixel(x, y);
        (p[0] as u32 + p[1] as u32 + p[2] as u32) < 40
    });
    let mut top = 0;
    while top < h / 4 && dark_row(top) {
        top += 1;
    }
    let mut bottom = h;
    while bottom > h * 3 / 4 && dark_row(bottom - 1) {
        bottom -= 1;
    }
    if top == 0 && bottom == h {
        return img;
    }
    let side = bottom - top;
    let x = (w.saturating_sub(side)) / 2;
    img.crop_imm(x, top, side.min(w), side)
}

/// Media pesata sulla saturazione: evita grigi e neri.
fn dominant(img: &image::RgbaImage) -> u32 {
    let (mut r, mut g, mut b, mut wsum) = (0f64, 0f64, 0f64, 0f64);
    for p in img.pixels().step_by(7) {
        let (pr, pg, pb) = (p[0] as f64, p[1] as f64, p[2] as f64);
        let max = pr.max(pg).max(pb);
        let min = pr.min(pg).min(pb);
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        let lum = max / 255.0;
        let w = (sat * sat) * (0.2 + lum) + 0.01;
        r += pr * w;
        g += pg * w;
        b += pb * w;
        wsum += w;
    }
    if wsum <= 0.0 {
        return 0x6B3FA0;
    }
    let (r, g, b) = ((r / wsum) as u32, (g / wsum) as u32, (b / wsum) as u32);
    (r.min(255) << 16) | (g.min(255) << 8) | b.min(255)
}

/// Dimensione totale (byte) di una cartella, non ricorsiva.
pub fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|it| it.filter_map(|e| e.ok()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0)
}

/// Mantiene la cartella sotto `max` byte eliminando i file meno recenti.
pub fn trim_dir(dir: &Path, max: u64) {
    let Ok(it) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = it
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().or_else(|_| m.created()).ok()?, m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= max {
        return;
    }
    files.sort_by_key(|f| f.0);
    for (_, len, p) in files {
        if total <= max {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

pub fn fmt_bytes(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.1} GB", b as f64 / (1u64 << 30) as f64)
    } else if b >= 1 << 20 {
        format!("{:.0} MB", b as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KB", b / 1024)
    }
}
