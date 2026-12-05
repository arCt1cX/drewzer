use std::io::Write;
use std::path::PathBuf;

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_bundled_translations("translations")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    let android = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android");
    let phone = std::env::var_os("CARGO_FEATURE_PHONE").is_some();
    let root = if android && phone {
        "ui/phone.slint"
    } else if android {
        "ui/android.slint"
    } else {
        "ui/main.slint"
    };
    slint_build::compile_with_config(root, config).expect("Slint UI compilation");
    println!("cargo:rerun-if-changed=translations");

    // Android: oboe (audio di cpal) è C++ e usa libc++ statica, che ha bisogno di libc++abi
    if android {
        println!("cargo:rustc-link-lib=c++abi");
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let ico = out.join("drewzer.ico");
        write_ico(&ico);
        let rc = out.join("drewzer.rc");
        let ico_s = ico.to_string_lossy().replace('\\', "/");
        std::fs::write(
            &rc,
            format!(
                "1 ICON \"{ico_s}\"\n\
                 1 VERSIONINFO\n FILEVERSION 0,3,6,0\n PRODUCTVERSION 0,3,6,0\n BEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n   BLOCK \"040904B0\"\n   BEGIN\n\
                 \x20   VALUE \"FileDescription\", \"Drewzer\"\n    VALUE \"ProductName\", \"Drewzer\"\n    VALUE \"FileVersion\", \"0.3.6\"\n    VALUE \"ProductVersion\", \"0.3.6\"\n    VALUE \"OriginalFilename\", \"Drewzer.exe\"\n\
                 \x20  END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n   VALUE \"Translation\", 0x0409, 1200\n  END\n END\n"
            ),
        )
        .unwrap();
        embed_resource::compile(&rc, embed_resource::NONE).manifest_optional().expect("Windows resources");
    }
}

/// Same drawing as sys::logo_pixels: rounded purple square with 4 bars.
fn logo_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let radius = s * 0.25;
    let bars = [(0.227f32, 0.406f32, 0.594f32), (0.367, 0.273, 0.727), (0.508, 0.344, 0.656), (0.648, 0.227, 0.773)];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let m = s * 0.03;
            let dx = (fx - s / 2.0).abs() - (s / 2.0 - m - radius);
            let dy = (fy - s / 2.0).abs() - (s / 2.0 - m - radius);
            let d = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - radius;
            let a = (0.5 - d).clamp(0.0, 1.0);
            let i = ((y * size + x) * 4) as usize;
            if a <= 0.0 {
                continue;
            }
            let t = (fx + fy) / (2.0 * s);
            let mut r = 185.0 + (122.0 - 185.0) * t;
            let mut g = 140.0 + (63.0 - 140.0) * t;
            let mut b = 255.0 + (242.0 - 255.0) * t;
            let bw = 0.086 * s;
            for (cx, top, bot) in bars {
                let x0 = cx * s;
                let (t0, b0y) = (top * s, bot * s);
                let rr = bw / 2.0;
                let cy = fy.clamp(t0 + rr, b0y - rr);
                let ddx = fx - (x0 + rr);
                let ddy = fy - cy;
                let dist = (ddx * ddx + ddy * ddy).sqrt() - rr;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                r += (10.0 - r) * cov;
                g += (9.0 - g) * cov;
                b += (13.0 - b) * cov;
            }
            px[i] = r as u8;
            px[i + 1] = g as u8;
            px[i + 2] = b as u8;
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    px
}

/// .ico file with PNG images at several sizes.
fn write_ico(path: &std::path::Path) {
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut pngs = Vec::new();
    for &s in &sizes {
        let mut buf = Vec::new();
        let img = image::RgbaImage::from_raw(s, s, logo_rgba(s)).unwrap();
        img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png).unwrap();
        pngs.push(buf);
    }
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(&[0, 0, 1, 0]).unwrap();
    f.write_all(&(sizes.len() as u16).to_le_bytes()).unwrap();
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (i, &s) in sizes.iter().enumerate() {
        let b = if s >= 256 { 0u8 } else { s as u8 };
        f.write_all(&[b, b, 0, 0]).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&32u16.to_le_bytes()).unwrap();
        f.write_all(&(pngs[i].len() as u32).to_le_bytes()).unwrap();
        f.write_all(&offset.to_le_bytes()).unwrap();
        offset += pngs[i].len() as u32;
    }
    for p in &pngs {
        f.write_all(p).unwrap();
    }
}
