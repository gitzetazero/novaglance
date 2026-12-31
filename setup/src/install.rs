//! Putting NovaGlance on the PC, and taking it off again. Everything is for
//! the current user only, so no administrator rights are needed.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::{env, fs, io};

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW,
    RegSetKeyValueW,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, SHGetKnownFolderPath};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
};
use windows_sys::core::{GUID, HRESULT};
use windows_sys::w;

use crate::startup;

static PROGRAM: &[u8] = include_bytes!(env!("NOVAGLANCE_EXE"));

const EXE: &str = "novaglance.exe";
const REMOVER: &str = "uninstall.exe";
const LINK: &str = "NovaGlance.lnk";

/// Where everything goes.
#[derive(Clone)]
pub struct Place {
    pub folder: PathBuf,
    start_menu: PathBuf,
    desktop: PathBuf,
    settings: String,
    entry: String,
    /// False in tests, which must leave the user's own copy alone.
    real: bool,
}

#[derive(Clone, Copy)]
pub struct Choices {
    /// Empty for the same as Windows.
    pub language: &'static str,
    pub startup: bool,
    pub desktop: bool,
}

pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn known_folder(id: &GUID) -> PathBuf {
    let mut path = null_mut();
    // SAFETY: Windows allocates the zero-terminated path; it is freed below.
    unsafe {
        let result = SHGetKnownFolderPath(id, 0, null_mut(), &mut path);
        let mut text = String::new();
        if result == 0 {
            let len = (0..).take_while(|&i| *path.add(i) != 0).count();
            text = String::from_utf16_lossy(std::slice::from_raw_parts(path, len));
        }
        CoTaskMemFree(path.cast());
        text.into()
    }
}

impl Place {
    pub fn standard() -> Self {
        let local = env::var_os("LOCALAPPDATA").unwrap_or_default();
        Place {
            folder: Path::new(&local).join("Programs").join("NovaGlance"),
            start_menu: known_folder(&FOLDERID_Programs),
            desktop: known_folder(&FOLDERID_Desktop),
            settings: "Software\\NovaGlance".into(),
            entry: "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\NovaGlance".into(),
            real: true,
        }
    }

    pub fn program(&self) -> PathBuf {
        self.folder.join(EXE)
    }

    /// The language chosen in an earlier installation.
    pub fn saved_language(&self) -> String {
        read_text(&self.settings, "Language").unwrap_or_default()
    }

    pub fn install(&self, choices: Choices) -> io::Result<()> {
        if self.folder.as_os_str().is_empty() || !self.folder.is_absolute() {
            return Err(io::Error::other("no folder to install to"));
        }
        if self.real {
            close_running()?;
        }
        fs::create_dir_all(&self.folder)?;
        // Written next to the old one first, so that a full disk breaks nothing.
        let fresh = self.folder.join("novaglance.new");
        fs::write(&fresh, PROGRAM)?;
        fs::rename(&fresh, self.program())?;
        let remover = self.folder.join(REMOVER);
        let me = env::current_exe()?;
        if me != remover {
            fs::copy(me, &remover)?;
        }

        write_text(&self.settings, "Language", choices.language)?;
        link(&self.program(), &self.start_menu.join(LINK))?;
        if choices.desktop {
            link(&self.program(), &self.desktop.join(LINK))?;
        }
        if self.real {
            if choices.startup {
                startup::switch_on(&wide(format!("\"{}\"", self.program().display())));
            } else {
                startup::switch_off();
            }
        }

        // What Windows shows under "Installed apps".
        let remove = format!("\"{}\" --uninstall", remover.display());
        let size = (PROGRAM.len() as u64 + fs::metadata(&remover)?.len()) / 1024;
        for (name, value) in [
            ("DisplayName", "NovaGlance"),
            ("DisplayVersion", env!("CARGO_PKG_VERSION")),
            ("Publisher", "NovaGlance"),
            ("DisplayIcon", &self.program().display().to_string()),
            ("InstallLocation", &self.folder.display().to_string()),
            ("UninstallString", &remove),
        ] {
            write_text(&self.entry, name, value)?;
        }
        write_number(&self.entry, "EstimatedSize", size as u32)?;
        write_number(&self.entry, "NoModify", 1)?;
        write_number(&self.entry, "NoRepair", 1)
    }

    /// Deletes only what `install` made.
    pub fn uninstall(&self) -> io::Result<()> {
        if self.real {
            close_running()?;
        }
        for file in [
            self.program(),
            self.folder.join(REMOVER),
            self.start_menu.join(LINK),
            self.desktop.join(LINK),
        ] {
            match fs::remove_file(file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        // Stays if someone keeps other files in it.
        let _ = fs::remove_dir(&self.folder);
        if self.real {
            startup::switch_off();
        }
        for key in [&self.settings, &self.entry] {
            // SAFETY: the key's name is zero-terminated.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) };
        }
        Ok(())
    }
}

/// Asks a running copy to quit, as its file cannot be replaced until then.
fn close_running() -> io::Result<()> {
    // SAFETY: only handles that Windows gave are passed on.
    unsafe {
        let window = FindWindowW(w!("NovaGlance.Tray"), null());
        if window.is_null() {
            return Ok(());
        }
        let mut id = 0;
        GetWindowThreadProcessId(window, &mut id);
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        PostMessageW(window, WM_CLOSE, 0, 0);
        let ended = process.is_null() || WaitForSingleObject(process, 5_000) == 0;
        CloseHandle(process);
        if ended {
            Ok(())
        } else {
            Err(io::Error::other("NovaGlance is still running"))
        }
    }
}

fn check(code: u32) -> io::Result<()> {
    match code {
        0 => Ok(()),
        _ => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

fn read_text(key: &str, name: &str) -> Option<String> {
    let mut text = [0u16; 64];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: Windows writes at most `size` bytes into `text`.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let len = text.iter().position(|&u| u == 0)?;
    (result == 0).then(|| String::from_utf16_lossy(&text[..len]))
}

fn write_text(key: &str, name: &str, value: &str) -> io::Result<()> {
    let value = wide(value);
    // SAFETY: the length in bytes is passed along.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            value.len() as u32 * 2,
        )
    })
}

fn write_number(key: &str, name: &str, value: u32) -> io::Result<()> {
    // SAFETY: the value is 4 bytes.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            REG_DWORD,
            (&raw const value).cast(),
            4,
        )
    })
}

