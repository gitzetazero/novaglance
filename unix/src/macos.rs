//! The menu bar icon and popups on macOS.

use std::cell::{Cell, OnceCell, RefCell};
use std::sync::mpsc::{Sender, channel};

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSApplication, NSApplicationActivationPolicy,
    NSBackingStoreType, NSBitmapImageRep, NSBox, NSBoxType, NSCellImagePosition, NSColor,
    NSControlStateValueOff, NSControlStateValueOn, NSDeviceRGBColorSpace, NSFont, NSImage,
    NSImageView, NSMenu, NSMenuItem, NSPanel, NSScreen, NSStatusBar, NSStatusItem,
    NSStatusWindowLevel, NSTextField, NSTitlePosition, NSVariableStatusItemLength, NSView,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSLocale, NSObject, NSPoint, NSRect, NSSize, NSString};

use crate::alerts::Notice;
use crate::engine::{Core, Message, Screen, State, use_language};
use crate::life::Life;
use crate::menu::{self, Item, string};
use crate::session::Session;
use crate::sound::Sound;
use crate::update::{Update, Version};
use crate::{files, icon, play, updates, view};

/// Such as "es-ES".
fn system_language() -> String {
    let first = NSLocale::preferredLanguages().firstObject();
    first.map(|tag| tag.to_string()).unwrap_or_default()
}

thread_local! {
    /// Used on the main thread only, as macOS asks.
    static WINDOWS: OnceCell<Windows> = const { OnceCell::new() };
}

/// Does something on the main thread.
fn on_main(work: impl FnOnce(&Windows) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        WINDOWS.with(|windows| {
            if let Some(windows) = windows.get() {
                work(windows);
            }
        });
    });
}

pub fn run() {
    let main = MainThreadMarker::new().expect("starts on the main thread");
    let app = NSApplication::sharedApplication(main);
    // No icon in the Dock.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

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
    WINDOWS.with(|windows| {
        let _ = windows.set(Windows::new(main, sender.clone()));
    });
    // For taking pictures of the menu.
    #[cfg(feature = "fake")]
    later(5_000, |windows| {
        if let Some(button) = windows.status.button(windows.main) {
            // SAFETY: a plain click without a sender.
            unsafe { button.performClick(None) };
        }
    });
    std::thread::spawn(move || {
        #[cfg(feature = "fake")]
        let usb = crate::fake::Fake::new();
        #[cfg(not(feature = "fake"))]
        let usb = crate::usb::System::new();
        Core::new(usb, Mac, sender, state).run(&inbox);
        on_main(|windows| NSApplication::sharedApplication(windows.main).terminate(None));
    });
    app.run();
}

struct Mac;

impl Screen for Mac {
    fn update(&mut self, state: &State) {
        let state = *state;
        on_main(move |windows| windows.update(&state));
    }

    fn popup(&mut self, notice: Notice) {
        on_main(move |windows| windows.popup(notice));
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

struct Picks {
    sender: Sender<Message>,
    /// What each menu entry does; its tag is the position in here.
    messages: RefCell<Vec<Message>>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Picks]
    struct Picker;

    impl Picker {
        #[unsafe(method(pick:))]
        fn pick(&self, entry: &NSMenuItem) {
            let picks = self.ivars();
            if let Some(&message) = picks.messages.borrow().get(entry.tag() as usize) {
                // Fails only while the program is ending.
                let _ = picks.sender.send(message);
            }
        }
    }
);

impl Picker {
    fn new(main: MainThreadMarker, sender: Sender<Message>) -> Retained<Self> {
        let picker = Self::alloc(main).set_ivars(Picks {
            sender,
            messages: RefCell::default(),
        });
        // SAFETY: this is how NSObject is started.
        unsafe { msg_send![super(picker), init] }
    }
}

struct Windows {
    main: MainThreadMarker,
    status: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    picker: Retained<Picker>,
    popup: RefCell<Option<Retained<NSPanel>>>,
    /// Counts popups, so that an old one's end does not hide a newer one.
    popups: Cell<u32>,
}

const POPUP: NSSize = NSSize::new(330.0, 84.0);

impl Windows {
    fn new(main: MainThreadMarker, sender: Sender<Message>) -> Self {
        let bar = NSStatusBar::systemStatusBar();
        let status = bar.statusItemWithLength(NSVariableStatusItemLength);
        status.setVisible(false);
        let menu = new_menu(main);
        status.setMenu(Some(&menu));
        Windows {
            main,
            status,
            menu,
            picker: Picker::new(main, sender),
            popup: RefCell::default(),
            popups: Cell::new(0),
        }
    }

