//! Frees the video memory of the models while a game or another application fills the screen.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use koi::agent::Agent;
use koi::settings::Settings;
use slint::{ComponentHandle, Timer, TimerMode, Weak};
use tokio::runtime::Handle;
use windows::Win32::UI::Shell::{
    QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::AppWindow;

/// Pause between checks for an application in full screen.
const CHECK_INTERVAL: Duration = Duration::from_secs(5);

/// Unloads the models when another application takes the whole screen, if the settings ask
/// for it, and keeps them from being loaded ahead of time while it does. Works while the
/// returned timer lives.
pub fn watch(
    window: &AppWindow,
    agent: Arc<Agent>,
    settings: Rc<RefCell<Settings>>,
    runtime: Handle,
) -> Timer {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let was_playing: Cell<bool> = Cell::new(false);
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, CHECK_INTERVAL, move || {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let playing: bool = settings.borrow().free_for_games && is_screen_taken();
        agent.set_preloading(!playing);
        if !playing {
            was_playing.set(false);
        } else if !window.get_busy() && !was_playing.replace(true) {
            let agent: Arc<Agent> = agent.clone();
            runtime.spawn(async move { agent.unload_models().await });
        }
    });
    timer
}

/// Whether an application other than Koi runs in full screen.
fn is_screen_taken() -> bool {
    let state: Option<QUERY_USER_NOTIFICATION_STATE> =
        unsafe { SHQueryUserNotificationState() }.ok();
    let full: bool = state.is_some_and(|state: QUERY_USER_NOTIFICATION_STATE| {
        [
            QUNS_BUSY,
            QUNS_RUNNING_D3D_FULL_SCREEN,
            QUNS_PRESENTATION_MODE,
        ]
        .contains(&state)
    });
    let mut owner: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut owner));
    }
    full && owner != std::process::id()
}
