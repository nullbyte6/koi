//! Copies the chat on screen to the clipboard as Markdown.

use arboard::Clipboard;
use slint::{ComponentHandle, Model, SharedString, Weak};

use crate::{AppWindow, ChatEntry, EntryKind};

/// Copies the whole chat when the user asks for it.
pub fn connect(window: &AppWindow) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_copy_chat(move || {
        if let Some(window) = window_handle.upgrade() {
            copy(&window);
        }
    });
}

/// Puts the messages of the chat in the clipboard, if there are any.
fn copy(window: &AppWindow) {
    let labels: Vec<SharedString> = window.get_speaker_labels().iter().collect();
    let messages: Vec<String> = window
        .get_entries()
        .iter()
        .map(|entry: ChatEntry| written(&entry, &labels))
        .collect();
    if messages.is_empty() {
        return;
    }
    let copied: Result<(), arboard::Error> = Clipboard::new()
        .and_then(|mut clipboard: Clipboard| clipboard.set_text(messages.join("\n\n")));
    if let Err(error) = copied {
        window.set_error_text(format!("Could not copy the chat: {error}").into());
    }
}

/// The steps of the tools as a quote, or the text of one saved without them.
fn quoted_steps(entry: &ChatEntry) -> String {
    let mut steps: Vec<SharedString> = entry.steps.iter().collect();
    if steps.is_empty() {
        steps.push(entry.content.clone());
    }
    steps
        .iter()
        .map(|step: &SharedString| format!("> {}", step.replace('\n', "\n> ")))
        .collect::<Vec<String>>()
        .join("\n")
}

/// One message under the name of who wrote it, or quoted if it reports what a tool did.
///
/// `labels` holds the names of the user, the assistant and a reminder, in that order.
fn written(entry: &ChatEntry, labels: &[SharedString]) -> String {
    let speaker: usize = match entry.kind {
        EntryKind::User => 0,
        EntryKind::Assistant => 1,
        EntryKind::Reminder => 2,
        EntryKind::Result => return entry.content.to_string(),
        EntryKind::Tool => return quoted_steps(entry),
    };
    let name: &str = labels.get(speaker).map_or("", SharedString::as_str);
    format!("**{name}:**\n{}", entry.content)
}