    fn update(&self, state: &State) {
        let battery = menu::battery(state.session.link);
        if let (Some(battery), Some(button)) = (battery, self.status.button(self.main)) {
            let image = image(&icon::plain(battery, 0, 36), 36, 18.0);
            // macOS then picks the colour that suits the menu bar.
            image.setTemplate(true);
            button.setImage(Some(&image));
            button.setImagePosition(NSCellImagePosition::ImageLeading);
            button.setTitle(&NSString::from_str(&format!("{battery}%")));
        }
        self.menu.removeAllItems();
        self.picker.ivars().messages.borrow_mut().clear();
        for item in menu::items(state) {
            self.menu.addItem(&self.entry(item));
        }
        self.status.setVisible(battery.is_some());
    }

    fn entry(&self, item: Item) -> Retained<NSMenuItem> {
        match item {
            Item::Separator => NSMenuItem::separatorItem(self.main),
            Item::Line(label) => self.line(&label, None),
            Item::Action(label, message) => self.line(&label, Some(message)),
            Item::Check { label, on, message } => {
                let entry = self.line(&label, Some(message));
                tick(&entry, on);
                entry
            }
            Item::Choice {
                label,
                options,
                selected,
            } => {
                let list = new_menu(self.main);
                for (index, (name, message)) in options.iter().enumerate() {
                    let entry = self.line(name, Some(*message));
                    tick(&entry, selected == Some(index));
                    list.addItem(&entry);
                }
                let entry = self.line(&label, None);
                entry.setEnabled(true);
                entry.setSubmenu(Some(&list));
                entry
            }
        }
    }

