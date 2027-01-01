//! Keeps the vault file with a single writer: the Kura application and Koi share it, and two
//! could overwrite each other's changes.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateEventW;
use windows::core::w;

/// The place of the only writer, held until it is dropped. It takes the name that the Kura
/// application takes when it starts.
pub struct Claim {
    event: isize,
}

impl Claim {
    /// Takes the place, or `None` while the Kura application has it.
    pub fn take() -> Option<Self> {
        let event: HANDLE =
            unsafe { CreateEventW(None, false, false, w!("Local\\KuraShowWindow")) }.ok()?;
        let taken: bool = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let claim: Self = Self {
            event: event.0 as isize,
        };
        (!taken).then_some(claim)
    }
}

impl Drop for Claim {
    /// Frees the place.
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(HANDLE(self.event as *mut _)) };
    }
}
