//! Build script: embeds `oxtree.ico` into the Win32 resources of `oxtree.exe`
//! on Windows MSVC builds (no external build-dependencies).

#[cfg(windows)]
#[path = "src/logo.rs"]
mod logo;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/logo.rs");

    #[cfg(windows)]
    win::embed_icon();
}

#[cfg(windows)]
mod win {
    use std::env;
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

    pub fn embed_icon() {
        if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
            || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
        {
            return;
        }

        let Some(out_dir) = env::var_os("OUT_DIR").map(PathBuf::from) else {
            println!("cargo:warning=OUT_DIR missing; skipping Windows icon embedding");
            return;
        };

        let Some(rc_exe) = find_rc_exe() else {
            println!("cargo:warning=rc.exe not found; oxtree.exe will not embed an icon resource");
            return;
        };

        let ico_path = out_dir.join("oxtree.ico");
        let rc_path = out_dir.join("oxtree.rc");
        let res_path = out_dir.join("oxtree.res");

        if let Err(err) = fs::write(&ico_path, ico(&SIZES))
            .and_then(|()| fs::write(&rc_path, "1 ICON \"oxtree.ico\"\n"))
        {
            println!("cargo:warning=failed to write icon resource files: {err}");
            return;
        }

        let status = Command::new(&rc_exe)
            .current_dir(&out_dir)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status();

        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg-bin=oxtree={}", res_path.display());
            }
            Ok(s) => {
                println!("cargo:warning=rc.exe exited with {s}; skipping Windows icon embedding");
            }
            Err(err) => {
                println!("cargo:warning=failed to run rc.exe ({err}); skipping icon embedding");
            }
        }
    }

    fn find_rc_exe() -> Option<PathBuf> {
        if Command::new("rc.exe").arg("/?").output().is_ok() {
            return Some(PathBuf::from("rc.exe"));
        }

        let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
            Ok("aarch64") => "arm64",
            Ok("x86") => "x86",
            _ => "x64",
        };

        let roots = [
            env::var_os("ProgramFiles(x86)").map(PathBuf::from),
            env::var_os("ProgramFiles").map(PathBuf::from),
        ];

        let mut candidates: Vec<PathBuf> = Vec::new();
        for root in roots.into_iter().flatten() {
            let bin = root.join("Windows Kits").join("10").join("bin");
            let Ok(entries) = fs::read_dir(&bin) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path().join(arch).join("rc.exe");
                if path.is_file() {
                    candidates.push(path);
                }
            }
        }
        candidates.sort();
        candidates.pop()
    }

    fn u16le(out: &mut Vec<u8>, v: usize) {
        out.extend_from_slice(&u16::try_from(v).unwrap_or(u16::MAX).to_le_bytes());
    }

    fn u32le(out: &mut Vec<u8>, v: usize) {
        out.extend_from_slice(&u32::try_from(v).unwrap_or(u32::MAX).to_le_bytes());
    }

    fn ico(sizes: &[u32]) -> Vec<u8> {
        let images: Vec<Vec<u8>> = sizes.iter().map(|&s| bmp(s)).collect();
        let mut out = Vec::new();
        u16le(&mut out, 0);
        u16le(&mut out, 1);
        u16le(&mut out, sizes.len());
        let mut offset = 6 + 16 * sizes.len();
        for (&size, image) in sizes.iter().zip(&images) {
            let dim = u8::try_from(size).unwrap_or(0);
            out.extend_from_slice(&[dim, dim, 0, 0]);
            u16le(&mut out, 1);
            u16le(&mut out, 32);
            u32le(&mut out, image.len());
            u32le(&mut out, offset);
            offset += image.len();
        }
        for image in images {
            out.extend(image);
        }
        out
    }

    fn bmp(size: u32) -> Vec<u8> {
        let n = size as usize;
        let rgba = super::logo::rgba(size);
        let mask_row = n.div_ceil(32) * 4;
        let mut out = Vec::new();
        u32le(&mut out, 40);
        u32le(&mut out, n);
        u32le(&mut out, 2 * n);
        u16le(&mut out, 1);
        u16le(&mut out, 32);
        u32le(&mut out, 0);
        u32le(&mut out, n * n * 4 + mask_row * n);
        for _ in 0..4 {
            u32le(&mut out, 0);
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
}
