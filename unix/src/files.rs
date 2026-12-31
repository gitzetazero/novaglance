//! What is kept between starts, and starting at login.

use std::fs::{self, File, TryLockError};
use std::path::PathBuf;
use std::{env, io};

use crate::lang;
use crate::life::{Life, SAVED_LEN};
use crate::update::Version;

const LIFE: &str = "battery-life";
const LANGUAGE: &str = "language";
/// Exists while checking for updates every day is switched off.
const NO_UPDATES: &str = "no-update-checks";
/// The last new version there was a popup about.
const TOLD: &str = "told-version";

fn home() -> PathBuf {
    env::home_dir().unwrap_or_default()
}

/// The folder named by an `XDG` variable, or its usual place.
#[cfg(not(target_os = "macos"))]
fn xdg(variable: &str, usual: &str) -> PathBuf {
    match env::var_os(variable).map(PathBuf::from) {
        Some(folder) if folder.is_absolute() => folder,
        _ => home().join(usual),
    }
}

/// Our own folder.
pub fn folder() -> PathBuf {
    #[cfg(target_os = "macos")]
    let folder = home().join("Library/Application Support/NovaGlance");
    #[cfg(not(target_os = "macos"))]
    let folder = xdg("XDG_CONFIG_HOME", ".config").join("novaglance");
    folder
}

pub fn write(name: &str, data: &[u8]) -> io::Result<PathBuf> {
    let path = folder().join(name);
    fs::create_dir_all(folder())?;
    // A crash halfway must not leave half a file.
    let new = path.with_extension("new");
    fs::write(&new, data)?;
    fs::rename(new, &path)?;
    Ok(path)
}

/// Holds a lock for as long as the program runs. `None` if another has it.
pub fn only_one() -> Option<Option<File>> {
    let open = || {
        fs::create_dir_all(folder())?;
        File::create(folder().join("lock"))
    };
    let Ok(file) = open() else {
        return Some(None);
    };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => None,
        _ => Some(Some(file)),
    }
}

pub fn load_life() -> Life {
    let saved = fs::read(folder().join(LIFE)).unwrap_or_default();
    match <&[u8; SAVED_LEN]>::try_from(saved.as_slice()) {
        Ok(saved) => Life::load(saved),
        Err(_) => Life::new(),
    }
}

pub fn save_life(life: &Life) {
    report(write(LIFE, &life.save()));
}

pub fn load_language() -> usize {
    let tag = fs::read_to_string(folder().join(LANGUAGE)).unwrap_or_default();
    let known = lang::ALL.iter().position(|l| l.tag == tag.trim());
    known.map_or(0, |index| index + 1)
}

pub fn save_language(choice: usize) {
    let tag = choice
        .checked_sub(1)
        .map_or("", |index| lang::ALL[index].tag);
    report(write(LANGUAGE, tag.as_bytes()));
}

pub fn checks_daily() -> bool {
    !folder().join(NO_UPDATES).exists()
}

pub fn check_daily(on: bool) {
    if on {
        report(fs::remove_file(folder().join(NO_UPDATES)));
    } else {
        report(write(NO_UPDATES, &[]));
    }
}

pub fn told_version() -> Version {
    let saved = fs::read(folder().join(TOLD)).unwrap_or_default();
    <[u8; 4]>::try_from(saved).map_or(Version::NONE, |saved| Version(u32::from_be_bytes(saved)))
}

pub fn save_told_version(version: Version) {
    report(write(TOLD, &version.0.to_be_bytes()));
}

fn report<T>(result: io::Result<T>) {
    if let Err(error) = result {
        eprintln!("NovaGlance could not save: {error}");
    }
}

/// The file that makes the system start this program at login.
fn login_file() -> PathBuf {
    #[cfg(target_os = "macos")]
    let file = home().join("Library/LaunchAgents/io.github.gitzetazero.novaglance.plist");
    #[cfg(not(target_os = "macos"))]
    let file = xdg("XDG_CONFIG_HOME", ".config").join("autostart/novaglance.desktop");
    file
}

pub fn starts_at_login() -> bool {
    login_file().exists()
}

pub fn start_at_login(on: bool) {
    let file = login_file();
    if !on {
        report(fs::remove_file(file));
        return;
    }
    let add = || {
        let program = env::current_exe()?;
        let program = program.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
        fs::create_dir_all(file.parent().unwrap())?;
        #[cfg(target_os = "macos")]
        let text = launch_agent(program);
        #[cfg(not(target_os = "macos"))]
        let text = desktop_entry(program);
        fs::write(&file, text)
    };
    report(add());
}

#[cfg(any(test, not(target_os = "macos")))]
fn desktop_entry(program: &str) -> String {
    // Escaped once for the quotes and once for the file itself.
    let mut quoted = String::new();
    for letter in program.chars() {
        match letter {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => quoted.extend([r"\\", &letter.to_string()]),
            '%' => quoted.push_str("%%"),
            other => quoted.push(other),
        }
    }
    format!(
        "[Desktop Entry]\nType=Application\nName=NovaGlance\nExec=\"{quoted}\"\n\
         Icon=novaglance\nTerminal=false\n"
    )
}

#[cfg(any(test, target_os = "macos"))]
fn launch_agent(program: &str) -> String {
    let program = program.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>io.github.gitzetazero.novaglance</string>
  <key>ProgramArguments</key><array><string>{program}</string></array>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unusual_paths_are_quoted() {
        let entry = desktop_entry(r#"/opt/my apps/100% $a"b"#);
        assert!(
            entry.contains(r#"Exec="/opt/my apps/100%% \\$a\\"b""#),
            "{entry}"
        );
        let agent = launch_agent("/Applications/A & B.app/x");
        assert!(agent.contains("<string>/Applications/A &amp; B.app/x</string>"));
    }
}
