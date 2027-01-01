//! The part between the headset and the screen. It runs on one thread that
//! sleeps until there is something to do.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use crate::alerts::{Alerts, Notice};
use crate::charge::Charge;
use crate::lang;
use crate::life::Life;
use crate::protocol::{Query, Report, Setting};
use crate::session::{Link, SAVE_MS, Session, Step};
use crate::sound::Sound;
use crate::update::{self, Update, Version};

pub const POLL: Duration = Duration::from_secs(10);
const REPLY: Duration = Duration::from_secs(1);
/// Lets a burst of news from the headset end first.
const SETTLE: Duration = Duration::from_millis(300);
const RECONNECT: Duration = Duration::from_secs(2);

/// What the dongle says, from the command byte on.
pub type Frame = [u8; 64];

/// The connection to the dongle broke.
#[derive(Debug)]
pub struct Gone;

/// Whether the headset spoke up by itself. Our own questions may be echoed.
#[cfg_attr(any(windows, feature = "fake"), allow(dead_code))]
pub fn is_news(frame: &Frame) -> bool {
    frame[0] != 0 && Query::ALL.iter().all(|&query| query as u8 != frame[0])
}

/// An open dongle.
pub trait Dongle {
    fn send(&mut self, report: &Report) -> Result<(), Gone>;
    /// Waits for the next frame. `None` when the time is up.
    fn receive(&mut self, wait: Duration) -> Result<Option<Frame>, Gone>;
}

pub trait Usb {
    type Dongle: Dongle;
    /// `Ok(None)` if no dongle is plugged in, `Err` if it cannot be used.
    /// Also has `news` told whenever the headset speaks up by itself.
    fn open(&mut self, news: &Sender<Message>) -> Result<Option<Self::Dongle>, Gone>;
}

pub trait Screen {
    fn update(&mut self, state: &State);
    fn popup(&mut self, notice: Notice);
    fn play(&mut self, sound: Sound);
    /// Keeps the measured battery life for the next start.
    fn save(&mut self, life: &Life);
    fn choose_language(&mut self, choice: usize);
    fn start_at_login(&mut self, on: bool);
    fn check_daily(&mut self, on: bool);
    /// Has the newest version sent as `Message::Checked`.
    fn look_for_update(&mut self, answer: Sender<Message>);
    fn open_update(&mut self);
    /// The last version there was a popup about.
    fn told(&mut self) -> Version;
    fn save_told(&mut self, version: Version);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Message {
    /// The headset has something new.
    News,
    Refresh,
    Change(Setting, u8),
    /// 0 is the system's language; others are entries of `lang::ALL`, plus 1.
    Language(usize),
    Startup(bool),
    /// Whether to check for updates every day.
    Daily(bool),
    /// Opens the page of a new version, or looks for one.
    Update,
    /// The newest version, or `None` if there was no answer.
    Checked(Option<Version>),
    Quit,
}

/// Everything the screen shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct State {
    pub session: Session,
    pub life: Life,
    pub language: usize,
    pub startup: bool,
    pub daily: bool,
    pub update: Update,
}

pub struct Core<U: Usb, S: Screen> {
    usb: U,
    screen: S,
    news: Sender<Message>,
    dongle: Option<U::Dongle>,
    state: State,
    shown: Option<State>,
    last_link: Link,
    alerts: Alerts,
    charge: Charge,
    started: Instant,
    /// Asks for the settings too, not just the status.
    everything: bool,
    /// Whether the user is waiting for a check for updates.
    update_asked: bool,
    /// When to look for one next.
    next_check: Instant,
    /// When to have the headset keep what was changed.
    save_at: Option<Instant>,
}

impl<U: Usb, S: Screen> Core<U, S> {
    pub fn new(usb: U, screen: S, news: Sender<Message>, state: State) -> Self {
        Core {
            usb,
            screen,
            news,
            dongle: None,
            state,
            shown: None,
            last_link: Link::Starting,
            alerts: Alerts::new(),
            charge: Charge::new(),
            started: Instant::now(),
            everything: true,
            update_asked: false,
            next_check: Instant::now() + Duration::from_millis(update::FIRST_MS),
            save_at: None,
        }
    }

    pub fn run(mut self, inbox: &Receiver<Message>) {
        let mut next = Instant::now() + self.refresh();
        loop {
            let due = self.save_at.map_or(next, |at| at.min(next));
            let wait = due.saturating_duration_since(Instant::now());
            match inbox.recv_timeout(wait) {
                Ok(Message::Quit) | Err(RecvTimeoutError::Disconnected) => {
                    self.save_settings();
                    return;
                }
                Ok(Message::News) => {
                    self.everything = true;
                    next = next.min(Instant::now() + SETTLE);
                }
                Ok(message) => next = Instant::now() + self.handle(message),
                Err(RecvTimeoutError::Timeout) if due < next => self.save_settings(),
                Err(RecvTimeoutError::Timeout) => {
                    next = Instant::now() + self.refresh();
                    self.check_daily();
                }
            }
        }
    }

