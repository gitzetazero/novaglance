//! NovaGlance: Arctis Nova 5 battery and settings in the Windows tray.
//!
//! One thread, asleep until Windows or the headset has something to say.

// The standard library is left out to keep the program small; tests need it.
#![cfg_attr(not(test), no_std, no_main)]
#![cfg_attr(test, allow(dead_code))]
#![windows_subsystem = "windows"]

mod alerts;
mod anim;
mod canvas;
mod charge;
mod chime;
mod digits;
mod helper;
mod hid;
mod lang;
mod life;
mod logo;
mod paint;
mod popup;
mod protocol;
mod session;
mod sound;
mod startup;
mod tray;
mod update;
mod view;
mod window;

use core::cell::Cell;
use core::mem::zeroed;
use core::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_BINARY, REG_DWORD, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, INFINITE, SetProcessWorkingSetSize,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::Ime::ImmDisableIME;
use windows_sys::Win32::UI::Shell::{NIN_SELECT, NINF_KEY};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use alerts::{Alerts, Notice};
use charge::Charge;
use life::Life;
use protocol::{Query, Setting};
use session::{SAVE_MS, Session, Step};
use sound::Sound;
use update::{Update, Version};
use view::Text;
use window::{Panel, Target};

/// Everything the program remembers. Only the one thread touches it.
pub struct App {
    owner: Cell<HWND>,
    window: Cell<HWND>,
    /// Answers our questions (USB interface 3).
    commands: hid::Channel,
    /// May announce changes by itself (USB interface 5).
    events: hid::Channel,
    session: Cell<Session>,
    /// What the tray and window currently show.
    shown: Cell<Session>,
    charge: Cell<Charge>,
    alerts: Cell<Alerts>,
    life: Cell<Life>,
    panel: Cell<Panel>,
    /// When the panel last closed because something else was clicked.
    dismissed: Cell<u64>,
    popup: Cell<HWND>,
    /// The sound being played.
    popup_state: Cell<popup::State>,
    hover: Cell<Target>,
    /// The slider being dragged, and where it is.
    drag: Cell<Option<(Setting, usize)>>,
    /// The setting chosen with the Tab key.
    focus: Cell<Option<Setting>>,
    /// Whether the panel shows the options.
    options_open: Cell<bool>,
    /// 0 for the same as Windows, otherwise one more than in `lang::ALL`.
    language: Cell<usize>,
    /// The option chosen with the keyboard: the rows, then the languages.
    option_focus: Cell<Option<usize>>,
    /// Whether Windows starts the program. Read when the options open.
    startup: Cell<bool>,
    update: Cell<Update>,
    /// Whether the user is waiting for a check for updates.
    update_asked: Cell<bool>,
    /// Whether to check for updates every day, and when to do so next.
    daily: Cell<bool>,
    next_check: Cell<u64>,
    taskbar_created: Cell<u32>,
}

// SAFETY: the program never starts a second thread.
unsafe impl Sync for App {}

pub static APP: App = App {
    owner: Cell::new(null_mut()),
    window: Cell::new(null_mut()),
    commands: hid::Channel::new(),
    events: hid::Channel::new(),
    session: Cell::new(Session::new()),
    shown: Cell::new(Session::new()),
    charge: Cell::new(Charge::new()),
    alerts: Cell::new(Alerts::new()),
    life: Cell::new(Life::new()),
    panel: Cell::new(Panel::new()),
    dismissed: Cell::new(0),
    popup: Cell::new(null_mut()),
    popup_state: Cell::new(popup::State::new()),
    hover: Cell::new(Target::Nothing),
    drag: Cell::new(None),
    focus: Cell::new(None),
    options_open: Cell::new(false),
    language: Cell::new(0),
    option_focus: Cell::new(None),
    startup: Cell::new(false),
    update: Cell::new(Update::Unknown),
    update_asked: Cell::new(false),
    daily: Cell::new(true),
    next_check: Cell::new(0),
    taskbar_created: Cell::new(0),
};

const OWNER_CLASS: *const u16 = w!("NovaGlance.Tray");
/// Sent by a second copy before it exits.
const OPEN: u32 = WM_APP + 1;
/// Sent by the copy that checks for updates, with the newest version.
const CHECKED: u32 = WM_APP + 2;

