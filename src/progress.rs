//! The step shown while a reply is on its way.

use crate::AppWindow;

/// Shows that the model is reasoning, in place of the step shown until now.
pub fn think(window: &AppWindow) {
    window.set_activity("".into());
    window.set_thinking(true);
}

/// Shows a new step. An empty step leaves the window to name what it is doing.
pub fn step(window: &AppWindow, activity: &str) {
    window.set_thinking(false);
    window.set_activity(activity.lines().next().unwrap_or_default().into());
}