    /// Does what was picked in the menu. Returns when to check again.
    pub fn handle(&mut self, message: Message) -> Duration {
        match message {
            Message::Change(setting, value) => {
                let before = self.state.session.value(setting);
                self.state.session.change(setting, value);
                if before.is_some_and(|before| before != value) {
                    let position = setting.position(value) as u8;
                    self.screen.play(Sound::Option(setting, position));
                }
                if let Some(notice) = Notice::about(setting, before, value) {
                    self.screen.popup(notice);
                }
                let wait = self.talk();
                if self.state.session.unsaved() {
                    self.save_at = Some(Instant::now() + Duration::from_millis(SAVE_MS.into()));
                }
                return wait;
            }
            Message::Language(choice) => {
                if choice != self.state.language {
                    self.screen.play(Sound::Language);
                }
                self.state.language = choice;
                self.screen.choose_language(choice);
                // The words changed, so everything is drawn again.
                self.shown = None;
            }
            Message::Startup(on) => {
                self.state.startup = on;
                self.screen.start_at_login(on);
                self.screen.play(Sound::Startup(on));
            }
            Message::Daily(on) => {
                self.state.daily = on;
                self.screen.check_daily(on);
                self.screen.play(Sound::Daily(on));
            }
            Message::Update => {
                if let Update::Newer(_) = self.state.update {
                    self.screen.open_update();
                } else {
                    self.update_asked = true;
                    self.state.update = Update::Checking;
                    self.look_for_update();
                }
            }
            Message::Checked(answer) => self.checked(answer),
            Message::Refresh => self.everything = true,
            Message::News | Message::Quit => {}
        }
        self.refresh()
    }

    /// Has the headset keep what was changed. If the dongle is gone, the next
    /// check finds out.
    fn save_settings(&mut self) {
        self.save_at = None;
        if let (Some(report), Some(dongle)) = (self.state.session.save(), &mut self.dongle) {
            let _ = dongle.send(&report);
        }
    }

    fn look_for_update(&mut self) {
        self.next_check = Instant::now() + Duration::from_millis(update::RETRY_MS);
        self.screen.look_for_update(self.news.clone());
    }

    /// Called together with the check of the headset, so that it needs no
    /// waking up of its own.
    fn check_daily(&mut self) {
        if self.state.daily && Instant::now() >= self.next_check {
            self.look_for_update();
        }
    }

    fn checked(&mut self, answer: Option<Version>) {
        let asked = std::mem::take(&mut self.update_asked);
        let told = self.screen.told();
        let (now, notice) = self.state.update.answered(answer, asked, told);
        self.state.update = now;
        if answer.is_some() {
            self.next_check = Instant::now() + Duration::from_millis(update::DAY_MS);
        }
        if let Update::Newer(version) = now {
            self.screen.save_told(version);
        }
        if let Some(notice) = notice {
            self.screen.popup(notice);
        }
        if let Some(Notice::Update(_)) = notice {
            self.screen.play(Sound::Update);
        }
    }

    /// Connects if needed and asks the headset for its current state.
    pub fn refresh(&mut self) -> Duration {
        if self.dongle.is_none() {
            match self.usb.open(&self.news) {
                Ok(Some(dongle)) => {
                    self.dongle = Some(dongle);
                    self.everything = true;
                }
                Ok(None) => {
                    self.state.session.unplugged();
                    self.show();
                    return POLL;
                }
                Err(Gone) => return self.interrupted(),
            }
        }
        let known = self.state.session.connected();
        self.state.session.refresh(self.everything);
        self.everything = false;
        let wait = self.talk();
        // A headset that was just switched on may have other settings.
        if !known && self.state.session.connected() {
            self.state.session.refresh(true);
            return self.talk();
        }
        wait
    }

    /// Sends what is waiting, one after another, and takes in the answers.
    fn talk(&mut self) -> Duration {
        while let Some(step) = self.state.session.next() {
            if self.take(&step).is_err() {
                return self.interrupted();
            }
        }
        self.show();
        POLL
    }