    /// A menu entry. Without a message it cannot be picked.
    fn line(&self, label: &str, message: Option<Message>) -> Retained<NSMenuItem> {
        // SAFETY: `pick:` exists on the target and takes a menu item. The
        // target lives as long as the program.
        unsafe {
            let entry = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.main),
                &NSString::from_str(label),
                message.map(|_| sel!(pick:)),
                &NSString::new(),
            );
            entry.setEnabled(message.is_some());
            if let Some(message) = message {
                let mut messages = self.picker.ivars().messages.borrow_mut();
                entry.setTag(messages.len() as isize);
                messages.push(message);
                let target: &AnyObject = &self.picker;
                entry.setTarget(Some(target));
            }
            entry
        }
    }

    /// Slides in at the top right, over fullscreen programs as well.
    fn popup(&self, notice: Notice) {
        let Some(screen) = NSScreen::mainScreen(self.main) else {
            return;
        };
        if let Some(old) = self.popup.take() {
            old.orderOut(None);
        }
        let area = screen.visibleFrame();
        let end = NSPoint::new(
            area.origin.x + area.size.width - POPUP.width - 16.0,
            area.origin.y + area.size.height - POPUP.height - 12.0,
        );
        let panel = self.draw_popup(notice);
        let moves = !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        if moves {
            panel.setFrameOrigin(NSPoint::new(end.x, end.y + 16.0));
            panel.setAlphaValue(0.0);
            panel.orderFrontRegardless();
            panel.animator().setAlphaValue(1.0);
            let frame = NSRect::new(end, POPUP);
            panel.animator().setFrame_display(frame, true);
        } else {
            panel.setFrameOrigin(end);
            panel.orderFrontRegardless();
        }
        self.popup.replace(Some(panel));

        let number = self.popups.get().wrapping_add(1);
        self.popups.set(number);
        later(5_000, move |windows| {
            if windows.popups.get() != number {
                return;
            }
            if moves && let Some(panel) = &*windows.popup.borrow() {
                panel.animator().setAlphaValue(0.0);
            }
            later(400, move |windows| {
                if windows.popups.get() == number
                    && let Some(panel) = windows.popup.take()
                {
                    panel.orderOut(None);
                }
            });
        });
    }

    fn draw_popup(&self, notice: Notice) -> Retained<NSPanel> {
        let main = self.main;
        let whole = NSRect::new(NSPoint::ZERO, POPUP);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(main),
            whole,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: we keep the panel ourselves and never close it.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setIgnoresMouseEvents(true);
        panel.setHidesOnDeactivate(false);

        let content = NSView::initWithFrame(NSView::alloc(main), whole);
        let card = NSBox::initWithFrame(NSBox::alloc(main), whole);
        card.setBoxType(NSBoxType::Custom);
        card.setTitlePosition(NSTitlePosition::NoTitle);
        card.setBorderWidth(0.0);
        card.setCornerRadius(16.0);
        card.setFillColor(&color(0x00504C));
        content.addSubview(&card);

        let battery = match notice {
            Notice::Connected(n) | Notice::Low(n) | Notice::Charging(n) => n,
            Notice::Unplugged(n) | Notice::Enough(n) => n,
            Notice::Full => 100,
            Notice::Away(_) | Notice::Sidetone => 0,
            Notice::Update(_) | Notice::UpToDate | Notice::NotChecked => 0,
        };
        let picture = image(&icon::plain(battery, 0x9CF1EA, 88), 88, 44.0);
        let place = NSRect::new(NSPoint::new(18.0, 20.0), NSSize::new(44.0, 44.0));
        let view = NSImageView::initWithFrame(NSImageView::alloc(main), place);
        view.setImage(Some(&picture));
        content.addSubview(&view);

        let (headline, detail) = view::notice(notice);
        let headline = NSTextField::labelWithString(&NSString::from_str(&string(&headline)), main);
        headline.setFont(Some(&NSFont::boldSystemFontOfSize(14.0)));
        headline.setTextColor(Some(&color(0x9CF1EA)));
        let left = 78.0;
        let width = POPUP.width - left - 14.0;
        headline.setFrame(NSRect::new(
            NSPoint::new(left, 48.0),
            NSSize::new(width, 20.0),
        ));
        content.addSubview(&headline);

        let detail = NSString::from_str(&string(&detail));
        let detail = NSTextField::wrappingLabelWithString(&detail, main);
        detail.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        detail.setTextColor(Some(&NSColor::whiteColor()));
        detail.setFrame(NSRect::new(
            NSPoint::new(left, 12.0),
            NSSize::new(width, 34.0),
        ));
        content.addSubview(&detail);
        panel.setContentView(Some(&content));
        panel
    }
}

fn new_menu(main: MainThreadMarker) -> Retained<NSMenu> {
    let menu = NSMenu::new(main);
    // We say ourselves which entries can be picked.
    menu.setAutoenablesItems(false);
    menu
}

fn tick(entry: &NSMenuItem, on: bool) {
    entry.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}

fn later(milliseconds: i64, work: impl FnOnce(&Windows) + Send + 'static) {
    let when = DispatchTime::NOW.time(milliseconds * 1_000_000);
    let _ = DispatchQueue::main().after(when, move || on_main(work));
}

fn color(rgb: u32) -> Retained<NSColor> {
    let [_, r, g, b] = rgb.to_be_bytes().map(|part| f64::from(part) / 255.0);
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

/// Makes a square picture. `side` is in pixels, `size` in points.
fn image(pixels: &[[u8; 4]], side: usize, size: f64) -> Retained<NSImage> {
    let size = NSSize::new(size, size);
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    let wide = side as isize;
    // SAFETY: without planes macOS makes room for `side` rows of `side`
    // pixels with 4 bytes each, which is what `pixels` holds.
    unsafe {
        let bitmap = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            wide,
            wide,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            wide * 4,
            32,
        );
        if let Some(bitmap) = bitmap {
            let target: *mut [u8; 4] = bitmap.bitmapData().cast();
            assert_eq!(pixels.len(), side * side);
            for (index, &[r, g, b, a]) in pixels.iter().enumerate() {
                // macOS wants colours multiplied by their opacity.
                let part = |color: u8| (u16::from(color) * u16::from(a) / 255) as u8;
                target.add(index).write([part(r), part(g), part(b), a]);
            }
            bitmap.setSize(size);
            image.addRepresentation(&bitmap);
        }
    }
    image
}