/// Makes a shortcut. The calling thread has started COM.
fn link(program: &Path, at: &Path) -> io::Result<()> {
    const SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
    const I_SHELL_LINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
    const I_PERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    // Places in the two interfaces' lists of functions.
    const QUERY: usize = 0;
    const RELEASE: usize = 2;
    const SAVE: usize = 6;
    const SET_WORKING_DIRECTORY: usize = 9;
    const SET_PATH: usize = 20;

    type Object = *mut *const *const ();
    type Text = unsafe extern "system" fn(Object, *const u16) -> HRESULT;
    type Query = unsafe extern "system" fn(Object, *const GUID, *mut Object) -> HRESULT;
    type Save = unsafe extern "system" fn(Object, *const u16, i32) -> HRESULT;
    type Release = unsafe extern "system" fn(Object) -> u32;

    let folder = program.parent().unwrap_or(program);
    // SAFETY: the positions and signatures are those of IShellLinkW and
    // IPersistFile, which never change; every object is released once.
    let result = unsafe {
        let mut shell: Object = null_mut();
        let mut result = CoCreateInstance(
            &SHELL_LINK,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &I_SHELL_LINK,
            (&raw mut shell).cast(),
        );
        if result >= 0 {
            let call = |object: Object, at: usize| *(*object).add(at);
            let set_path: Text = std::mem::transmute(call(shell, SET_PATH));
            let set_folder: Text = std::mem::transmute(call(shell, SET_WORKING_DIRECTORY));
            let query: Query = std::mem::transmute(call(shell, QUERY));
            result = set_path(shell, wide(program).as_ptr());
            set_folder(shell, wide(folder).as_ptr());
            let mut file: Object = null_mut();
            if result >= 0 {
                result = query(shell, &I_PERSIST_FILE, &mut file);
            }
            if result >= 0 {
                let save: Save = std::mem::transmute(call(file, SAVE));
                result = save(file, wide(at).as_ptr(), 1);
                let release: Release = std::mem::transmute(call(file, RELEASE));
                release(file);
            }
            let release: Release = std::mem::transmute(call(shell, RELEASE));
            release(shell);
        }
        result
    };
    if result < 0 {
        return Err(io::Error::from_raw_os_error(result));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    #[test]
    fn installs_and_leaves_nothing_behind() {
        // SAFETY: starts COM for this test's thread.
        unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        let root = env::temp_dir().join(format!("novaglance-test-{}", std::process::id()));
        let place = Place {
            folder: root.join("app ä"),
            start_menu: root.join("menu"),
            desktop: root.join("desktop"),
            settings: "Software\\NovaGlanceTest".into(),
            entry: "Software\\NovaGlanceTestEntry".into(),
            real: false,
        };
        fs::create_dir_all(&place.start_menu).unwrap();
        fs::create_dir_all(&place.desktop).unwrap();
        let choices = Choices {
            language: "es",
            startup: false,
            desktop: true,
        };
        // Twice, as an update installs over the old version.
        for _ in 0..2 {
            place.install(choices).unwrap();
        }
        assert_eq!(fs::read(place.program()).unwrap(), PROGRAM);
        assert!(place.folder.join(REMOVER).exists());
        assert!(fs::metadata(place.start_menu.join(LINK)).unwrap().len() > 100);
        assert!(place.desktop.join(LINK).exists());
        assert_eq!(place.saved_language(), "es");
        let entry = |name| read_text(&place.entry, name);
        assert_eq!(entry("DisplayName").unwrap(), "NovaGlance");

        place.uninstall().unwrap();
        assert!(!place.folder.exists());
        assert!(!place.start_menu.join(LINK).exists());
        assert!(!place.desktop.join(LINK).exists());
        assert!(entry("DisplayName").is_none());
        assert_eq!(place.saved_language(), "");
        // Removing twice is not an error.
        place.uninstall().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn someone_elses_files_stay() {
        let root = env::temp_dir().join(format!("novaglance-keep-{}", std::process::id()));
        let place = Place {
            folder: root.clone(),
            start_menu: root.join("none"),
            desktop: root.join("none"),
            settings: "Software\\NovaGlanceTest2".into(),
            entry: "Software\\NovaGlanceTest2Entry".into(),
            real: false,
        };
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("mine.txt"), "x").unwrap();
        fs::write(place.program(), "x").unwrap();
        place.uninstall().unwrap();
        assert!(root.join("mine.txt").exists() && !place.program().exists());
        fs::remove_dir_all(root).unwrap();
    }
}