    fn take(&mut self, step: &Step) -> Result<(), Gone> {
        let dongle = self.dongle.as_mut().ok_or(Gone)?;
        let report = match step {
            Step::Change(report) => return dongle.send(report),
            Step::Ask(report) => report,
        };
        // Answers to other programs may have piled up.
        while dongle.receive(Duration::ZERO)?.is_some() {}
        dongle.send(report)?;
        let end = Instant::now() + REPLY;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Some(frame) = dongle.receive(left)? else {
                // A frame can also be cut short by a signal.
                if !left.is_zero() && Instant::now() < end {
                    continue;
                }
                self.state.session.timed_out();
                return Ok(());
            };
            if self.state.session.receive(&frame) {
                if frame[0] == Query::Status as u8 {
                    self.measure();
                }
                return Ok(());
            }
        }
    }

    fn measure(&mut self) {
        let now = self.started.elapsed().as_millis() as u64;
        let link = self.charge.correct(self.state.session.link, now);
        self.state.session.link = link;
        if self.state.life.observe(link, now) {
            self.screen.save(&self.state.life);
        }
    }

    /// The dongle stopped working. After the computer wakes up it may come
    /// right back, so look again shortly before saying anything.
    fn interrupted(&mut self) -> Duration {
        self.dongle = None;
        if self.state.session.interrupted() {
            self.show();
            return POLL;
        }
        RECONNECT
    }

    fn show(&mut self) {
        if self.shown == Some(self.state) {
            return;
        }
        self.shown = Some(self.state);
        self.screen.update(&self.state);
        let now = self.state.session.link;
        let before = std::mem::replace(&mut self.last_link, now);
        if now == before {
            return;
        }
        let mut sound = None;
        for (notice, aloud) in self.alerts.changed(before, now).into_iter().flatten() {
            self.screen.popup(notice);
            if aloud {
                sound = Some(Sound::from(notice));
            }
        }
        if let Some(sound) = sound {
            self.screen.play(sound);
        }
    }
}

