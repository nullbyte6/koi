//! Keeps a window inside its screen: whenever Windows is about to move or resize it, it
//! stops at the edges of the space that the taskbar leaves free.

use std::ffi::c_void;

use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window as WinitWindow;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsIconic, SWP_NOMOVE, SWP_NOSIZE, WINDOWPOS, WM_WINDOWPOSCHANGING,
};

/// Number that tells this hook apart from others on the same window.
const HOOK: usize = 1;

/// Where Windows puts a window that is being minimized, or further out.
const MINIMIZED: i32 = -32000;

/// Keeps the window inside its screen from now on. Asking again changes nothing.
pub fn keep(native: &WinitWindow) {
    let Ok(handle) = native.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(win32) = handle.as_raw() {
        let window: HWND = HWND(win32.hwnd.get() as *mut c_void);
        unsafe {
            let _ = SetWindowSubclass(window, Some(hook), HOOK, 0);
        }
    }
}

/// Corrects every change of place before Windows applies it.
unsafe extern "system" fn hook(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        if message == WM_WINDOWPOSCHANGING {
            stop_at_edges(window, &mut *(lparam.0 as *mut WINDOWPOS));
        }
        DefSubclassProc(window, message, wparam, lparam)
    }
}

/// Moves the place that the window is about to take back inside the nearest screen.
fn stop_at_edges(window: HWND, change: &mut WINDOWPOS) {
    let moves: bool = !change.flags.contains(SWP_NOMOVE);
    let resizes: bool = !change.flags.contains(SWP_NOSIZE);
    let mut current: RECT = RECT::default();
    let known: bool = unsafe { GetWindowRect(window, &mut current) }.is_ok();
    if !(moves || resizes) || !known || unsafe { IsIconic(window) }.as_bool() {
        return;
    }
    let (x, y): (i32, i32) = if moves {
        (change.x, change.y)
    } else {
        (current.left, current.top)
    };
    let (width, height): (i32, i32) = if resizes {
        (change.cx, change.cy)
    } else {
        (current.right - current.left, current.bottom - current.top)
    };
    if x <= MINIMIZED {
        return;
    }
    let wanted: RECT = RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    };
    let mut screen: MONITORINFO = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let monitor: HMONITOR = unsafe { MonitorFromRect(&wanted, MONITOR_DEFAULTTONEAREST) };
    if !unsafe { GetMonitorInfoW(monitor, &mut screen) }.as_bool() {
        return;
    }
    let free: RECT = screen.rcWork;
    let kept: (i32, i32) = (
        x.clamp(free.left, (free.right - width).max(free.left)),
        y.clamp(free.top, (free.bottom - height).max(free.top)),
    );
    if kept != (x, y) {
        (change.x, change.y) = kept;
        change.flags &= !SWP_NOMOVE;
    }
}
