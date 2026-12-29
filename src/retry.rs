//! Generates the latest reply again, replacing the one on screen.

use std::sync::MutexGuard;

use koi::attachments;
use koi::chat::Retry;
use slint::{ComponentHandle, Model, ModelRc, Weak};

use crate::{
    AppWindow, ChatEntry, Conversing, EntryKind, Session, VoiceMode, lock, remove_last_entry,
};

/// Generates the latest reply again when the user presses the button below it.
pub fn connect(window: &AppWindow, conversing: Conversing) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_retry(move || {
        if let Some(window) = window_handle.upgrade()
            && !window.get_busy()
            && window.get_voice_mode() == VoiceMode::Idle
        {
            retry(&window, &conversing);
        }
    });
}

/// Takes the latest turn back to its prompt, on screen and in the conversation, and sends
/// it again. Pictures that were attached to it are not kept, so they are not sent.
fn retry(window: &AppWindow, conversing: &Conversing) {
    let taken: Option<Retry> = lock(&conversing.session).conversation.retry();
    let Some(again) = taken else {
        return;
    };
    remove_reply(window, again.answered);
    let turn: u64 = conversing.open_turn(window);
    conversing
        .speaker
        .hear(&attachments::without_contents(&again.prompt));
    let mut state: MutexGuard<'_, Session> = lock(&conversing.session);
    conversing.generate(window, &mut state, again.messages, &again.prompt, turn);
}

/// Removes what follows the prompt of the latest turn, going past the messages with which
/// the user answered questions during it.
fn remove_reply(window: &AppWindow, answered: usize) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    let prompt_row: Option<usize> = (0..entries.row_count())
        .rev()
        .filter(|row: &usize| {
            entries.row_data(*row).is_some_and(|entry: ChatEntry| {
                matches!(entry.kind, EntryKind::User | EntryKind::Voice)
            })
        })
        .nth(answered);
    if let Some(prompt_row) = prompt_row {
        while entries.row_count() > prompt_row + 1 {
            remove_last_entry(window);
        }
    }
}
