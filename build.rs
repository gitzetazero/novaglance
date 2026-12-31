//! Turns `lang/*.txt` into Rust, where a missing or misspelt phrase stops the
//! build, and picks the picture of the headset.

#[allow(dead_code)]
#[path = "src/canvas.rs"]
mod canvas;
#[allow(dead_code)]
#[path = "src/logo.rs"]
mod logo;

use std::collections::BTreeMap;
use std::fmt::Write;
use std::{env, fs, path::Path};

type Entries = BTreeMap<String, String>;

fn read(path: &Path) -> (Entries, Vec<(String, String)>) {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (mut entries, mut order, mut section) = (Entries::new(), Vec::new(), String::new());
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_string();
            continue;
        }
        let (key, value) = line
            .split_once(" = ")
            .unwrap_or_else(|| panic!("{}: not `key = text`: {line}", path.display()));
        order.push((section.clone(), key.to_string()));
        entries.insert(key.to_string(), value.to_string());
    }
    (entries, order)
}

/// Uses the picture in `assets`, or draws a white headset if there is none.
fn headset(folder: &Path, name: &str, size: u16) {
    let source = folder.join(name);
    println!("cargo:rerun-if-changed={}", source.display());
    let picture = fs::read(source).unwrap_or_else(|_| {
        let logo = logo::Logo {
            size: size.into(),
            battery: Some(100.0),
            cups: logo::WIDE,
            frame: 0xF2F5F4,
            charge: 0xFFFFFF,
            empty: 0xFFFFFF,
        };
        let mut out = [size.to_le_bytes(), size.to_le_bytes()].concat();
        for at in 0..size as usize * size as usize {
            let (color, alpha) = logo.pixel(at % size as usize, at / size as usize);
            let part = |shift: u32| ((color >> shift & 255) as f32 * alpha) as u8;
            out.extend([part(0), part(8), part(16), (alpha * 255.0) as u8]);
        }
        out
    });
    let target = Path::new(&env::var("OUT_DIR").unwrap()).join(name);
    fs::write(target, picture).unwrap();
}

fn main() {
    let package = env::var("CARGO_PKG_NAME").unwrap();
    let setup = package == "novaglance-setup";
    let unix = package == "novaglance-unix";
    let inside = setup || unix;
    let folder = if inside { "../lang" } else { "lang" };
    println!("cargo:rerun-if-changed={folder}");
    let folder = Path::new(folder);
    let assets = Path::new(if inside { "../assets" } else { "assets" });
    if setup {
        headset(assets, "headset-large.bin", 640);
    }
    if !unix {
        headset(assets, "headset-small.bin", 300);
    }

    let (english, order) = read(&folder.join("en.txt"));
    let keys: Vec<&String> = order
        .iter()
        .filter(|(section, _)| match section.as_str() {
            "setup" => setup,
            "unix" => unix,
            other => other == "app",
        })
        .map(|(_, key)| key)
        .collect();
    let mut out = String::from("/// Every phrase, in one language.\npub struct Words {\n");
    for key in &keys {
        writeln!(
            out,
            "    /// {}\n    pub {key}: &'static str,",
            english[*key]
        )
        .unwrap();
    }
    out.push_str("}\n\npub static ALL: &[Language] = &[\n");
    let list = fs::read_to_string(folder.join("order.txt")).unwrap();
    for tag in list.lines() {
        let (entries, theirs) = read(&folder.join(format!("{tag}.txt")));
        for (section, key) in &theirs {
            let known = section.is_empty() || english.contains_key(key);
            assert!(known, "{tag}.txt: unknown key {key}");
        }
        let font = match entries.get("font") {
            Some(font) => {
                let units: Vec<u16> = font.encode_utf16().chain([0]).collect();
                format!("Some(&{units:?})")
            }
            None => "None".into(),
        };
        let rtl = entries.get("direction").is_some_and(|d| d == "rtl");
        let name = &entries["name"];
        writeln!(
            out,
            "Language {{ tag: {tag:?}, name: {name:?}, font: {font}, rtl: {rtl}, words: Words {{"
        )
        .unwrap();
        for key in &keys {
            let text = entries
                .get(*key)
                .unwrap_or_else(|| panic!("{tag}.txt: {key} is missing"));
            let gaps = |s: &str| s.matches("{}").count();
            assert_eq!(gaps(text), gaps(&english[*key]), "{tag}.txt: {{}} in {key}");
            writeln!(out, "    {key}: {text:?},").unwrap();
        }
        out.push_str("} },\n");
    }
    out.push_str("];\n");
    let target = Path::new(&env::var("OUT_DIR").unwrap()).join("languages.rs");
    fs::write(target, out).unwrap();

    if setup {
        // The program to install. Without it the wizard still builds, for tests.
        println!("cargo:rerun-if-env-changed=NOVAGLANCE_EXE");
        let program = env::var("NOVAGLANCE_EXE").unwrap_or_else(|_| {
            let empty = Path::new(&env::var("OUT_DIR").unwrap()).join("empty");
            fs::write(&empty, []).unwrap();
            empty.display().to_string()
        });
        println!("cargo:rerun-if-changed={program}");
        println!("cargo:rustc-env=NOVAGLANCE_EXE={program}");
    }
}
