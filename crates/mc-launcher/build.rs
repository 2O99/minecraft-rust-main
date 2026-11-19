//! The launcher's icon: the face in the background picture
//! (`assets/background.webp`) on a rounded square, linked into
//! `cb-launcher.exe` as a Windows resource so that Explorer, the taskbar,
//! shortcuts and the window show it.
//!
//! `CB_LAUNCHER_ICON` names another picture to use instead, whole (cut to
//! its middle square). With the MSVC toolchain the `.res` file is linked as
//! it is; with the GNU one `windres` (or the one `WINDRES` names) turns it
//! into an object first. Without it the launcher is built without an icon.

use image::{imageops, RgbaImage};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The face in `assets/background.webp`: its middle, as fractions of the
/// picture's width and height.
const FACE: (f32, f32) = (0.43, 0.47);
/// The side of the square cut around [`FACE`], as a fraction of the
/// picture's height: the head for the large icons, the face alone for the
/// small ones, so it stays readable at 16 pixels.
const FACE_SIDE: f32 = 0.72;
const FACE_SIDE_SMALL: f32 = 0.5;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/background.webp");
    println!("cargo:rerun-if-env-changed=CB_LAUNCHER_ICON");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let (path, face) = match std::env::var_os("CB_LAUNCHER_ICON") {
        Some(p) => (PathBuf::from(p), None),
        None => (
            PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"))
                .join("assets/background.webp"),
            Some(FACE),
        ),
    };
    println!("cargo:rerun-if-changed={}", path.display());
    let picture = match image::open(&path) {
        Ok(i) => i.to_rgba8(),
        Err(e) => {
            println!(
                "cargo:warning=no launcher icon: {} could not be read ({e})",
                path.display()
            );
            return;
        }
    };
    let sizes = [16u32, 24, 32, 48, 64, 256];
    let icons: Vec<RgbaImage> = sizes.iter().map(|&s| compose(&picture, face, s)).collect();
    let images: Vec<Vec<u8>> = icons
        .iter()
        .zip(sizes)
        .map(|(icon, s)| {
            // Vista and later read PNG for the large size; the small ones
            // stay bitmaps, which every reader of icons understands.
            if s >= 256 {
                png(icon)
            } else {
                dib(icon)
            }
        })
        .collect();
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    // The largest, to look at.
    let _ = std::fs::write(out_dir.join("cb-launcher-icon.png"), &images[sizes.len() - 1]);
    let res = out_dir.join("cb-launcher-icon.res");
    std::fs::write(&res, resource_file(&sizes, &images)).expect("write the icon resource");
    if msvc {
        println!("cargo:rustc-link-arg-bin=cb-launcher={}", res.display());
        return;
    }
    let obj = out_dir.join("cb-launcher-icon.o");
    match windres(&res, &obj) {
        Ok(()) => println!("cargo:rustc-link-arg-bin=cb-launcher={}", obj.display()),
        Err(e) => println!("cargo:warning=no launcher icon: {e}"),
    }
}

