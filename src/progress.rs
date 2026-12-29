//! The step and the reasoning shown while a reply is on its way.

use crate::AppWindow;

/// Longest part of the latest reasoning that is shown, in characters.
const SHOWN_CHARS: usize = 280;

/// What the model has reasoned since its last step.
#[derive(Default)]
pub struct Progress {
    thought: String,
}

impl Progress {
    /// Shows the newest of the reasoning, which replaces the step shown until now.
    pub fn think(&mut self, window: &AppWindow, chunk: &str) {
        self.thought.push_str(chunk);
        let excess: usize = self.thought.chars().count().saturating_sub(SHOWN_CHARS * 2);
        if excess > 0 {
            self.thought = self.thought.chars().skip(excess).collect();
        }
        window.set_activity("".into());
        window.set_thought(latest(&self.thought).into());
    }

    /// Shows a new step, forgetting the reasoning that led to it. An empty step leaves the
    /// window to name what it is doing.
    pub fn step(&mut self, window: &AppWindow, activity: &str) {
        self.thought.clear();
        window.set_thought("".into());
        window.set_activity(activity.lines().next().unwrap_or_default().into());
    }
}

/// The end of a text on one line, marked when its start was left out.
fn latest(text: &str) -> String {
    let line: String = text.split_whitespace().collect::<Vec<&str>>().join(" ");
    let excess: usize = line.chars().count().saturating_sub(SHOWN_CHARS);
    if excess == 0 {
        return line;
    }
    format!("…{}", line.chars().skip(excess).collect::<String>())
}
