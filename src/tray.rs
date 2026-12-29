//! Icon in the notification area: closing the main window leaves Koi running there, so
//! that its shortcut, reminders and routines keep working.

use std::sync::Arc;
use std::time::Duration;

use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Window as WinitWindow;
use slint::{CloseRequestResponse, ComponentHandle, Model, ModelRc, SharedString, Timer, Weak};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::{AppWindow, Desk, Screen, VoiceMode};

/// Resource of the executable that holds the application icon.
const ICON_RESOURCE: u16 = 1;

/// Time for the key that Windows is sent to focus the window to arrive.
const FOCUS_KEY_TIME: Duration = Duration::from_millis(200);

/// Identifiers of the menu entries, in the order of the menu.
const ENTRIES: [&str; 3] = ["open", "mini", "quit"];

/// Whether the main window is in the notification area, closed into it or never opened.
pub fn is_hidden(window: &AppWindow) -> bool {
    window
        .window()
        .with_winit_window(|native: &WinitWindow| native.is_visible() == Some(false))
        .unwrap_or(true)
}

/// Brings the main window back, from the notification area or from the taskbar.
pub fn reveal(window: &AppWindow) {
    if !window.window().is_visible()
        && let Err(error) = window.show()
    {
        window.set_error_text(format!("Could not open the window: {error}").into());
    }
    window
        .window()
        .with_winit_window(|native: &WinitWindow| native.set_visible(true));
    window.window().set_minimized(false);
    window
        .window()
        .with_winit_window(|native: &WinitWindow| native.focus_window());
    window.invoke_focus_prompt();
    stop_arranging_soon(window);
}

/// Ends the arranging of widgets that focusing the window can start, as it sends a press
/// of Alt.
fn stop_arranging_soon(window: &AppWindow) {
    let handle: Weak<AppWindow> = window.as_weak();
    Timer::single_shot(FOCUS_KEY_TIME, move || {
        if let Some(window) = handle.upgrade() {
            window.global::<Desk>().invoke_stop();
        }
    });
}

/// Takes the main window off the screen and the taskbar, ending what needs it in sight.
fn conceal(window: &AppWindow) {
    if window.get_voice_mode() != VoiceMode::Idle {
        window.invoke_cancel_recording();
    }
    window.global::<Screen>().invoke_shrink();
    window
        .window()
        .with_winit_window(|native: &WinitWindow| native.set_visible(false));
}

/// Puts the icon and its menu in the notification area. Koi stays there while the
/// returned icon lives.
fn create(window: &AppWindow) -> Result<TrayIcon, String> {
    let menu: Menu = Menu::new();
    let labels: ModelRc<SharedString> = window.get_tray_labels();
    let items: Vec<MenuItem> = ENTRIES
        .iter()
        .zip(labels.iter())
        .map(|(id, label): (&&str, SharedString)| {
            MenuItem::with_id(*id, label.as_str(), true, None)
        })
        .collect();
    for item in &items {
        menu.append(item)
            .map_err(|error: tray_icon::menu::Error| error.to_string())?;
    }
    let handle: Weak<AppWindow> = window.as_weak();
    window.on_relabel_tray(move || {
        if let Some(window) = handle.upgrade() {
            for (item, label) in items.iter().zip(window.get_tray_labels().iter()) {
                item.set_text(label.as_str());
            }
        }
    });
    let icon: Icon = Icon::from_resource(ICON_RESOURCE, None)
        .map_err(|error: tray_icon::BadIcon| error.to_string())?;
    TrayIconBuilder::new()
        .with_tooltip("Koi")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|error: tray_icon::Error| error.to_string())
}

/// Opens the window on a click of the icon and runs what is picked in its menu.
fn connect_events(window: &AppWindow) {
    let handle: Weak<AppWindow> = window.as_weak();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = handle.upgrade_in_event_loop(|window: AppWindow| reveal(&window));
        }
    }));

    let handle: Weak<AppWindow> = window.as_weak();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            run_entry(&window, event.id.as_ref());
        });
    })));
}

/// Does what an entry of the menu says.
fn run_entry(window: &AppWindow, id: &str) {
    match id {
        "open" => reveal(window),
        "mini" => window.invoke_toggle_mini(),
        "quit" => quit(window),
        _ => {}
    }
}

/// Ends Koi.
fn quit(window: &AppWindow) {
    if let Err(error) = slint::quit_event_loop() {
        window.set_error_text(format!("Could not quit: {error}").into());
    }
}

/// Adds the icon and makes closing the main window hide it there. Without an icon,
/// closing the window ends Koi.
pub fn connect(window: &AppWindow) -> Option<TrayIcon> {
    let icon: Option<TrayIcon> = match create(window) {
        Ok(icon) => {
            connect_events(window);
            Some(icon)
        }
        Err(error) => {
            window.set_error_text(format!("Could not add the tray icon: {error}").into());
            None
        }
    };
    let stays: bool = icon.is_some();
    let handle: Weak<AppWindow> = window.as_weak();
    window.window().on_close_requested(move || {
        match handle.upgrade() {
            Some(window) if stays => conceal(&window),
            Some(window) => quit(&window),
            None => {}
        }
        CloseRequestResponse::KeepWindowShown
    });
    icon
}