/// The `.res` file as a COFF object the GNU linker takes.
fn windres(res: &Path, obj: &Path) -> Result<(), String> {
    let tools: Vec<String> = match std::env::var("WINDRES") {
        Ok(t) => vec![t],
        Err(_) => vec!["x86_64-w64-mingw32-windres".into(), "windres".into()],
    };
    let mut tried = Vec::new();
    for tool in &tools {
        let run = Command::new(tool)
            .args(["--input-format=res", "--output-format=coff", "--input"])
            .arg(res)
            .arg("--output")
            .arg(obj)
            .output();
        match run {
            Ok(o) if o.status.success() => return Ok(()),
            Ok(o) => tried.push(format!(
                "{tool}: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => tried.push(format!("{tool}: {e}")),
        }
    }
    Err(format!("windres failed ({})", tried.join("; ")))
}

/// The icon `size` pixels across: a square of the picture (around `face`,
/// or its middle), its corners rounded.
fn compose(picture: &RgbaImage, face: Option<(f32, f32)>, size: u32) -> RgbaImage {
    let (pw, ph) = picture.dimensions();
    let (fw, fh) = (pw as f32, ph as f32);
    let (cx, cy, side) = match face {
        Some((x, y)) => {
            let frac = if size <= 32 { FACE_SIDE_SMALL } else { FACE_SIDE };
            (x * fw, y * fh, fh * frac)
        }
        None => (fw / 2.0, fh / 2.0, fw.min(fh)),
    };
    let side = side.min(fw).min(fh).max(1.0);
    let left = (cx - side / 2.0).clamp(0.0, fw - side);
    let top = (cy - side / 2.0).clamp(0.0, fh - side);
    let square = imageops::crop_imm(
        picture,
        left.round() as u32,
        top.round() as u32,
        side.round() as u32,
        side.round() as u32,
    )
    .to_image();
    let mut out = imageops::resize(&square, size, size, imageops::FilterType::Lanczos3);
    let s = size as f32;
    let radius = s * 0.22;
    for (x, y, p) in out.enumerate_pixels_mut() {
        let d = rounded_square_distance(x as f32 + 0.5, y as f32 + 0.5, s, radius);
        let cover = (0.5 - d).clamp(0.0, 1.0);
        p[3] = (f32::from(p[3]) * cover).round() as u8;
    }
    out
}

fn rounded_square_distance(px: f32, py: f32, s: f32, r: f32) -> f32 {
    let h = s * 0.5;
    let qx = (px - h).abs() - (h - r);
    let qy = (py - h).abs() - (h - r);
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn png(img: &RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .expect("encode the icon");
    out.into_inner()
}

/// An icon image as a bitmap: the header, the colours bottom-up as BGRA,
/// then the transparency mask.
fn dib(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let mask_row = w.div_ceil(32) as usize * 4;
    let mut out = Vec::new();
    for v in [40u32, w, h * 2] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    let image_size = w * h * 4 + mask_row as u32 * h;
    for v in [0u32, image_size, 0, 0, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for y in (0..h).rev() {
        for x in 0..w {
            let p = img.get_pixel(x, y);
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    for y in (0..h).rev() {
        let mut row = vec![0u8; mask_row];
        for x in 0..w {
            if img.get_pixel(x, y)[3] == 0 {
                row[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

/// A `.res` file: the empty first resource, one `RT_ICON` per size and the
/// `RT_GROUP_ICON` that lists them.
fn resource_file(sizes: &[u32], images: &[Vec<u8>]) -> Vec<u8> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    const EN_US: u16 = 0x0409;
    let mut out = Vec::new();
    entry(&mut out, 0, 0, 0, 0, &[]);
    for (i, data) in images.iter().enumerate() {
        entry(&mut out, RT_ICON, i as u16 + 1, 0x1010, EN_US, data);
    }
    let mut group = Vec::new();
    for v in [0u16, 1, images.len() as u16] {
        group.extend_from_slice(&v.to_le_bytes());
    }
    for (i, (&s, data)) in sizes.iter().zip(images).enumerate() {
        let side = if s >= 256 { 0 } else { s as u8 };
        group.extend_from_slice(&[side, side, 0, 0]);
        group.extend_from_slice(&1u16.to_le_bytes());
        group.extend_from_slice(&32u16.to_le_bytes());
        group.extend_from_slice(&(data.len() as u32).to_le_bytes());
        group.extend_from_slice(&(i as u16 + 1).to_le_bytes());
    }
    entry(&mut out, RT_GROUP_ICON, 1, 0x1030, EN_US, &group);
    out
}

/// One resource: its 32-byte header (numeric type and name) and its data,
/// padded to four bytes.
fn entry(out: &mut Vec<u8>, kind: u16, name: u16, flags: u16, language: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    for v in [0xFFFFu16, kind, 0xFFFF, name] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&language.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(4), 0);
}
