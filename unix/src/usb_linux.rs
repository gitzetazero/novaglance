//! The dongle on Linux, through the files the kernel offers for it.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::engine::{Dongle, Frame, Gone, Message, Usb, is_news};
use crate::protocol::Report;

/// Nova 5 first; the others are Nova 5X models.
const PRODUCTS: [&str; 3] = [
    "HID_ID=0003:00001038:00002232",
    "HID_ID=0003:00001038:00002253",
    "HID_ID=0003:00001038:00002264",
];

pub struct System {
    told: bool,
}

impl System {
    pub fn new() -> Self {
        System { told: false }
    }
}

/// Finds one of the dongle's USB interfaces.
fn find(interface: u8) -> Option<PathBuf> {
    let place = format!("/input{interface}");
    let devices = fs::read_dir("/sys/class/hidraw").ok()?;
    let device = devices.flatten().find(|device| {
        let about = fs::read_to_string(device.path().join("device/uevent")).unwrap_or_default();
        let mut lines = about.lines();
        let known = lines.clone().any(|line| PRODUCTS.contains(&line));
        known && lines.any(|line| line.starts_with("HID_PHYS=") && line.ends_with(&place))
    })?;
    Some(PathBuf::from("/dev").join(device.file_name()))
}

impl Usb for System {
    type Dongle = File;

    fn open(&mut self, news: &Sender<Message>) -> Result<Option<File>, Gone> {
        let Some(path) = find(3) else {
            return Ok(None);
        };
        let open = OpenOptions::new().read(true).write(true).open(&path);
        let dongle = open.map_err(|error| {
            if !self.told {
                eprintln!("NovaGlance cannot open {}: {error}", path.display());
                eprintln!("Is 70-novaglance.rules installed? See the README.");
                self.told = true;
            }
            Gone
        })?;
        if let Some(Ok(mut events)) = find(5).map(File::open) {
            let news = news.clone();
            std::thread::spawn(move || {
                let mut frame: Frame = [0; 64];
                // Ends when the dongle is unplugged.
                while events.read(&mut frame).is_ok_and(|length| length > 0) {
                    if is_news(&frame) && news.send(Message::News).is_err() {
                        break;
                    }
                }
            });
        }
        Ok(Some(dongle))
    }
}

impl Dongle for File {
    fn send(&mut self, report: &Report) -> Result<(), Gone> {
        self.write_all(report).map_err(|_| Gone)
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<Frame>, Gone> {
        let mut poll = libc::pollfd {
            fd: self.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `poll` is one local entry, as the count says.
        let ready = unsafe { libc::poll(&mut poll, 1, wait.as_millis() as i32) };
        if ready <= 0 {
            return Ok(None);
        }
        let mut frame = [0; 64];
        match self.read(&mut frame) {
            Ok(length) if length > 0 => Ok(Some(frame)),
            _ => Err(Gone),
        }
    }
}