const TIMER_POLL: usize = 1;
const TIMER_REPLY: usize = 2;
const TIMER_SETTLE: usize = 3;
const TIMER_SAVE: usize = 4;

/// One check takes about half a millisecond of processor time.
const POLL_MS: u32 = 10_000;
const REPLY_MS: u32 = 1_000;
/// Lets a burst of changes, or a dongle being plugged in, finish first.
const SETTLE_MS: u32 = 300;

const RECONNECT_MS: u32 = 2_000;
const SAME_CLICK_MS: u64 = 400;

const MENU_OPEN: usize = 1;
const MENU_REFRESH: usize = 2;
const MENU_QUIT: usize = 3;
const MENU_UPDATE: usize = 4;

#[cfg(not(test))]
use windows_sys::Win32::System::Threading::ExitProcess;

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    // SAFETY: ends the program; nothing runs after it.
    unsafe { ExitProcess(1) }
}

#[cfg(not(test))]
#[unsafe(no_mangle)]
extern "C" fn main(count: i32, arguments: *const *const core::ffi::c_char) -> i32 {
    // SAFETY: `count` zero-terminated texts are passed.
    let argument = |at: usize| unsafe { core::ffi::CStr::from_ptr(*arguments.add(at)) };
    if count == 3 && argument(1) == c"--sound" {
        let code = argument(2).to_str().ok().and_then(|code| code.parse().ok());
        chime::play_code(code.unwrap_or(u16::MAX));
    } else if count == 2 && argument(1) == c"--update" {
        helper::check();
    } else if count == 2 && argument(1) == c"--download" {
        helper::open_page();
    } else {
        run();
    }
    // SAFETY: ends the program; nothing runs after it.
    unsafe { ExitProcess(0) }
}

