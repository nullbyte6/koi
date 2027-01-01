//! Locks the vault when the user is away: after a while without using the computer, when
//! the Windows session is locked and after the computer sleeps. Closing Koi into the
//! notification area takes the panel down.

use std::time::{Duration, SystemTime};

use slint::{ComponentHandle, Timer, TimerMode, Weak};
use windows::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEXW,
    WTSQuerySessionInformationW, WTSSessionInfoEx,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::core::PWSTR;

use super::session::Session;
use crate::{AppWindow, Kura, tray};

/// Time without using the computer after which the vault locks.
const IDLE_LIMIT: Duration = Duration::from_secs(5 * 60);

/// Pause between two looks.
const INTERVAL: Duration = Duration::from_secs(1);

/// Time between two looks that only passes if the computer slept.
const SLEEP_GAP: Duration = Duration::from_secs(2 * 60);

/// Value of the session flags of Windows while the session is locked.
const SESSION_LOCKED: i32 = 0;

/// Watches for as long as the returned timer lives.
pub fn watch(window: &AppWindow, session: &Session) -> Timer {
    let handle: Weak<AppWindow> = window.as_weak();
    let session: Session = session.clone();
    let mut last_look: SystemTime = SystemTime::now();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, INTERVAL, move || {
        let now: SystemTime = SystemTime::now();
        let slept: bool = now
            .duration_since(last_look)
            .is_ok_and(|gap: Duration| gap > SLEEP_GAP);
        last_look = now;
        let Some(window) = handle.upgrade() else {
            return;
        };
        if window.global::<Kura>().get_open() && tray::is_hidden(&window) {
            session.close(&window);
        } else if session.vault().is_some()
            && (slept || idle_time() >= IDLE_LIMIT || session_is_locked())
        {
            session.lock(&window);
        }
    });
    timer
}

/// Time since the last key or movement of the mouse.
fn idle_time() -> Duration {
    let mut last: LASTINPUTINFO = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if !unsafe { GetLastInputInfo(&mut last) }.as_bool() {
        return Duration::ZERO;
    }
    let now: u32 = unsafe { GetTickCount() };
    Duration::from_millis(u64::from(now.wrapping_sub(last.dwTime)))
}

/// Whether the Windows session of Kura shows its lock screen.
fn session_is_locked() -> bool {
    let mut buffer: PWSTR = PWSTR::null();
    let mut length: u32 = 0;
    let asked: windows::core::Result<()> = unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut length,
        )
    };
    if asked.is_err() {
        return false;
    }
    let locked: bool = length as usize >= size_of::<WTSINFOEXW>() && {
        let info: &WTSINFOEXW = unsafe { &*buffer.0.cast::<WTSINFOEXW>() };
        info.Level == 1 && unsafe { info.Data.WTSInfoExLevel1.SessionFlags } == SESSION_LOCKED
    };
    unsafe { WTSFreeMemory(buffer.0.cast()) };
    locked
}
