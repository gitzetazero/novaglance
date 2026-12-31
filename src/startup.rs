//! Starting together with Windows. The setup wizard uses this file as well.

use core::ptr::null_mut;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows_sys::w;

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Windows remembers what was switched off in the Task Manager.
const APPROVED: *const u16 =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: *const u16 = w!("NovaGlance");

pub fn is_on() -> bool {
    let mut state = [0u8; 12];
    let mut size = state.len() as u32;
    // SAFETY: the first call only looks whether the value exists; the second
    // writes at most `size` bytes into `state`.
    unsafe {
        let exists = RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0;
        let known = RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED,
            NAME,
            RRF_RT_REG_BINARY,
            null_mut(),
            state.as_mut_ptr().cast(),
            &mut size,
        ) == 0;
        // An odd number means switched off.
        exists && !(known && state[0] & 1 == 1)
    }
}

/// `command` is the quoted path of the program, ending in a zero.
pub fn switch_on(command: &[u16]) {
    // SAFETY: the length in bytes is passed along.
    unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            REG_SZ,
            command.as_ptr().cast(),
            size_of_val(command) as u32,
        );
    }
}

pub fn switch_off() {
    // SAFETY: only static strings are passed.
    unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
    }
}