fn run() {
    // SAFETY: plain start-up calls with static strings and local structs.
    unsafe {
        CreateMutexW(null(), 0, w!("NovaGlance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let first = FindWindowW(OWNER_CLASS, null());
            // Lets the first copy bring its panel to the front.
            let mut process = 0;
            GetWindowThreadProcessId(first, &mut process);
            AllowSetForegroundWindow(process);
            PostMessageW(first, OPEN, 0, 0);
            return;
        }
        // Nothing here takes typed text, so Windows need not prepare for it.
        ImmDisableIME(u32::MAX);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let instance = GetModuleHandleW(null());
        let mut class: WNDCLASSW = zeroed();
        class.hInstance = instance;
        class.lpfnWndProc = Some(owner_procedure);
        class.lpszClassName = OWNER_CLASS;
        RegisterClassW(&class);
        class.lpfnWndProc = Some(window::procedure);
        class.lpszClassName = window::CLASS;
        class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&class);
        class.lpfnWndProc = Some(popup::procedure);
        class.lpszClassName = popup::CLASS;
        RegisterClassW(&class);

        // Never shown. A message-only window would miss Windows' broadcasts.
        let owner = CreateWindowExW(
            0,
            OWNER_CLASS,
            w!("NovaGlance"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        APP.owner.set(owner);
        APP.taskbar_created
            .set(RegisterWindowMessageW(w!("TaskbarCreated")));

        let mut filter: DEV_BROADCAST_DEVICEINTERFACE_W = zeroed();
        filter.dbcc_size = size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32;
        filter.dbcc_devicetype = DBT_DEVTYP_DEVICEINTERFACE;
        filter.dbcc_classguid = hid::HID_CLASS;
        RegisterDeviceNotificationW(
            owner,
            (&raw const filter).cast(),
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
    }
    load_battery_life();
    load_language();
    APP.daily.set(load_number(CHECK_DAILY).unwrap_or(1) != 0);
    APP.next_check.set(paint::now() + update::FIRST_MS);
    refresh();
    release_memory();
    wait_for_events();
}

fn wait_for_events() {
    loop {
        let mut handles: [HANDLE; 2] = [null_mut(); 2];
        let mut channels = [&APP.commands; 2];
        let mut count = 0;
        for channel in [&APP.commands, &APP.events] {
            if channel.is_open() {
                handles[count] = channel.event();
                channels[count] = channel;
                count += 1;
            }
        }
        // SAFETY: the first `count` handles are open events.
        let woken = unsafe {
            MsgWaitForMultipleObjectsEx(
                count as u32,
                handles.as_ptr(),
                INFINITE,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        let index = woken.wrapping_sub(WAIT_OBJECT_0) as usize;
        if index < count {
            frame_arrived(channels[index]);
        }
        // SAFETY: the usual message loop.
        unsafe {
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return;
                }
                DispatchMessageW(&msg);
            }
        }
    }
}

fn frame_arrived(channel: &'static hid::Channel) {
    let is_events = core::ptr::eq(channel, &APP.events);
    match channel.take() {
        None if is_events => {}
        None => interrupted(),
        Some(frame) if is_events => {
            // Our own questions may be echoed here; those are not news.
            if frame[0] != 0 && Query::ALL.iter().all(|&q| q as u8 != frame[0]) {
                set_timer(TIMER_SETTLE, SETTLE_MS);
            }
        }
        Some(frame) => {
            if with_session(|s| s.receive(&frame)) {
                if frame[0] == Query::Status as u8 {
                    let mut charge = APP.charge.get();
                    with_session(|s| s.link = charge.correct(s.link, paint::now()));
                    APP.charge.set(charge);
                    measure();
                }
                stop_timer(TIMER_REPLY);
                ask_next();
            }
        }
    }
}

fn with_session<T>(change: impl FnOnce(&mut Session) -> T) -> T {
    let mut session = APP.session.get();
    let result = change(&mut session);
    APP.session.set(session);
    result
}

/// Connects if needed and asks the headset for its current state.
pub fn refresh() {
    if !APP.commands.is_open() {
        if !APP.commands.open(b"mi_03", true) {
            unplugged();
            return;
        }
        set_timer(TIMER_POLL, POLL_MS);
    }
    if !APP.events.is_open() {
        APP.events.open(b"mi_05", false);
    }
    let window_open = !APP.window.get().is_null();
    with_session(|s| s.refresh(window_open));
    ask_next();
}

/// Changes a setting on the headset.
pub fn change(setting: Setting, value: u8) {
    let before = APP.session.get().value(setting);
    with_session(|s| s.change(setting, value));
    if before.is_some_and(|before| before != value) {
        Sound::Option(setting, setting.position(value) as u8).play();
    }
    if let Some(notice) = Notice::about(setting, before, value) {
        popup::show(notice);
    }
    let window = APP.window.get();
    if !window.is_null() {
        window::sync(window);
    }
    ask_next();
    if APP.session.get().unsaved() || !APP.session.get().idle() {
        set_timer(TIMER_SAVE, SAVE_MS);
    }
}

/// Has the headset keep what was changed.
fn save_settings() {
    stop_timer(TIMER_SAVE);
    if let Some(report) = with_session(Session::save)
        && !APP.commands.send(&report)
    {
        interrupted();
    }
}

fn ask_next() {
    while let Some(step) = with_session(Session::next) {
        let (Step::Ask(report) | Step::Change(report)) = &step;
        if !APP.commands.send(report) {
            interrupted();
            return;
        }
        if let Step::Ask(_) = step {
            set_timer(TIMER_REPLY, REPLY_MS);
        }
    }
    if APP.session.get().idle() {
        show();
    }
}

/// The dongle stopped working. After waking up, Windows restarts it, so look
/// again shortly before calling it unplugged.
fn interrupted() {
    APP.commands.close();
    APP.events.close();
    stop_timer(TIMER_REPLY);
    set_timer(TIMER_SETTLE, RECONNECT_MS);
    if with_session(Session::interrupted) {
        show();
    }
}

fn unplugged() {
    APP.commands.close();
    APP.events.close();
    // Windows says when a dongle is plugged in, so there is nothing to poll.
    stop_timer(TIMER_POLL);
    stop_timer(TIMER_REPLY);
    with_session(Session::unplugged);
    show();
}

/// Updates the tray and window, but only where something changed.
fn show() {
    let session = APP.session.get();
    let before = APP.shown.replace(session);
    let owner = APP.owner.get();
    if session.link != before.link {
        tray::update(owner, session.link);
        let mut sound = None;
        let mut alerts = APP.alerts.get();
        for (notice, aloud) in alerts
            .changed(before.link, session.link)
            .into_iter()
            .flatten()
        {
            popup::show(notice);
            // Heard even where a game in exclusive fullscreen hides the popup.
            if aloud {
                sound = Some(Sound::from(notice));
            }
        }
        APP.alerts.set(alerts);
        if let Some(sound) = sound {
            sound.play();
        }
    }
    let window = APP.window.get();
    if session != before && !window.is_null() {
        window::update(window);
    }
}

const REGISTRY: *const u16 = w!("Software\\NovaGlance");
const BATTERY_LIFE: *const u16 = w!("BatteryLife");

/// Feeds the battery life measurement, and keeps it across restarts.
fn measure() {
    let mut life = APP.life.get();
    let worth_saving = life.observe(APP.session.get().link, paint::now());
    APP.life.set(life);
    if worth_saving {
        let saved = life.save();
        // SAFETY: `saved` has the length passed along.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                REGISTRY,
                BATTERY_LIFE,
                REG_BINARY,
                saved.as_ptr().cast(),
                saved.len() as u32,
            );
        }
    }
}

fn load_battery_life() {
    let mut saved = [0; life::SAVED_LEN];
    let mut size = saved.len() as u32;
    // SAFETY: Windows writes at most `size` bytes into `saved`.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            REGISTRY,
            BATTERY_LIFE,
            RRF_RT_REG_BINARY,
            null_mut(),
            saved.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result == 0 && size as usize == saved.len() {
        APP.life.set(Life::load(&saved));
    }
}

const CHECK_DAILY: *const u16 = w!("CheckForUpdates");
/// The last new version there was a popup about.
const TOLD: *const u16 = w!("ToldVersion");

fn load_number(name: *const u16) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4);
    // SAFETY: Windows writes at most `size` bytes into `value`.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            REGISTRY,
            name,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (result == 0).then_some(value)
}

