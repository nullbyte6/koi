//! Goes back over the latest turn: generates its reply again, or returns its message to the
//! prompt box to be edited.

use std::sync::MutexGuard;

use koi::attachments::{self, Attachment};
use koi::chat::{Conversation, Retry, TakenBack};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Weak};

use crate::{
    AppWindow, ChatEntry, Conversing, EntryKind, Session, VoiceMode, attach, lock,
    remove_last_entry,
};

/// Offers, on the latest turn of the conversation, to generate its reply again and to edit
/// its message. The messages of the window must be those of the conversation.
pub fn offer(window: &AppWindow, conversation: &Conversation) {
    window.set_retryable(conversation.can_retry());
    let row: Option<usize> = conversation
        .can_retry()
        .then(|| prompt_row(window, conversation.answered_questions()))
        .flatten();
    window.set_editable_row(
        row.and_then(|row: usize| i32::try_from(row).ok())
            .unwrap_or(-1),
    );
}

/// Reacts to the buttons that generate the latest reply again and edit the latest message.
pub fn connect(window: &AppWindow, conversing: Conversing) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let shared: Conversing = conversing.clone();
    window.on_edit_message(move || {
        if let Some(window) = window_handle.upgrade()
            && !window.get_busy()
            && window.get_voice_mode() == VoiceMode::Idle
        {
            edit(&window, &shared);
        }
    });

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
/// it again, with the pictures that were attached to it.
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
    conversing.generate(
        window,
        &mut state,
        again.messages,
        &again.prompt,
        None,
        turn,
    );
}

/// Takes the latest turn off the screen and the conversation and puts its message back in
/// the prompt box, ahead of what was being written, with its attachments. The saved chat
/// keeps the turn until another one ends.
fn edit(window: &AppWindow, conversing: &Conversing) {
    let mut state: MutexGuard<'_, Session> = lock(&conversing.session);
    let Some(taken) = state.conversation.take_back() else {
        return;
    };
    conversing.hush();
    remove_from(window, prompt_row(window, taken.answered));
    let TakenBack {
        prompt, pictures, ..
    } = taken;
    let (text, attached): (String, Vec<Attachment>) = attachments::decompose(&prompt, pictures);
    let draft: SharedString = window.get_prompt();
    let whole: String = if draft.is_empty() {
        text
    } else {
        format!("{text}\n{draft}")
    };
    window.set_prompt(whole.into());
    state.attachments.splice(0..0, attached);
    attach::show(window, &state.attachments);
    offer(window, &state.conversation);
}

/// Row of the message that opened the latest turn, going past those with which the user
/// answered questions during it.
fn prompt_row(window: &AppWindow, answered: usize) -> Option<usize> {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    (0..entries.row_count())
        .rev()
        .filter(|row: &usize| {
            entries
                .row_data(*row)
                .is_some_and(|entry: ChatEntry| matches!(entry.kind, EntryKind::User))
        })
        .nth(answered)
}

/// Removes what follows the prompt of the latest turn.
fn remove_reply(window: &AppWindow, answered: usize) {
    remove_from(
        window,
        prompt_row(window, answered).map(|row: usize| row + 1),
    );
}

/// Removes the messages of the window from `first` to the end.
fn remove_from(window: &AppWindow, first: Option<usize>) {
    if let Some(first) = first {
        while window.get_entries().row_count() > first {
            remove_last_entry(window);
        }
    }
}
