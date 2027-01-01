//! The panel of Kura: its password vault inside Koi, which needs no model. Nothing of it
//! reaches the chat, the memories or the logs.

pub mod ask;
mod auto_lock;
mod clipboard;
mod danger;
mod entries;
mod gate;
mod hello_switch;
mod import;
mod password;
mod session;

use std::path::PathBuf;

use koi::vault::guard;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Window as WinitWindow;
use slint::{ComponentHandle, Timer, Weak};

use crate::{AppWindow, Kura};

use self::session::Session;

/// Answers the panel for as long as the returned timer lives.
pub fn connect(window: &AppWindow) -> Option<Timer> {
    let path: PathBuf = koi::vault::default_path()?;
    if let Err(error) = koi::vault::move_from_kura_app(&path) {
        eprintln!("Could not move the vault of the Kura application: {error}");
    }
    let session: Session = Session::new(path);
    gate::connect(window, &session);
    entries::connect(window, &session);
    import::connect(window, &session);
    hello_switch::connect(window, &session);
    danger::connect(window, &session);
    password::connect(window, &session);
    connect_panel(window, &session);
    ask::connect(window);
    Some(auto_lock::watch(window, &session))
}

/// Forgets what was copied, when Koi ends.
pub fn forget_copies() {
    clipboard::clear();
}

/// While the panel is up, leaves the window out of every screen capture and keeps the model
/// from looking at the screen or the clipboard.
fn set_exposed(window: &AppWindow, exposed: bool) {
    guard::set_panel_open(exposed);
    window
        .window()
        .with_winit_window(|native: &WinitWindow| native.set_content_protected(exposed));
}

/// Brings the panel up and takes it down, which locks the vault.
fn connect_panel(window: &AppWindow, session: &Session) {
    let kura: Kura<'_> = window.global::<Kura>();

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    kura.on_show(move || {
        if let Some(window) = handle.upgrade() {
            session::show_gate(&window, &shared.path);
            set_exposed(&window, true);
            window.global::<Kura>().set_open(true);
        }
    });

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    kura.on_close(move || {
        if let Some(window) = handle.upgrade() {
            shared.close(&window);
        }
    });
}
