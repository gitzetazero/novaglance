//! A second copy of the program for jobs that would leave Windows' larger
//! libraries in memory. It ends right after the job.

use core::ffi::c_void;
use core::mem::{transmute, zeroed};
use core::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, PROCESS_INFORMATION, STARTF_FORCEOFFFEEDBACK, STARTUPINFOW,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, SW_SHOWNORMAL};
use windows_sys::{s, w};

use crate::update::{PAGE, Version};
use crate::view::Text;
use crate::{CHECKED, OWNER_CLASS};

/// Starts the copy with this command line.
pub fn start(command: Text) -> bool {
    let mut program = [0u16; 1024];
    let mut line = [0u16; 64];
    command.copy_to(&mut line);
    // SAFETY: both texts end in a zero, and both handles are closed.
    unsafe {
        GetModuleFileNameW(null_mut(), program.as_mut_ptr(), program.len() as u32 - 1);
        let mut start: STARTUPINFOW = zeroed();
        start.cb = size_of::<STARTUPINFOW>() as u32;
        // No waiting cursor.
        start.dwFlags = STARTF_FORCEOFFFEEDBACK;
        let mut started: PROCESS_INFORMATION = zeroed();
        let made = CreateProcessW(
            program.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            0,
            null(),
            null(),
            &start,
            &mut started,
        );
        if made != 0 {
            CloseHandle(started.hThread);
            CloseHandle(started.hProcess);
        }
        made != 0
    }
}

/// What the copy does for "--update": tells the running program the newest
/// version, or 0 if it could not find out.
pub fn check() {
    let version = newest().unwrap_or(Version::NONE);
    // SAFETY: a plain message without pointers.
    unsafe {
        PostMessageW(
            FindWindowW(OWNER_CLASS, null()),
            CHECKED,
            version.0 as usize,
            0,
        );
    }
}

/// What the copy does for "--download".
pub fn open_page() {
    let page = Text::new(PAGE);
    // SAFETY: all texts end in a zero.
    unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            page.units().as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

// As in Windows' winhttp.h.
const AUTOMATIC_PROXY: u32 = 4;
const SECURE: u32 = 0x0080_0000;
const DISABLE_FEATURE: u32 = 63;
const DISABLE_REDIRECTS: u32 = 2;
const QUERY_LOCATION: u32 = 33;
const TIMEOUT_MS: i32 = 15_000;

/// Asks GitHub where the newest version is. The answer is only an address,
/// which is not followed. Handles are left to the end of the copy.
fn newest() -> Option<Version> {
    type Handle = *mut c_void;
    type Open = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> Handle;
    type Timeouts = unsafe extern "system" fn(Handle, i32, i32, i32, i32) -> i32;
    type Connect = unsafe extern "system" fn(Handle, *const u16, u16, u32) -> Handle;
    type Request = unsafe extern "system" fn(
        Handle,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        *const *const u16,
        u32,
    ) -> Handle;
    type SetOption = unsafe extern "system" fn(Handle, u32, *const c_void, u32) -> i32;
    type Send =
        unsafe extern "system" fn(Handle, *const u16, u32, *const c_void, u32, u32, usize) -> i32;
    type Receive = unsafe extern "system" fn(Handle, *mut c_void) -> i32;
    type Headers =
        unsafe extern "system" fn(Handle, u32, *const u16, *mut c_void, *mut u32, *mut u32) -> i32;

    let (host, path) = PAGE.strip_prefix("https://")?.split_at("github.com".len());
    let (host, path) = (Text::new(host), Text::new(path));
    // SAFETY: each signature is the documented one for its name. All texts
    // end in a zero, and `size` is the size of `answer` in bytes.
    unsafe {
        let module = LoadLibraryExW(w!("winhttp.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() {
            return None;
        }
        let open: Open = transmute(GetProcAddress(module, s!("WinHttpOpen"))?);
        let timeouts: Timeouts = transmute(GetProcAddress(module, s!("WinHttpSetTimeouts"))?);
        let connect: Connect = transmute(GetProcAddress(module, s!("WinHttpConnect"))?);
        let request: Request = transmute(GetProcAddress(module, s!("WinHttpOpenRequest"))?);
        let set_option: SetOption = transmute(GetProcAddress(module, s!("WinHttpSetOption"))?);
        let send: Send = transmute(GetProcAddress(module, s!("WinHttpSendRequest"))?);
        let receive: Receive = transmute(GetProcAddress(module, s!("WinHttpReceiveResponse"))?);
        let headers: Headers = transmute(GetProcAddress(module, s!("WinHttpQueryHeaders"))?);

        let session = open(w!("NovaGlance"), AUTOMATIC_PROXY, null(), null(), 0);
        timeouts(session, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS);
        let server = connect(session, host.units().as_ptr(), 443, 0);
        let request = request(
            server,
            w!("HEAD"),
            path.units().as_ptr(),
            null(),
            null(),
            null(),
            SECURE,
        );
        let redirects = DISABLE_REDIRECTS;
        set_option(request, DISABLE_FEATURE, (&raw const redirects).cast(), 4);
        if send(request, null(), 0, null(), 0, 0, 0) == 0 || receive(request, null_mut()) == 0 {
            return None;
        }
        let mut answer = [0u16; 256];
        let mut size = size_of_val(&answer) as u32;
        let found = headers(
            request,
            QUERY_LOCATION,
            null(),
            answer.as_mut_ptr().cast(),
            &mut size,
            null_mut(),
        );
        if found == 0 {
            return None;
        }
        Version::find(&answer.map(|unit| unit as u8))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "asks GitHub"]
    fn finds_the_newest_version() {
        println!("{:?}", super::newest().unwrap().parts());
    }
}
