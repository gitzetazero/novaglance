//! NovaGlance for Linux and macOS: a tray icon with a menu, and popups.
//!
//! What to ask the headset, what to say about it and in which words is shared
//! with the Windows program.

// Some of it is only used there.
#[allow(dead_code)]
#[path = "../../src/alerts.rs"]
mod alerts;
#[allow(dead_code)]
#[path = "../../src/canvas.rs"]
mod canvas;
#[path = "../../src/charge.rs"]
mod charge;
#[allow(dead_code)]
#[path = "../../src/digits.rs"]
mod digits;
#[allow(dead_code)]
#[path = "../../src/lang.rs"]
mod lang;
#[path = "../../src/life.rs"]
mod life;
#[allow(dead_code)]
#[path = "../../src/logo.rs"]
mod logo;
#[path = "../../src/protocol.rs"]
mod protocol;
#[allow(dead_code)]
#[path = "../../src/session.rs"]
mod session;
#[path = "../../src/sound.rs"]
mod sound;
#[path = "../../src/update.rs"]
mod update;
#[allow(dead_code)]
#[path = "../../src/view.rs"]
mod view;

#[cfg_attr(windows, allow(dead_code))]
mod engine;
#[cfg(any(test, feature = "fake"))]
mod fake;
#[cfg_attr(windows, allow(dead_code))]
mod files;
#[cfg_attr(windows, allow(dead_code))]
mod icon;
mod menu;
#[cfg_attr(windows, allow(dead_code))]
mod play;
#[cfg_attr(windows, allow(dead_code))]
mod updates;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(target_os = "linux")]
#[path = "usb_linux.rs"]
#[cfg_attr(feature = "fake", allow(dead_code))]
mod usb;
#[cfg(target_os = "macos")]
#[path = "usb_macos.rs"]
#[cfg_attr(feature = "fake", allow(dead_code))]
mod usb;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() {
    // A second copy would show a second icon.
    let Some(_only) = files::only_one() else {
        eprintln!("NovaGlance is already running.");
        return;
    };
    system::run();
}

/// The Windows program is in the folder above. This one still builds there, so
/// that its tests can run.
#[cfg(windows)]
fn main() {}