/// Puts a choice of language into use. `system` is the system's own tag.
pub fn use_language(choice: usize, system: &str) {
    lang::choose(match choice {
        0 => lang::find(system),
        other => other - 1,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;
    use crate::menu::{self, Item};
    use std::sync::mpsc::channel;

    #[derive(Default)]
    struct Paper {
        updates: Vec<State>,
        popups: Vec<Notice>,
        sounds: Vec<Sound>,
        looks: usize,
        opened: usize,
        told: u32,
    }

    impl Screen for Paper {
        fn update(&mut self, state: &State) {
            self.updates.push(*state);
        }
        fn popup(&mut self, notice: Notice) {
            self.popups.push(notice);
        }
        fn play(&mut self, sound: Sound) {
            self.sounds.push(sound);
        }
        fn save(&mut self, _: &Life) {}
        fn choose_language(&mut self, _: usize) {}
        fn start_at_login(&mut self, _: bool) {}
        fn check_daily(&mut self, _: bool) {}
        fn look_for_update(&mut self, _: Sender<Message>) {
            self.looks += 1;
        }
        fn open_update(&mut self) {
            self.opened += 1;
        }
        fn told(&mut self) -> Version {
            Version(self.told)
        }
        fn save_told(&mut self, version: Version) {
            self.told = version.0;
        }
    }

    fn start() -> (Fake, Core<Fake, Paper>) {
        let headset = Fake::new();
        let state = State {
            session: Session::new(),
            life: Life::new(),
            language: 0,
            startup: false,
            daily: true,
            update: Update::Unknown,
        };
        let news = channel().0;
        let mut core = Core::new(headset.clone(), Paper::default(), news, state);
        core.refresh();
        (headset, core)
    }

    fn value(core: &Core<Fake, Paper>, setting: Setting) -> Option<u8> {
        core.screen.updates.last().unwrap().session.value(setting)
    }

    #[test]
    fn reads_everything_at_the_start_and_stays_quiet() {
        let (_, core) = start();
        let read = Setting::ALL.map(|s| value(&core, s).unwrap());
        assert_eq!(read, [15, 0, 30, 10, 1, 0]);
        let link = core.screen.updates.last().unwrap().session.link;
        assert_eq!(menu::battery(link), Some(72));
        assert!(core.screen.popups.is_empty() && core.screen.sounds.is_empty());
    }

    #[test]
    fn draws_only_what_changed() {
        let (headset, mut core) = start();
        let drawn = core.screen.updates.len();
        core.refresh();
        assert_eq!(core.screen.updates.len(), drawn);
        headset.0.lock().unwrap().battery = 71;
        core.refresh();
        assert_eq!(core.screen.updates.len(), drawn + 1);
        assert!(core.screen.popups.is_empty());
    }

    #[test]
    fn changes_a_setting() {
        let (headset, mut core) = start();
        core.handle(Message::Change(Setting::Sidetone, 4));
        assert_eq!(headset.0.lock().unwrap().changes, [(0x39, 4)]);
        assert_eq!(value(&core, Setting::Sidetone), Some(4));
        assert_eq!(core.screen.sounds, [Sound::Option(Setting::Sidetone, 4)]);
        assert_eq!(core.screen.popups, [Notice::Sidetone]);
    }

    #[test]
    fn saves_once_after_the_last_change() {
        let (headset, core) = start();
        let (send, inbox) = channel();
        for value in [3, 4] {
            send.send(Message::Change(Setting::Sidetone, value))
                .unwrap();
        }
        let running = std::thread::spawn(move || {
            core.run(&inbox);
        });
        let changes = || headset.0.lock().unwrap().changes.clone();
        std::thread::sleep(Duration::from_millis(u64::from(SAVE_MS) / 2));
        assert_eq!(changes(), [(0x39, 3), (0x39, 4)]);
        std::thread::sleep(Duration::from_millis(u64::from(SAVE_MS)));
        assert_eq!(changes(), [(0x39, 3), (0x39, 4), (0x09, 0)]);
        // Quitting does not wait.
        send.send(Message::Change(Setting::Limiter, 1)).unwrap();
        send.send(Message::Quit).unwrap();
        running.join().unwrap();
        assert_eq!(changes()[3..], [(0x27, 1), (0x09, 0)]);
    }

    #[test]
    fn notices_charging_off_on_and_unplugging() {
        let (headset, mut core) = start();
        headset.0.lock().unwrap().battery = 74;
        core.refresh();
        assert_eq!(core.screen.popups, [Notice::Charging(74)]);
        headset.0.lock().unwrap().on = false;
        core.refresh();
        // Changed elsewhere while it was off.
        headset.0.lock().unwrap().values[1] = 7;
        headset.0.lock().unwrap().on = true;
        core.refresh();
        assert_eq!(value(&core, Setting::Sidetone), Some(7));
        assert_eq!(core.screen.popups[2], Notice::Connected(74));
        headset.0.lock().unwrap().plugged_in = false;
        assert_eq!(core.refresh(), RECONNECT);
        assert_eq!(core.refresh(), POLL);
        assert_eq!(core.screen.popups[3], Notice::Away(Link::NoDongle));
        let heard = [Sound::Charging, Sound::Disconnected, Sound::Connected];
        assert_eq!(core.screen.sounds[..3], heard);
        headset.0.lock().unwrap().plugged_in = true;
        core.refresh();
        assert_eq!(core.screen.popups[4], Notice::Connected(74));
    }

    #[test]
    fn looks_for_updates_when_asked_and_when_due() {
        let (_, mut core) = start();
        let next = Version(Version::CURRENT.0 + 1);
        core.check_daily();
        assert_eq!(core.screen.looks, 0, "too early");
        core.next_check = Instant::now();
        core.state.daily = false;
        core.check_daily();
        assert_eq!(core.screen.looks, 0, "switched off");
        core.state.daily = true;
        core.check_daily();
        core.check_daily();
        assert_eq!(core.screen.looks, 1);
        core.handle(Message::Checked(None));
        assert!(core.screen.popups.is_empty());

        core.handle(Message::Update);
        assert_eq!(core.state.update, Update::Checking);
        core.handle(Message::Checked(Some(Version::CURRENT)));
        assert_eq!(core.screen.popups, [Notice::UpToDate]);
        assert!(core.screen.sounds.is_empty());

        for _ in 0..2 {
            core.handle(Message::Checked(Some(next)));
        }
        assert_eq!(core.screen.popups[1..], [Notice::Update(next)]);
        assert_eq!(core.screen.sounds, [Sound::Update]);
        core.handle(Message::Update);
        assert_eq!((core.screen.looks, core.screen.opened), (2, 1));
    }

    #[test]
    fn a_silent_dongle_is_reported() {
        let (headset, mut core) = start();
        headset.0.lock().unwrap().silent = true;
        core.refresh();
        assert_eq!(core.screen.popups, [Notice::Away(Link::NoAnswer)]);
    }

    #[test]
    fn the_menu_offers_every_setting_in_every_language() {
        let (_, core) = start();
        let state = core.state;
        for language in 1..=lang::ALL.len() {
            use_language(language, "");
            let items = menu::items(&State { language, ..state });
            let choices = |item: &&Item| matches!(item, Item::Choice { .. });
            assert_eq!(items.iter().filter(choices).count(), 6);
            let picked = items.iter().all(|item| match item {
                Item::Choice { selected, .. } => selected.is_some(),
                _ => true,
            });
            assert!(picked);
        }
        use_language(0, "es-ES");
        let items = menu::items(&state);
        assert_eq!(items[0], Item::Line("Nova 5: 72% · Con batería".into()));
        use_language(0, "en");
    }
}
