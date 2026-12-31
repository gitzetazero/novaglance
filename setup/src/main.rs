//! The setup wizard of NovaGlance. It also removes the program again.
#![cfg_attr(not(test), windows_subsystem = "windows")]

#[allow(dead_code)]
#[path = "../../src/anim.rs"]
mod anim;
#[allow(dead_code)]
#[path = "../../src/canvas.rs"]
mod canvas;
mod install;
#[allow(dead_code)]
#[path = "../../src/lang.rs"]
mod lang;
#[allow(dead_code)]
#[path = "../../src/logo.rs"]
mod logo;
#[allow(dead_code)]
#[path = "../../src/paint.rs"]
mod paint;
#[allow(dead_code)]
#[path = "../../src/startup.rs"]
mod startup;
mod wizard;

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

use install::Place;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

fn main() {
    let mut arguments = env::args_os().skip(1);
    let first = arguments.next();
    let mut place = Place::standard();
    let removing = first.as_ref().is_some_and(|a| a == "--uninstall");
    if !removing {
        wizard::run(place, false);
        return;
    }
    let Ok(me) = env::current_exe() else {
        return;
    };
    match arguments.next() {
        // A program cannot delete itself, so a copy of it does the work.
        None => {
            let name = format!("NovaGlance-remove-{}.exe", std::process::id());
            let copy = env::temp_dir().join(name);
            if fs::copy(&me, &copy).is_ok() {
                let folder = me.parent().unwrap_or(&me);
                let _ = Command::new(copy).arg("--uninstall").arg(folder).spawn();
            }
        }
        Some(folder) => {
            place.folder = PathBuf::from(folder);
            wizard::run(place, true);
            // The copy goes once it has ended.
            let command = format!("ping -n 3 127.0.0.1 >nul & del \"{}\"", me.display());
            let _ = Command::new("cmd")
                .raw_arg(format!("/d /c \"{command}\""))
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
    }
}
