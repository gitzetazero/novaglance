//! One USB channel of the dongle: open it, wait on it, read it.

use core::cell::{Cell, UnsafeCell};
use core::ptr::{null, null_mut};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapAlloc, HeapFree};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::core::GUID;

use crate::protocol::REPORT_LEN;

/// Every HID device, as Windows announces them.
pub const HID_CLASS: GUID = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);

/// Nova 5 first; the others are Nova 5X models.
const PRODUCTS: [&[u8]; 3] = [b"pid_2232", b"pid_2253", b"pid_2264"];

const WRITE_TIMEOUT_MS: u32 = 200;

pub struct Channel {
    handle: Cell<HANDLE>,
    event: Cell<HANDLE>,
    // Windows writes to these two while a read is pending, so they must not
    // move or be touched until it ends. They live in a static for that reason.
    overlapped: UnsafeCell<OVERLAPPED>,
    buffer: UnsafeCell<[u8; REPORT_LEN]>,
}

impl Channel {
    pub const fn new() -> Self {
        Channel {
            handle: Cell::new(null_mut()),
            event: Cell::new(null_mut()),
            // SAFETY: OVERLAPPED is plain data and all zeros is its empty state.
            overlapped: UnsafeCell::new(unsafe { core::mem::zeroed() }),
            buffer: UnsafeCell::new([0; REPORT_LEN]),
        }
    }

    pub fn is_open(&self) -> bool {
        !self.handle.get().is_null()
    }

    /// Signalled when a read ends.
    pub fn event(&self) -> HANDLE {
        self.event.get()
    }

    /// Opens the given USB interface (`b"mi_03"`) and starts listening.
    pub fn open(&'static self, interface: &[u8], writable: bool) -> bool {
        self.close();
        if self.event.get().is_null() {
            // SAFETY: no pointers are passed that need to be valid.
            self.event
                .set(unsafe { CreateEventW(null(), 1, 0, null()) });
        }
        let access = GENERIC_READ | if writable { GENERIC_WRITE } else { 0 };
        let handle = with_path(interface, |path| {
            // SAFETY: `path` is zero-terminated and outlives the call.
            unsafe {
                CreateFileW(
                    path.as_ptr(),
                    access,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    null_mut(),
                )
            }
        });
        match handle {
            Some(handle) if handle != INVALID_HANDLE_VALUE => {
                self.handle.set(handle);
                self.listen()
            }
            _ => false,
        }
    }

    pub fn close(&self) {
        let handle = self.handle.replace(null_mut());
        if handle.is_null() {
            return;
        }
        let mut read = 0;
        // SAFETY: waits until Windows has let go of the overlapped state and
        // buffer before the handle is closed.
        unsafe {
            if CancelIoEx(handle, self.overlapped.get()) != 0 {
                GetOverlappedResult(handle, self.overlapped.get(), &mut read, 1);
            }
            CloseHandle(handle);
        }
    }

    fn listen(&self) -> bool {
        // SAFETY: called only when no read is pending, so nothing else uses
        // the overlapped state or the buffer. Both are static.
        let started = unsafe {
            *self.overlapped.get() = core::mem::zeroed();
            (*self.overlapped.get()).hEvent = self.event.get();
            ReadFile(
                self.handle.get(),
                self.buffer.get().cast(),
                REPORT_LEN as u32,
                null_mut(),
                self.overlapped.get(),
            ) != 0
                || GetLastError() == ERROR_IO_PENDING
        };
        if !started {
            self.close();
        }
        started
    }

    /// Takes the frame that just arrived, from its command byte on, and
    /// listens for the next. `None` means the dongle is gone.
    pub fn take(&self) -> Option<[u8; REPORT_LEN - 1]> {
        let mut read = 0;
        let mut frame = [0; REPORT_LEN - 1];
        // SAFETY: the event says the read ended; the buffer is ours again.
        unsafe {
            if GetOverlappedResult(self.handle.get(), self.overlapped.get(), &mut read, 0) == 0 {
                self.close();
                return None;
            }
            if read as usize == REPORT_LEN {
                frame.copy_from_slice(&(&*self.buffer.get())[1..]);
            }
        }
        self.listen().then_some(frame)
    }

    pub fn send(&self, report: &[u8; REPORT_LEN]) -> bool {
        // SAFETY: the write is finished or cancelled before `report`,
        // `overlapped` and the event go out of scope.
        unsafe {
            let mut overlapped: OVERLAPPED = core::mem::zeroed();
            overlapped.hEvent = CreateEventW(null(), 1, 0, null());
            let mut written = 0;
            let handle = self.handle.get();
            let mut sent = WriteFile(
                handle,
                report.as_ptr(),
                REPORT_LEN as u32,
                null_mut(),
                &mut overlapped,
            ) != 0;
            if !sent && GetLastError() == ERROR_IO_PENDING {
                if WaitForSingleObject(overlapped.hEvent, WRITE_TIMEOUT_MS) != WAIT_OBJECT_0 {
                    CancelIoEx(handle, &overlapped);
                }
                sent = GetOverlappedResult(handle, &overlapped, &mut written, 1) != 0;
            }
            CloseHandle(overlapped.hEvent);
            sent
        }
    }
}

/// Finds the dongle's interface and hands its zero-terminated path to `open`.
fn with_path<T>(interface: &[u8], open: impl FnOnce(&[u16]) -> T) -> Option<T> {
    let mut len = 0;
    // SAFETY: the list buffer has the length Windows asked for, and is freed
    // after its last use.
    unsafe {
        if CM_Get_Device_Interface_List_SizeW(
            &mut len,
            &HID_CLASS,
            null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) != CR_SUCCESS
        {
            return None;
        }
        let heap = GetProcessHeap();
        let list: *mut u16 = HeapAlloc(heap, 0, len as usize * 2).cast();
        if list.is_null() {
            return None;
        }
        let mut result = None;
        if CM_Get_Device_Interface_ListW(
            &HID_CLASS,
            null(),
            list,
            len,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) == CR_SUCCESS
        {
            let list = core::slice::from_raw_parts(list, len as usize);
            result = list
                .split_inclusive(|&unit| unit == 0)
                .find(|path| {
                    contains(path, b"vid_1038")
                        && PRODUCTS.iter().any(|product| contains(path, product))
                        && contains(path, interface)
                })
                .map(open);
        }
        HeapFree(heap, 0, list.cast());
        result
    }
}

/// Ignores ASCII case; `wanted` must be lowercase.
fn contains(path: &[u16], wanted: &[u8]) -> bool {
    path.windows(wanted.len()).any(|part| {
        part.iter()
            .zip(wanted)
            .all(|(&unit, &want)| unit < 128 && (unit as u8).to_ascii_lowercase() == want)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_match_in_any_case() {
        let path: Vec<u16> = r"\\?\HID#VID_1038&PID_2232&MI_03#8"
            .encode_utf16()
            .collect();
        assert!(contains(&path, b"vid_1038") && contains(&path, b"mi_03"));
        assert!(!contains(&path, b"mi_05") && !contains(&[], b"mi_05"));
    }
}
