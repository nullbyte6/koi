//! Commands that the user makes: a name and what it does, which is a message for Koi or,
//! after `>`, a PowerShell command.

use serde::{Deserialize, Serialize};

use crate::layout::Placement;

/// Most commands that have a keyboard shortcut, `Ctrl` and their position.
pub const SHORTCUTS: usize = 9;

/// Place in an action where what follows the name goes.
const PLACEHOLDER: &str = "{}";

/// A command of the user. With `button` it is also a pill of the window, at `placement`.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserCommand {
    pub name: String,
    pub action: String,
    pub button: bool,
    pub placement: Placement,
}

impl UserCommand {
    /// Whether it has both a name to call it and something to do.
    pub fn is_ready(&self) -> bool {
        !self.name.trim().is_empty() && !self.action.trim().is_empty()
    }

    /// What to do with `rest`, the text written after the name. It takes the place of
    /// `{}`, or goes at the end when the action has none.
    pub fn with(&self, rest: &str) -> String {
        let action: &str = self.action.trim();
        if action.contains(PLACEHOLDER) {
            action.replace(PLACEHOLDER, rest.trim()).trim().to_string()
        } else {
            format!("{action} {}", rest.trim()).trim_end().to_string()
        }
    }
}

/// What a message that calls a command with `/name` asks to do.
pub fn typed(commands: &[UserCommand], message: &str) -> Option<String> {
    let called: &str = message.trim().strip_prefix('/')?.trim_start();
    let lowercase: String = called.to_lowercase();
    commands
        .iter()
        .filter(|command: &&UserCommand| command.is_ready())
        .filter(|command: &&UserCommand| {
            let name: String = command.name.trim().to_lowercase();
            lowercase.strip_prefix(&name).is_some_and(|after: &str| {
                after.is_empty() || after.starts_with(char::is_whitespace)
            })
        })
        .max_by_key(|command: &&UserCommand| command.name.trim().len())
        .map(|command: &UserCommand| {
            let words: usize = command.name.split_whitespace().count();
            let rest: &str = (0..words).fold(called, |left: &str, _: usize| {
                left.trim_start()
                    .split_once(char::is_whitespace)
                    .map_or("", |(_, after): (&str, &str)| after)
            });
            command.with(rest)
        })
}

/// The PowerShell command of an action, if it is one.
pub fn shell(action: &str) -> Option<&str> {
    action.trim().strip_prefix('>').map(str::trim)
}