fn save_number(name: *const u16, value: u32) {
    // SAFETY: `value` has the 4 bytes passed along.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            REGISTRY,
            name,
            REG_DWORD,
            (&raw const value).cast(),
            4,
        );
    }
}

pub fn change_daily(on: bool) {
    APP.daily.set(on);
    save_number(CHECK_DAILY, on as u32);
    Sound::Daily(on).play();
}

/// Opens the page of a new version if there is one, or else looks for one.
pub fn update_picked() {
    if let Update::Newer(_) = APP.update.get() {
        helper::start(Text::new("NovaGlance --download"));
        return;
    }
    APP.update_asked.set(true);
    APP.update.set(Update::Checking);
    check_for_update();
    show_update();
}

fn check_for_update() {
    APP.next_check.set(paint::now() + update::RETRY_MS);
    if !helper::start(Text::new("NovaGlance --update")) {
        update_checked(None);
    }
}

/// Called together with the check of the headset, so that it needs no
/// waking up of its own.
fn check_daily() {
    if APP.daily.get() && paint::now() >= APP.next_check.get() {
        check_for_update();
    }
}

fn update_checked(answer: Option<Version>) {
    let asked = APP.update_asked.replace(false);
    let told = Version(load_number(TOLD).unwrap_or(0));
    let (now, notice) = APP.update.get().answered(answer, asked, told);
    APP.update.set(now);
    if answer.is_some() {
        APP.next_check.set(paint::now() + update::DAY_MS);
    }
    if let Update::Newer(version) = now {
        save_number(TOLD, version.0);
    }
    show_update();
    // The options already show the answer.
    let on_screen = window::is_open() && APP.options_open.get();
    if let Some(notice) = notice.filter(|_| !on_screen) {
        popup::show(notice);
    }
    if let Some(Notice::Update(_)) = notice {
        Sound::Update.play();
    }
}

fn show_update() {
    let window = APP.window.get();
    if !window.is_null() {
        window::sync(window);
    }
}

const LANGUAGE: *const u16 = w!("Language");

fn use_language(choice: usize) {
    APP.language.set(choice);
    lang::choose(match choice {
        0 => lang::of_windows(),
        other => other - 1,
    });
}

