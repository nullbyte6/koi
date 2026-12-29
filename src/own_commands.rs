//! Runs the commands that the user made, however they are called.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use koi::settings::Settings;
use koi::user_command::{self, UserCommand};
use slint::{ComponentHandle, SharedString, Weak};

use crate::{AppWindow, Conversing, VoiceMode, shell};

/// Does what an action says: runs its PowerShell command or sends it as a message,
/// keeping what was being written in the prompt.
pub fn run(window: &AppWindow, conversing: &Conversing, workspace: &Path, action: &str) {
    if let Some(command) = user_command::shell(action) {
        if !command.is_empty() {
            shell::run(window, conversing, workspace, command.to_string());
        }
        return;
    }
    if window.get_busy() || window.get_voice_mode() != VoiceMode::Idle {
        window.set_error_text("Wait for Koi to finish to run a command".into());
        return;
    }
    let draft: SharedString = window.get_prompt();
    window.set_prompt(action.into());
    window.invoke_send();
    window.set_prompt(draft);
}

/// Runs the command whose shortcut is pressed.
pub fn connect(
    window: &AppWindow,
    conversing: Conversing,
    workspace: PathBuf,
    settings: Rc<RefCell<Settings>>,
) {
    let handle: Weak<AppWindow> = window.as_weak();
    window.on_run_command(move |index: i32| {
        let action: Option<String> = usize::try_from(index).ok().and_then(|index: usize| {
            settings
                .borrow()
                .commands
                .get(index)
                .filter(|command: &&UserCommand| command.is_ready())
                .map(|command: &UserCommand| command.with(""))
        });
        if let (Some(window), Some(action)) = (handle.upgrade(), action) {
            run(&window, &conversing, &workspace, &action);
        }
    });
}
