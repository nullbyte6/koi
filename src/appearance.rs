//! Light and dark mode: applies the chosen one to the window and to what Windows draws
//! around it, fading from the previous colors to the new ones.

use std::time::{Duration, Instant};

use koi::settings::Appearance;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::{Theme as TitleTheme, Window as WinitWindow};
use slint::{ComponentHandle, Image, Timer, TimerMode, Weak};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{PCSTR, w};

use crate::{AppWindow, Theme, screen, tray};

/// Time that the previous colors take to fade away.
const FADE: Duration = Duration::from_millis(350);

/// Pause between two frames of the fade.
const FRAME: Duration = Duration::from_millis(16);

/// Export of `uxtheme.dll`, known only by its number, that chooses the mode of the menus.
const SET_PREFERRED_APP_MODE: usize = 135;

/// Export of `uxtheme.dll` that makes the menus take the mode chosen last.
const FLUSH_MENU_THEMES: usize = 136;

thread_local! {
    static FADING: Timer = Timer::default();
}

/// Switches the window to an appearance and contrast, if they are not the ones it has.
pub fn apply(window: &AppWindow, appearance: Appearance, high_contrast: bool) {
    let theme: Theme<'_> = window.global::<Theme>();
    let index: i32 = match appearance {
        Appearance::Automatic => 0,
        Appearance::Light => 1,
        Appearance::Dark => 2,
    };
    if theme.get_appearance() == index && theme.get_high_contrast() == high_contrast {
        return;
    }
    fade(window);
    theme.set_appearance(index);
    theme.set_high_contrast(high_contrast);
    dress(window);
}

/// Reacts to Windows changing between light and dark, before the window takes its colors.
pub fn follow_windows(window: &AppWindow) {
    if forced_dark(window).is_none() {
        fade(window);
    }
    dress(window);
}

/// Gives the title bar, the menu of the tray icon and the web view the mode of the window.
pub fn dress(window: &AppWindow) {
    let dark: Option<bool> = forced_dark(window);
    window.window().with_winit_window(|native: &WinitWindow| {
        native.set_theme(dark.map(|dark: bool| {
            if dark {
                TitleTheme::Dark
            } else {
                TitleTheme::Light
            }
        }));
    });
    set_menu_mode(dark);
    screen::set_dark(dark);
}

/// Whether the user or high contrast make the window dark or light, or `None` while it
/// follows Windows.
fn forced_dark(window: &AppWindow) -> Option<bool> {
    let theme: Theme<'_> = window.global::<Theme>();
    match (theme.get_high_contrast(), theme.get_appearance()) {
        (true, _) | (_, 2) => Some(true),
        (_, 1) => Some(false),
        _ => None,
    }
}

/// Lays a picture of the window as it is over itself and makes it vanish little by little,
/// so that the colors under it show through. Does nothing while the window is out of sight.
fn fade(window: &AppWindow) {
    if tray::is_hidden(window) || window.window().is_minimized() {
        return;
    }
    let Ok(pixels) = window.window().take_snapshot() else {
        return;
    };
    window.set_theme_snapshot(Image::from_rgba8(pixels));
    window.set_theme_snapshot_opacity(1.0);
    let started: Instant = Instant::now();
    let handle: Weak<AppWindow> = window.as_weak();
    FADING.with(|timer: &Timer| {
        timer.start(TimerMode::Repeated, FRAME, move || {
            let progress: f32 = (started.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
            let eased: f32 = progress * progress * (3.0 - 2.0 * progress);
            if let Some(window) = handle.upgrade() {
                window.set_theme_snapshot_opacity(1.0 - eased);
                if progress >= 1.0 {
                    window.set_theme_snapshot(Image::default());
                }
            }
            if progress >= 1.0 {
                FADING.with(Timer::stop);
            }
        });
    });
}

/// Makes the menus of Koi, such as the one of the tray icon, dark or light. Windows only
/// offers this through unnamed exports, so it does nothing where they are missing.
fn set_menu_mode(dark: Option<bool>) {
    let mode: i32 = match dark {
        None => 1,
        Some(true) => 2,
        Some(false) => 3,
    };
    unsafe {
        let Ok(library) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        let by_number = |number: usize| PCSTR(number as *const u8);
        if let Some(address) = GetProcAddress(library, by_number(SET_PREFERRED_APP_MODE)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(address);
            set_mode(mode);
        }
        if let Some(address) = GetProcAddress(library, by_number(FLUSH_MENU_THEMES)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(address);
            flush();
        }
    }
}