/// The setup wizard stores the choice in the same place.
fn load_language() {
    let mut saved = [0u16; 16];
    let mut size = size_of_val(&saved) as u32;
    // SAFETY: Windows writes at most `size` bytes into `saved`.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            REGISTRY,
            LANGUAGE,
            RRF_RT_REG_SZ,
            null_mut(),
            saved.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let len = saved.iter().position(|&u| u == 0).unwrap_or(saved.len());
    let is_saved = |l: &lang::Language| l.tag.encode_utf16().eq(saved[..len].iter().copied());
    let known = lang::ALL.iter().position(is_saved);
    use_language(match known {
        Some(index) if result == 0 => index + 1,
        _ => 0,
    });
}

/// Switches everything that is on screen to another language.
pub fn change_language(choice: usize) {
    if choice != APP.language.get() {
        Sound::Language.play();
    }
    use_language(choice);
    let tag = match choice {
        0 => Text::new(""),
        other => Text::new(lang::ALL[other - 1].tag),
    };
    // SAFETY: `tag` is zero-terminated, and the length includes that zero.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            REGISTRY,
            LANGUAGE,
            REG_SZ,
            tag.units().as_ptr().cast(),
            (tag.units().len() as u32 + 1) * 2,
        );
    }
    tray::update(APP.owner.get(), APP.session.get().link);
    let window = APP.window.get();
    if !window.is_null() {
        window::update(window);
    }
}

/// Lets Windows start this program, or no longer.
pub fn change_startup(on: bool) {
    if on {
        let mut path = [0u16; 1024];
        path[0] = b'"' as u16;
        // SAFETY: two units are kept free for the closing quote and the zero.
        let len = unsafe {
            GetModuleFileNameW(null_mut(), path[1..].as_mut_ptr(), path.len() as u32 - 3)
        } as usize;
        path[len + 1] = b'"' as u16;
        startup::switch_on(&path[..len + 3]);
    } else {
        startup::switch_off();
    }
    APP.startup.set(startup::is_on());
    Sound::Startup(on).play();
}

/// Hands memory that is no longer needed back to Windows.
pub fn release_memory() {
    // SAFETY: these values are the documented way to ask for this.
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn set_timer(id: usize, ms: u32) {
    // Lets Windows combine our slow wake-ups with others.
    let tolerance = if ms >= POLL_MS { ms / 6 } else { 0 };
    // SAFETY: the owner window lives as long as the program.
    unsafe {
        SetCoalescableTimer(APP.owner.get(), id, ms, None, tolerance);
    }
}

fn stop_timer(id: usize) {
    // SAFETY: as above.
    unsafe {
        KillTimer(APP.owner.get(), id);
    }
}

/// Clicking the icon first takes the focus from an open panel, which closes
/// it. That same click must not open it again.
fn icon_clicked() {
    // SAFETY: no pointers involved.
    let now = unsafe { GetTickCount64() };
    if window::is_open() {
        window::close();
    } else if now - APP.dismissed.get() > SAME_CLICK_MS {
        open_window();
    }
}

fn open_window() {
    window::open();
    refresh();
}

pub fn quit() {
    // SAFETY: the owner window lives as long as the program.
    unsafe {
        DestroyWindow(APP.owner.get());
    }
}

fn show_menu() {
    // SAFETY: the menu is destroyed after use.
    unsafe {
        let owner = APP.owner.get();
        let menu = CreatePopupMenu();
        let add = |id: usize, text: &str| {
            AppendMenuW(menu, MF_STRING, id, Text::new(text).units().as_ptr());
        };
        let words = lang::words();
        add(MENU_OPEN, words.open);
        add(MENU_REFRESH, words.refresh);
        let newer = matches!(APP.update.get(), Update::Newer(_));
        add(MENU_UPDATE, if newer { words.update } else { words.check });
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(MENU_QUIT, words.quit);
        SetMenuDefaultItem(menu, MENU_OPEN as u32, 0);
        let mut at: POINT = zeroed();
        GetCursorPos(&mut at);
        // Without this the menu would not close when clicking elsewhere.
        SetForegroundWindow(owner);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD
                | TPM_NONOTIFY
                | TPM_RIGHTBUTTON
                | if lang::now().rtl { TPM_LAYOUTRTL } else { 0 },
            at.x,
            at.y,
            0,
            owner,
            null(),
        );
        DestroyMenu(menu);
        match chosen as usize {
            MENU_OPEN => open_window(),
            MENU_REFRESH => refresh(),
            MENU_UPDATE => update_picked(),
            MENU_QUIT => quit(),
            _ => {}
        }
    }
}

