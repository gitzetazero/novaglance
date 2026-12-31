//! The dongle on macOS.

use std::sync::mpsc::Sender;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::engine::{Dongle, Frame, Gone, Message, Usb, is_news};
use crate::protocol::Report;

/// Nova 5 first; the others are Nova 5X models.
const PRODUCTS: [u16; 3] = [0x2232, 0x2253, 0x2264];

pub struct System {
    api: Option<HidApi>,
}

impl System {
    pub fn new() -> Self {
        System { api: None }
    }
}

impl Usb for System {
    type Dongle = HidDevice;

    fn open(&mut self, news: &Sender<Message>) -> Result<Option<HidDevice>, Gone> {
        if self.api.is_none() {
            // Only our own dongle is looked for, further down.
            HidApi::disable_device_discovery();
            self.api = Some(HidApi::new().map_err(|_| Gone)?);
        }
        let api = self.api.as_mut().ok_or(Gone)?;
        api.reset_devices().map_err(|_| Gone)?;
        for product in PRODUCTS {
            api.add_devices(0x1038, product).map_err(|_| Gone)?;
        }
        let find = |interface| {
            api.device_list()
                .find(|d| d.interface_number() == interface)
        };
        let Some(device) = find(3) else {
            return Ok(None);
        };
        let dongle = device.open_device(api).map_err(|error| {
            eprintln!("NovaGlance cannot open the dongle: {error}");
            Gone
        })?;
        if let Some(Ok(events)) = find(5).map(|device| device.open_device(api)) {
            let news = news.clone();
            std::thread::spawn(move || {
                let mut frame: Frame = [0; 64];
                // Ends when the dongle is unplugged.
                while events.read(&mut frame).is_ok() {
                    if is_news(&frame) && news.send(Message::News).is_err() {
                        break;
                    }
                }
            });
        }
        Ok(Some(dongle))
    }
}

impl Dongle for HidDevice {
    fn send(&mut self, report: &Report) -> Result<(), Gone> {
        self.write(report).map(|_| ()).map_err(|_| Gone)
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<Frame>, Gone> {
        let mut frame = [0; 64];
        match self.read_timeout(&mut frame, wait.as_millis() as i32) {
            Ok(0) => Ok(None),
            Ok(_) => Ok(Some(frame)),
            Err(_) => Err(Gone),
        }
    }
}
