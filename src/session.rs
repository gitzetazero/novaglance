//! What we know about the headset, and what to send it next.

use crate::protocol::{Query, Radio, Report, SAVE, Setting, status};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Link {
    /// Just started; nothing has been asked yet.
    Starting,
    NoDongle,
    /// The dongle is there but stays silent or talks nonsense.
    NoAnswer,
    Dongle(Radio),
}

/// Something to send.
pub enum Step {
    /// Wait for the answer before the next step.
    Ask(Report),
    /// The headset does not answer these.
    Change(Report),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Session {
    pub link: Link,
    values: [Option<u8>; Setting::COUNT],
    /// One bit per setting that still has to be sent.
    changed: u8,
    /// Whether the headset was sent a change that it still has to keep.
    unsaved: bool,
    /// One bit per entry of `Query::ALL`.
    queued: u8,
    waiting: Option<Query>,
    /// Failures in a row.
    missed: u8,
}

const EVERYTHING: u8 = (1 << Query::ALL.len()) - 1;
const STATUS: u8 = 1;
/// One lost answer is no reason to report a disconnected headset.
const TRIES: u8 = 3;
/// How long to wait after the last change before having the headset keep it.
/// Dragging a slider then writes to its memory only once. A new wireless mode
/// restarts the headset after about 4 seconds, so it must be shorter.
pub const SAVE_MS: u32 = 2_000;

impl Session {
    pub const fn new() -> Self {
        Self::with(Link::Starting)
    }

    const fn with(link: Link) -> Self {
        Session {
            link,
            values: [None; Setting::COUNT],
            changed: 0,
            unsaved: false,
            queued: 0,
            waiting: None,
            missed: 0,
        }
    }

    /// Nothing left to send or to wait for.
    pub fn idle(&self) -> bool {
        self.changed == 0 && self.queued == 0 && self.waiting.is_none()
    }

    pub fn connected(&self) -> bool {
        matches!(self.link, Link::Dongle(Radio::Connected { .. }))
    }

    pub fn value(&self, setting: Setting) -> Option<u8> {
        self.values[setting as usize]
    }

    /// Asks for a fresh reading: just the status, or the settings as well.
    pub fn refresh(&mut self, settings: bool) {
        self.queued |= if settings { EVERYTHING } else { STATUS };
    }

    /// Changes a setting. It shows at once and is then read back, so a
    /// refused change does not stay on screen. Values not on offer are ignored.
    pub fn change(&mut self, setting: Setting, value: u8) {
        if !setting.values().contains(&value) {
            return;
        }
        let current = &mut self.values[setting as usize];
        if current.is_some_and(|current| current != value) {
            *current = Some(value);
            self.changed |= 1 << setting as u8;
        }
    }

    /// What to send now, if anything.
    pub fn next(&mut self) -> Option<Step> {
        if self.waiting.is_some() {
            return None;
        }
        for setting in Setting::ALL {
            let bit = 1 << setting as u8;
            if self.changed & bit != 0 {
                self.changed &= !bit;
                self.unsaved = true;
                let read_back = setting.source().0;
                let index = Query::ALL.iter().position(|&q| q == read_back)?;
                self.queued |= 1 << index;
                return Some(Step::Change(setting.report(self.value(setting)?)));
            }
        }
        if self.queued == 0 {
            return None;
        }
        let index = self.queued.trailing_zeros();
        self.queued &= !(1 << index);
        let query = Query::ALL[index as usize];
        self.waiting = Some(query);
        Some(Step::Ask(query.report()))
    }

    /// Whether `save` has something to do.
    pub fn unsaved(&self) -> bool {
        self.unsaved
    }

    /// What to send once the changes have ended. It gets no answer.
    pub fn save(&mut self) -> Option<Report> {
        core::mem::take(&mut self.unsaved).then_some(SAVE)
    }

    /// Takes a frame from the dongle. Returns false for a frame that is not
    /// the awaited answer, such as a reply to another program.
    pub fn receive(&mut self, frame: &[u8]) -> bool {
        match self.waiting {
            Some(query) if frame.first() == Some(&(query as u8)) => {
                self.settle(query, frame);
                true
            }
            _ => false,
        }
    }

