//! The step shown while a reply is on its way.

use crate::AppWindow;

/// Shows that the model is reasoning, in place of the step shown until now.
pub fn think(window: &AppWindow) {
    window.set_activity("".into());
    window.set_writing(false);
    window.set_thinking(true);
}

/// Shows that the model is writing the reply, which is not on screen yet.
pub fn write(window: &AppWindow) {
    step(window, "");
    window.set_writing(true);
}

/// A step in one line: what it does and the first line of what it does it with.
pub fn summary(activity: &str) -> String {
    let lines: Vec<&str> = activity
        .lines()
        .map(str::trim)
        .filter(|line: &&str| !line.is_empty())
        .take(2)
        .collect();
    lines.join(" · ")
}

/// Shows a new step. An empty step leaves the window to name what it is doing.
pub fn step(window: &AppWindow, activity: &str) {
    window.set_thinking(false);
    window.set_writing(false);
    window.set_activity(summary(activity).into());
}
