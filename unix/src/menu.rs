//! What the tray menu says. Each system draws it with its own menus.

use crate::engine::{Message, State};
use crate::lang::{self, words};
use crate::protocol::{Radio, Setting};
use crate::session::Link;
use crate::update::Update;
use crate::view::{self, Text};

#[derive(Clone, PartialEq, Debug)]
pub enum Item {
    /// Text that cannot be picked.
    Line(String),
    Separator,
    Choice {
        label: String,
        options: Vec<(String, Message)>,
        selected: Option<usize>,
    },
    Check {
        label: String,
        on: bool,
        message: Message,
    },
    Action(String, Message),
}

pub fn string(text: &Text) -> String {
    String::from_utf16_lossy(text.units())
}

pub fn battery(link: Link) -> Option<u8> {
    match link {
        Link::Dongle(Radio::Connected { battery, .. }) => Some(battery),
        _ => None,
    }
}

pub fn items(state: &State) -> Vec<Item> {
    let w = words();
    let (life, basis) = state.life.describe();
    let mut items = vec![
        Item::Line(string(&view::tooltip(state.session.link))),
        Item::Separator,
    ];
    items.extend(Setting::ALL.map(|s| setting(s, state.session.value(s))));
    items.extend([
        Item::Separator,
        Item::Line(format!("{}: {}", w.life, string(&life))),
        Item::Line(string(&basis)),
        Item::Separator,
        Item::Choice {
            label: w.language.into(),
            options: std::iter::once(w.like_system)
                .chain(lang::ALL.iter().map(|language| language.name))
                .enumerate()
                .map(|(choice, name)| (name.into(), Message::Language(choice)))
                .collect(),
            selected: Some(state.language),
        },
        Item::Check {
            label: w.at_login.into(),
            on: state.startup,
            message: Message::Startup(!state.startup),
        },
        Item::Check {
            label: w.daily.into(),
            on: state.daily,
            message: Message::Daily(!state.daily),
        },
        match state.update {
            Update::Newer(version) => {
                let label = format!("{}: {}", w.update, string(&view::version(version)));
                Item::Action(label, Message::Update)
            }
            Update::Checking => Item::Line(w.checking.into()),
            _ => Item::Action(w.check.into(), Message::Update),
        },
        Item::Action(w.refresh.into(), Message::Refresh),
        Item::Action(w.quit.into(), Message::Quit),
    ]);
    items
}

fn setting(setting: Setting, value: Option<u8>) -> Item {
    let label = view::label(setting);
    let Some(value) = value else {
        return Item::Line(format!("{label}: {}", words().unknown));
    };
    if setting == Setting::Limiter {
        return Item::Check {
            label: label.into(),
            on: value == 1,
            message: Message::Change(setting, 1 - value),
        };
    }
    let name = |value| string(&view::value(setting, value));
    let option = |&value: &u8| {
        let name = match view::hint(setting, value) {
            Some(hint) => format!("{} – {hint}", name(value)),
            None => name(value),
        };
        (name, Message::Change(setting, value))
    };
    Item::Choice {
        label: format!("{label}: {}", name(value)),
        options: setting.values().iter().map(option).collect(),
        // Another program can set a value that is not in the list.
        selected: setting.values().iter().position(|&v| v == value),
    }
}
