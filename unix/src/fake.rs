//! A pretend dongle and headset.

use std::collections::VecDeque;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::engine::{Dongle, Frame, Gone, Message, Usb};
use crate::protocol::{Report, SAVE, Setting};

pub struct Headset {
    pub plugged_in: bool,
    pub on: bool,
    pub silent: bool,
    pub battery: u8,
    /// In the order of `Setting::ALL`.
    pub values: [u8; Setting::COUNT],
    /// Commands that changed or saved something.
    pub changes: Vec<(u8, u8)>,
}

#[derive(Clone)]
pub struct Fake(pub Arc<Mutex<Headset>>);

impl Fake {
    pub fn new() -> Self {
        Fake(Arc::new(Mutex::new(Headset {
            plugged_in: true,
            on: true,
            silent: false,
            battery: 72,
            values: [15, 0, 30, 10, 1, 0],
            changes: Vec::new(),
        })))
    }
}

pub struct FakeDongle {
    headset: Fake,
    answers: VecDeque<Frame>,
}

impl Usb for Fake {
    type Dongle = FakeDongle;

    fn open(&mut self, news: &Sender<Message>) -> Result<Option<FakeDongle>, Gone> {
        if cfg!(not(test)) {
            // Starts charging a little later.
            let (headset, news) = (self.clone(), news.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(2));
                headset.0.lock().unwrap().battery += 2;
                let _ = news.send(Message::News);
            });
        }
        let plugged_in = self.0.lock().unwrap().plugged_in;
        Ok(plugged_in.then(|| FakeDongle {
            headset: self.clone(),
            // Left over from another program.
            answers: VecDeque::from([[0xB0; 64]]),
        }))
    }
}

impl Dongle for FakeDongle {
    fn send(&mut self, report: &Report) -> Result<(), Gone> {
        let mut headset = self.headset.0.lock().unwrap();
        if !headset.plugged_in {
            return Err(Gone);
        }
        let command = report[1];
        if *report == SAVE {
            headset.changes.push((command, 0));
            return Ok(());
        }
        let changed = Setting::ALL
            .into_iter()
            .position(|setting| setting.report(0)[1] == command);
        if let Some(index) = changed {
            headset.values[index] = report[2];
            headset.changes.push((command, report[2]));
            return Ok(());
        }
        let mut frame = [0; 64];
        frame[0] = command;
        if command == 0xB0 {
            let radio = if headset.on { 3 } else { 2 };
            frame[1..5].copy_from_slice(&[radio, 2, headset.battery, 3]);
        }
        for (setting, value) in Setting::ALL.into_iter().zip(headset.values) {
            let (query, at) = setting.source();
            if query as u8 == command {
                frame[at] = value;
            }
        }
        if !headset.silent {
            self.answers.push_back(frame);
        }
        Ok(())
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<Frame>, Gone> {
        if !self.headset.0.lock().unwrap().plugged_in {
            return Err(Gone);
        }
        let answer = self.answers.pop_front();
        if answer.is_none() {
            std::thread::sleep(wait);
        }
        Ok(answer)
    }
}
