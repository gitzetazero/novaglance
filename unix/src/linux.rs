//! The tray icon and popups on Linux, through the desktop's own services.

use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, Submenu};
use zbus::{Connection, OwnedVariant, Variant, block_on};

use crate::alerts::Notice;
use crate::engine::{Core, Message, Screen, State, use_language};
use crate::life::Life;
use crate::menu::{self, Item, string};
use crate::session::Session;
use crate::sound::Sound;
use crate::update::{Update, Version};
use crate::{files, icon, play, updates, view};

/// Such as "es-ES", from "es_ES.UTF-8".
fn system_language() -> String {
    let set = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set);
    let locale = locale.unwrap_or_default();
    let tag = locale.split(['.', '@']).next().unwrap_or("");
    tag.replace('_', "-")
}

pub fn run() {
    let (sender, inbox) = channel();
    let language = files::load_language();
    use_language(language, &system_language());
    let state = State {
        session: Session::new(),
        life: files::load_life(),
        language,
        startup: files::starts_at_login(),
        daily: files::checks_daily(),
        update: Update::Unknown,
    };
    let bus = block_on(Connection::session())
        .inspect_err(|error| eprintln!("NovaGlance cannot reach the desktop: {error}"))
        .ok();
    let icon = Tray {
        state,
        light: false,
        sender: sender.clone(),
    };
    // At login the program may be faster than the panel.
    let tray = icon
        .assume_sni_available(true)
        .spawn()
        .inspect_err(|error| eprintln!("NovaGlance cannot show its icon: {error}"))
        .ok();
    let screen = Desktop {
        bus,
        tray,
        popup: 0,
    };
    #[cfg(feature = "fake")]
    let usb = crate::fake::Fake::new();
    #[cfg(not(feature = "fake"))]
    let usb = crate::usb::System::new();
    Core::new(usb, screen, sender, state).run(&inbox);
}

struct Desktop {
    bus: Option<Connection>,
    tray: Option<Handle<Tray>>,
    /// The last popup, which the next one replaces.
    popup: u32,
}

impl Desktop {
    /// Whether dark icons are needed. GNOME's bar is dark in either style.
    fn is_light(&self) -> bool {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let Some(bus) = self.bus.as_ref().filter(|_| desktop.contains("KDE")) else {
            return false;
        };
        let ask = bus.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Settings"),
            "ReadOne",
            &("org.freedesktop.appearance", "color-scheme"),
        );
        let answer = block_on(ask).ok();
        let value = answer.and_then(|answer| answer.body().deserialize::<OwnedVariant>().ok());
        // 1 is dark and 2 is light.
        value.and_then(|value| u32::try_from(value).ok()) == Some(2)
    }
}

impl Screen for Desktop {
    fn update(&mut self, state: &State) {
        let (state, light) = (*state, self.is_light());
        if let Some(tray) = &self.tray {
            tray.update(|tray| (tray.state, tray.light) = (state, light));
        }
    }

    fn popup(&mut self, notice: Notice) {
        let Some(bus) = &self.bus else {
            return;
        };
        let (headline, detail) = view::notice(notice);
        // Desktops show urgent ones over a fullscreen program.
        let urgency: u8 = if matches!(notice, Notice::Low(_)) {
            2
        } else {
            1
        };
        let hints = HashMap::from([
            ("urgency", Variant::from(urgency)),
            // We play our own sound.
            ("suppress-sound", Variant::from(true)),
            ("desktop-entry", Variant::from("novaglance")),
        ]);
        let body = (
            "NovaGlance",
            self.popup,
            "novaglance",
            string(&headline),
            string(&detail),
            Vec::<&str>::new(),
            hints,
            6_000i32,
        );
        let show = bus.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &body,
        );
        match block_on(show).and_then(|answer| answer.body().deserialize()) {
            Ok(id) => self.popup = id,
            Err(error) => eprintln!("NovaGlance cannot show a popup: {error}"),
        }
    }

    fn play(&mut self, sound: Sound) {
        play::play(sound);
    }

    fn save(&mut self, life: &Life) {
        files::save_life(life);
    }

    fn choose_language(&mut self, choice: usize) {
        use_language(choice, &system_language());
        files::save_language(choice);
    }

    fn start_at_login(&mut self, on: bool) {
        files::start_at_login(on);
    }

    fn check_daily(&mut self, on: bool) {
        files::check_daily(on);
    }

    fn look_for_update(&mut self, answer: Sender<Message>) {
        updates::look(answer);
    }

    fn open_update(&mut self) {
        updates::open_page();
    }

    fn told(&mut self) -> Version {
        files::told_version()
    }

    fn save_told(&mut self, version: Version) {
        files::save_told_version(version);
    }
}

struct Tray {
    state: State,
    light: bool,
    sender: Sender<Message>,
}

impl Tray {
    fn send(&mut self, message: Message) {
        // Fails only while the program is ending.
        let _ = self.sender.send(message);
    }
}

impl ksni::Tray for Tray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "novaglance".into()
    }

    fn title(&self) -> String {
        "NovaGlance".into()
    }

    /// Desktops hide a passive icon.
    fn status(&self) -> ksni::Status {
        match menu::battery(self.state.session.link) {
            Some(_) => ksni::Status::Active,
            None => ksni::Status::Passive,
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let draw = |scale| {
            let mut data = icon::numbered(self.state.session.link, self.light, scale);
            // Opacity goes first here.
            data.iter_mut().for_each(|pixel| pixel.rotate_right(1));
            let side = (icon::SIDE * scale) as i32;
            ksni::Icon {
                width: side,
                height: side,
                data: data.concat(),
            }
        };
        [1, 2].map(draw).into()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: string(&view::tooltip(self.state.session.link)),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        menu::items(&self.state).into_iter().map(entry).collect()
    }
}

/// A single underscore would mark a shortcut key.
fn plain(label: &str) -> String {
    label.replace('_', "__")
}

fn entry(item: Item) -> MenuItem<Tray> {
    match item {
        Item::Separator => MenuItem::Separator,
        Item::Line(label) => StandardItem {
            label: plain(&label),
            enabled: false,
            ..Default::default()
        }
        .into(),
        Item::Action(label, message) => StandardItem {
            label: plain(&label),
            activate: Box::new(move |tray: &mut Tray, _| tray.send(message)),
            ..Default::default()
        }
        .into(),
        Item::Check { label, on, message } => CheckmarkItem {
            label: plain(&label),
            checked: on,
            activate: Box::new(move |tray: &mut Tray, _| tray.send(message)),
            ..Default::default()
        }
        .into(),
        Item::Choice {
            label,
            options,
            selected,
        } => {
            let (names, messages): (Vec<_>, Vec<_>) = options.into_iter().unzip();
            let option = |name: String| RadioItem {
                label: plain(&name),
                ..Default::default()
            };
            let group = RadioGroup {
                selected: selected.unwrap_or(usize::MAX),
                select: Box::new(move |tray: &mut Tray, index, _| tray.send(messages[index])),
                options: names.into_iter().map(option).collect(),
            };
            Submenu {
                label: plain(&label),
                submenu: vec![group.into()],
                ..Default::default()
            }
            .into()
        }
    }
}
