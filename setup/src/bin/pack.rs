//! Builds NovaGlance and its setup wizard into one file:
//! `cargo run --manifest-path setup/Cargo.toml --bin pack`

#[allow(dead_code)]
#[path = "../../../src/canvas.rs"]
mod canvas;
#[allow(dead_code)]
#[path = "../../../src/logo.rs"]
mod logo;

use std::path::Path;
use std::process::Command;
use std::{env, fs, io};

use canvas::{Rect, mix};
use logo::Logo;
use windows_sys::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
};

const ICON: u16 = 3;
const GROUP_ICON: u16 = 14;
const VERSION: u16 = 16;
const MANIFEST: u16 = 24;
const SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// Runs without administrator rights, and sharp on every screen.
const MANIFEST_TEXT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
</assembly>"#;

fn main() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()?;
    // Rust's long form of a path confuses some tools.
    let root = root.display().to_string().replacen(r"\\?\", "", 1);
    let root = Path::new(&root);
    let (dist, target) = (root.join("dist"), root.join("target").join("pack"));
    fs::create_dir_all(&dist)?;
    let build = |manifest: &Path, name: &str, program: Option<&Path>| -> io::Result<_> {
        let mut cargo = Command::new(env::var_os("CARGO").unwrap_or("cargo".into()));
        cargo.args(["build", "--release", "--bin", name]);
        cargo.arg("--manifest-path").arg(manifest);
        cargo.arg("--target-dir").arg(&target);
        if let Some(program) = program {
            cargo.env("NOVAGLANCE_EXE", program);
        }
        if !cargo.status()?.success() {
            return Err(io::Error::other(format!("{name} did not build")));
        }
        Ok(target.join("release").join(format!("{name}.exe")))
    };

    let app = dist.join("novaglance.exe");
    fs::copy(build(&root.join("Cargo.toml"), "novaglance", None)?, &app)?;
    stamp(&app, "NovaGlance", "novaglance.exe")?;

    let manifest = root.join("setup").join("Cargo.toml");
    let setup = dist.join("NovaGlance-Setup.exe");
    fs::copy(build(&manifest, "novaglance-setup", Some(&app))?, &setup)?;
    stamp(&setup, "NovaGlance Setup", "NovaGlance-Setup.exe")?;
    println!(
        "{} ({} KB)",
        setup.display(),
        fs::metadata(&setup)?.len() / 1024
    );
    Ok(())
}

/// Adds the icon, the version and the manifest to a program.
fn stamp(program: &Path, title: &str, file: &str) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = program.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path is zero-terminated; every block's length is passed.
    unsafe {
        let update = BeginUpdateResourceW(path.as_ptr(), 0);
        if update.is_null() {
            return Err(io::Error::last_os_error());
        }
        let add = |kind: u16, id: u16, data: &[u8]| {
            let (kind, id) = (kind as usize as *const u16, id as usize as *const u16);
            match UpdateResourceW(update, kind, id, 0, data.as_ptr().cast(), data.len() as u32) {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            }
        };
        let mut group = Vec::new();
        group.extend(
            [0u16, 1, SIZES.len() as u16]
                .iter()
                .flat_map(|v| v.to_le_bytes()),
        );
        for (index, size) in SIZES.into_iter().enumerate() {
            let (image, id) = (icon(size), index as u16 + 1);
            add(ICON, id, &image)?;
            // 0 stands for 256.
            group.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
            group.extend((image.len() as u32).to_le_bytes());
            group.extend(id.to_le_bytes());
        }
        add(GROUP_ICON, 1, &group)?;
        add(VERSION, 1, &version(title, file))?;
        add(MANIFEST, 1, MANIFEST_TEXT.as_bytes())?;
        if EndUpdateResourceW(update, 0) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// The logo on a rounded tile, as Windows stores icons.
fn icon(size: usize) -> Vec<u8> {
    let side = size as f32;
    let margin = (side * 0.14) as usize;
    let logo = Logo {
        size: side - 2.0 * margin as f32,
        battery: Some(72.0),
        cups: logo::WIDE,
        frame: 0xFFFFFF,
        charge: 0x80D5D0,
        empty: 0xFFFFFF,
    };
    let tile = Rect::new(0.0, 0.0, side, side);
    let mut out = Vec::new();
    out.extend(40u32.to_le_bytes());
    out.extend((size as u32).to_le_bytes());
    // Twice the height, for the picture and the mask below it.
    out.extend((size as u32 * 2).to_le_bytes());
    out.extend([1, 0, 32, 0]);
    out.extend([0; 24]);
    for y in (0..size).rev() {
        for x in 0..size {
            let mut color = mix(0x00504D, 0x006A66, 1.0 - y as f32 / side);
            if (margin..size - margin).contains(&x) && (margin..size - margin).contains(&y) {
                let (ink, alpha) = logo.pixel(x - margin, y - margin);
                color = mix(color, ink, alpha);
            }
            let alpha = (tile.coverage(side * 0.24, x, y) * 255.0) as u32;
            out.extend((alpha << 24 | color).to_le_bytes());
        }
    }
    // The mask is not used, as the picture has its own transparency.
    out.resize(out.len() + size.div_ceil(32) * 4 * size, 0);
    out
}

fn version(title: &str, file: &str) -> Vec<u8> {
    let number = env!("CARGO_PKG_VERSION");
    let mut parts = number.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    let (high, low) = (next() << 16 | next(), next() << 16);
    let mut fixed = Vec::new();
    for value in [
        0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0,
    ] {
        fixed.extend(u32::to_le_bytes(value));
    }
    let strings: Vec<_> = [
        ("FileDescription", title),
        ("FileVersion", number),
        ("LegalCopyright", "MIT License"),
        ("OriginalFilename", file),
        ("ProductName", "NovaGlance"),
        ("ProductVersion", number),
    ]
    .into_iter()
    .map(|(name, value)| {
        let units: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        block(name, 1, units.len(), &bytes, &[])
    })
    .collect();
    let table = block("040904B0", 1, 0, &[], &strings);
    let info = block("StringFileInfo", 1, 0, &[], &[table]);
    let translation = block("Translation", 0, 4, &[0x09, 0x04, 0xB0, 0x04], &[]);
    let var = block("VarFileInfo", 1, 0, &[], &[translation]);
    block("VS_VERSION_INFO", 0, fixed.len(), &fixed, &[info, var])
}

/// One block of a version resource; blocks nest, each on a 4-byte border.
fn block(name: &str, text: u16, length: usize, value: &[u8], inner: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0, 0];
    out.extend((length as u16).to_le_bytes());
    out.extend(text.to_le_bytes());
    out.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    out.resize(out.len().next_multiple_of(4), 0);
    out.extend(value);
    for part in inner {
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(part);
    }
    let total = out.len() as u16;
    out[..2].copy_from_slice(&total.to_le_bytes());
    out
}