    /// The awaited answer never came.
    pub fn timed_out(&mut self) {
        if let Some(query) = self.waiting {
            self.settle(query, &[]);
        }
    }

    pub fn unplugged(&mut self) {
        *self = Self::with(Link::NoDongle);
    }

    /// The connection to the dongle broke. It may come right back, as it does
    /// when the PC wakes up. Returns true once that has happened too often.
    pub fn interrupted(&mut self) -> bool {
        self.waiting = None;
        self.queued = 0;
        self.changed = 0;
        self.failed()
    }

    fn failed(&mut self) -> bool {
        self.missed += 1;
        let enough = self.missed >= TRIES;
        if enough {
            *self = Self::with(Link::NoAnswer);
        }
        enough
    }

    fn settle(&mut self, query: Query, frame: &[u8]) {
        self.waiting = None;
        if query == Query::Status {
            match status(frame) {
                Some(radio @ Radio::Connected { .. }) => {
                    self.link = Link::Dongle(radio);
                    self.missed = 0;
                }
                Some(radio) => *self = Self::with(Link::Dongle(radio)),
                None => {
                    if !self.failed() {
                        self.queued |= STATUS;
                    }
                }
            }
            return;
        }
        for setting in Setting::ALL {
            // An answer from before a change must not undo it on screen.
            let changing = self.changed & (1 << setting as u8) != 0;
            if setting.source().0 == query && !changing {
                self.values[setting as usize] = setting.read(frame);
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::protocol::{Power, samples::reply};

    /// Plays the headset until nothing is left; returns the commands sent.
    fn run(s: &mut Session, answer: impl Fn(Query) -> Option<Vec<u8>>) -> Vec<(u8, u8)> {
        let mut sent = vec![];
        while let Some(step) = s.next() {
            match step {
                Step::Change(report) => sent.push((report[1], report[2])),
                Step::Ask(report) => {
                    sent.push((report[1], 0));
                    let query = Query::ALL.into_iter().find(|&q| q as u8 == report[1]);
                    match answer(query.unwrap()) {
                        Some(frame) => assert!(s.receive(&frame)),
                        None => s.timed_out(),
                    }
                }
            }
        }
        sent
    }

    fn full() -> Session {
        let mut s = Session::new();
        s.refresh(true);
        run(&mut s, |q| Some(reply(q)));
        s
    }

    /// A connected headset with every setting known.
    pub fn connected() -> Session {
        full()
    }

    #[test]
    fn a_full_refresh_fills_everything_in() {
        let s = full();
        let radio = Radio::Connected {
            battery: 25,
            power: Power::Battery,
        };
        assert_eq!(s.link, Link::Dongle(radio));
        assert!(Setting::ALL.iter().all(|&x| s.value(x).is_some()));
        assert!(s.idle());
    }

    #[test]
    fn a_closed_panel_asks_only_for_the_status() {
        let mut s = Session::new();
        s.refresh(false);
        assert_eq!(run(&mut s, |q| Some(reply(q))), [(0xB0, 0)]);
    }

    #[test]
    fn one_question_at_a_time() {
        let mut s = Session::new();
        s.refresh(true);
        assert!(s.next().is_some());
        assert!(s.next().is_none());
    }

    #[test]
    fn replies_to_other_programs_are_skipped() {
        let mut s = Session::new();
        assert!(!s.receive(&reply(Query::Status)));
        s.refresh(false);
        s.next();
        assert!(!s.receive(&reply(Query::Audio)));
        assert!(!s.receive(&[]));
        assert!(s.receive(&reply(Query::Status)));
        assert!(s.connected());
    }

    #[test]
    fn a_change_is_sent_then_read_back() {
        let mut s = full();
        s.change(Setting::Sidetone, 4);
        assert_eq!(s.value(Setting::Sidetone), Some(4));
        let sent = run(&mut s, |q| {
            let mut frame = reply(q);
            frame[62] = 4;
            Some(frame)
        });
        assert_eq!(sent, [(0x39, 4), (0x20, 0)]);
        assert_eq!(s.value(Setting::Sidetone), Some(4));
    }

    #[test]
    fn changes_are_kept_once_they_end() {
        let mut s = full();
        assert_eq!(s.save(), None);
        for value in [1, 2, 3] {
            s.change(Setting::Sidetone, value);
            run(&mut s, |q| Some(reply(q)));
        }
        assert!(s.unsaved());
        assert_eq!(s.save(), Some(SAVE));
        assert_eq!(s.save(), None);
    }

    #[test]
    fn loud_sidetone_is_never_sent() {
        let mut s = full();
        for value in 6..=255 {
            s.change(Setting::Sidetone, value);
            assert!(s.idle());
        }
    }

    #[test]
    fn a_headset_that_went_away_has_nothing_to_keep() {
        let mut s = full();
        s.change(Setting::Sidetone, 4);
        run(&mut s, |q| Some(reply(q)));
        s.unplugged();
        assert_eq!(s.save(), None);
    }

    #[test]
    fn a_refused_change_goes_back_to_the_real_value() {
        let mut s = full();
        s.change(Setting::Limiter, 1);
        run(&mut s, |q| Some(reply(q)));
        assert_eq!(s.value(Setting::Limiter), Some(0));
    }

    #[test]
    fn dragging_during_a_refresh_sends_only_the_last_value() {
        let mut s = full();
        s.refresh(true);
        s.next();
        s.receive(&reply(Query::Status));
        s.next();
        s.change(Setting::Microphone, 9);
        s.change(Setting::Microphone, 7);
        s.receive(&reply(Query::Audio));
        assert_eq!(s.value(Setting::Microphone), Some(7));
        let sent = run(&mut s, |q| Some(reply(q)));
        assert_eq!(
            sent.iter().filter(|c| c.0 == 0x37).collect::<Vec<_>>(),
            [&(0x37, 7)]
        );
    }

    #[test]
    fn unknown_and_unchanged_settings_are_never_sent() {
        let mut s = Session::new();
        s.change(Setting::Microphone, 3);
        assert!(s.idle());
        let mut s = full();
        s.change(Setting::Microphone, 15);
        assert!(s.idle());
    }

    #[test]
    fn a_headset_that_goes_away_leaves_no_old_values() {
        let mut s = full();
        s.change(Setting::Sidetone, 4);
        s.refresh(true);
        run(&mut s, |q| {
            let mut frame = reply(q);
            if q == Query::Status {
                frame[1] = 2;
            }
            Some(frame)
        });
        assert_eq!(s, Session::with(Link::Dongle(Radio::HeadsetOff)));

        let mut s = full();
        s.unplugged();
        assert_eq!(s, Session::with(Link::NoDongle));
    }

    #[test]
    fn silence_and_nonsense_are_reported() {
        let mut s = full();
        s.refresh(false);
        run(&mut s, |_| None);
        assert_eq!(s.link, Link::NoAnswer);

        let mut s = full();
        s.refresh(false);
        run(&mut s, |_| Some(vec![0xB0, 3, 0, 200, 3]));
        assert_eq!(s.link, Link::NoAnswer);
    }

    #[test]
    fn one_lost_answer_is_not_a_disconnect() {
        let mut s = full();
        s.refresh(false);
        let tries = std::cell::Cell::new(0);
        let sent = run(&mut s, |q| {
            tries.set(tries.get() + 1);
            (tries.get() > 2).then(|| reply(q))
        });
        assert_eq!(sent.len(), 3);
        assert_eq!(s, full());
    }

    #[test]
    fn a_short_interruption_keeps_the_headset_connected() {
        let mut s = full();
        s.refresh(true);
        s.next();
        assert!(!s.interrupted());
        assert!(s.idle() && s.connected());
        assert!(!s.interrupted());
        assert!(s.interrupted());
        assert_eq!(s.link, Link::NoAnswer);
    }

    #[test]
    fn one_missing_answer_does_not_hide_the_battery() {
        let mut s = Session::new();
        s.refresh(true);
        run(&mut s, |q| (q != Query::Extras).then(|| reply(q)));
        assert!(s.connected());
        assert_eq!(s.value(Setting::Microphone), Some(15));
        assert_eq!(s.value(Setting::AutoOff), None);
    }
}
