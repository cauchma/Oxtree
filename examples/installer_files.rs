//! Files the Windows installer needs that Cargo does not produce: the icon
//! (`oxtree.ico`, drawn by `src/logo.rs`) and the version (`version.iss`,
//! read by `installer/oxtree.iss`). Run by `scripts/installer.sh`:
//!
//! ```text
//! cargo run --release --example installer_files -- target/installer
//! ```

#[path = "../src/logo.rs"]
mod logo;

use std::path::PathBuf;
use std::process::ExitCode;

/// Sizes Windows picks from: lists, Start menu, taskbar, high DPI.
const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() -> ExitCode {
    let dir = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/installer"), PathBuf::from);
    let version = format!("#define AppVersion \"{}\"\n", env!("CARGO_PKG_VERSION"));
    let written = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join("oxtree.ico"), ico(&SIZES)))
        .and_then(|()| std::fs::write(dir.join("version.iss"), version));
    match written {
        Ok(()) => {
            println!("oxtree.ico et version.iss écrits dans {}", dir.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("installer_files : {} : {e}", dir.display());
            ExitCode::FAILURE
        }
    }
}

fn u16le(out: &mut Vec<u8>, v: usize) {
    out.extend_from_slice(&u16::try_from(v).unwrap_or(u16::MAX).to_le_bytes());
}

fn u32le(out: &mut Vec<u8>, v: usize) {
    out.extend_from_slice(&u32::try_from(v).unwrap_or(u32::MAX).to_le_bytes());
}

/// ICO file: a directory, then one 32-bit BMP image per size.
fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| bmp(s)).collect();
    let mut out = Vec::new();
    u16le(&mut out, 0);
    u16le(&mut out, 1); // type: icon
    u16le(&mut out, sizes.len());
    let mut offset = 6 + 16 * sizes.len();
    for (&size, image) in sizes.iter().zip(&images) {
        // 0 stands for 256.
        let dim = u8::try_from(size).unwrap_or(0);
        out.extend_from_slice(&[dim, dim, 0, 0]);
        u16le(&mut out, 1); // planes
        u16le(&mut out, 32); // bits per pixel
        u32le(&mut out, image.len());
        u32le(&mut out, offset);
        offset += image.len();
    }
    for image in images {
        out.extend(image);
    }
    out
}

/// One icon image: BITMAPINFOHEADER (height doubled: colour + mask), BGRA
/// rows bottom-up, then the 1-bit mask (1 = transparent) older renderers read.
fn bmp(size: u32) -> Vec<u8> {
    let n = size as usize;
    let rgba = logo::rgba(size);
    let mask_row = n.div_ceil(32) * 4;
    let mut out = Vec::new();
    u32le(&mut out, 40); // header size
    u32le(&mut out, n); // width
    u32le(&mut out, 2 * n); // height: colour + mask
    u16le(&mut out, 1); // planes
    u16le(&mut out, 32); // bits per pixel
    u32le(&mut out, 0); // no compression
    u32le(&mut out, n * n * 4 + mask_row * n);
    for _ in 0..4 {
        u32le(&mut out, 0); // resolution x / y, palette sizes
    }
    for y in (0..n).rev() {
        for &[r, g, b, a] in rgba[y * n * 4..(y + 1) * n * 4].as_chunks::<4>().0 {
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    for y in (0..n).rev() {
        let mut row = vec![0u8; mask_row];
        for x in 0..n {
            if rgba[(y * n + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend(row);
    }
    out
}