unsafe extern "system" fn owner_procedure(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        tray::MESSAGE => match (l & 0xFFFF) as u32 {
            NIN_SELECT => icon_clicked(),
            KEY_SELECT => open_window(),
            WM_CONTEXTMENU => show_menu(),
            _ => {}
        },
        OPEN => open_window(),
        CHECKED => update_checked((w != 0).then_some(Version(w as u32))),
        WM_TIMER => match w {
            TIMER_POLL => {
                refresh();
                check_daily();
            }
            TIMER_SETTLE => {
                stop_timer(TIMER_SETTLE);
                refresh();
            }
            TIMER_REPLY => {
                stop_timer(TIMER_REPLY);
                with_session(Session::timed_out);
                ask_next();
            }
            TIMER_SAVE => save_settings(),
            _ => {}
        },
        WM_DEVICECHANGE => {
            if w as u32 == DBT_DEVICEARRIVAL && !APP.commands.is_open() {
                set_timer(TIMER_SETTLE, SETTLE_MS);
            }
            return 1;
        }
        WM_POWERBROADCAST => {
            if w as u32 == PBT_APMRESUMEAUTOMATIC {
                set_timer(TIMER_SETTLE, SETTLE_MS);
            }
            return 1;
        }
        WM_DESTROY => {
            save_settings();
            window::destroy();
            popup::close();
            tray::remove(window);
            APP.commands.close();
            APP.events.close();
            // SAFETY: ends the message loop.
            unsafe { PostQuitMessage(0) };
        }
        _ if msg == APP.taskbar_created.get() && msg != 0 => {
            tray::update(window, APP.session.get().link);
        }
        // The taskbar may have changed between light and dark.
        WM_SETTINGCHANGE => tray::update(window, APP.session.get().link),
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, msg, w, l) },
    }
    0
}

const KEY_SELECT: u32 = NIN_SELECT | NINF_KEY;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Draws everything in every language. Text may shrink a little to fit,
    /// but never so much that it is hard to read or cut off.
    #[test]
    fn everything_fits_in_every_language() {
        let mut tight = Vec::new();
        for (index, language) in lang::ALL.iter().enumerate() {
            lang::choose(index);
            window::tests::picture(&paint::DARK);
            popup::tests::picture(&paint::DARK);
            for (text, share) in paint::tests::tight(0.8) {
                tight.push(format!("{} {share:.2} {text}", language.tag));
            }
        }
        lang::choose(0);
        assert!(tight.is_empty(), "too long:\n{}", tight.join("\n"));
    }

    /// PICTURES=folder LANGS=es,ar cargo test pictures -- --ignored
    #[test]
    #[ignore = "writes pictures to look at"]
    fn pictures() {
        let folder = std::env::var("PICTURES").unwrap();
        for tag in std::env::var("LANGS").unwrap().split(',') {
            lang::choose(lang::find(tag));
            for (name, scheme) in [("dark", &paint::DARK), ("light", &paint::LIGHT)] {
                let mut all = window::tests::picture(scheme);
                all.extend(popup::tests::picture(scheme));
                for (i, picture) in all.iter_mut().enumerate() {
                    let canvas = picture.canvas();
                    let (w, h) = (canvas.width, canvas.pixels.len() / canvas.width);
                    let path = format!("{folder}/{tag}-{name}-{i}.raw");
                    let mut file = std::fs::File::create(path).unwrap();
                    file.write_all(&(w as u32).to_le_bytes()).unwrap();
                    file.write_all(&(h as u32).to_le_bytes()).unwrap();
                    for pixel in canvas.pixels.iter() {
                        file.write_all(&(pixel | 0xFF00_0000).to_le_bytes())
                            .unwrap();
                    }
                }
            }
        }
    }
}
