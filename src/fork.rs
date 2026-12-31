//! Continues a chat in a new one without its heavy parts, whole when it is running out of
//! context or up to one of its messages.

use std::path::{Path, PathBuf};
use std::sync::MutexGuard;

use koi::attachments::Attachment;
use koi::chat;
use ollama_rs::generation::chat::ChatMessage;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};

use crate::{
    AppWindow, ChatEntry, Conversing, EntryKind, Session, VoiceMode, attach, chats, lock,
    push_entry, show_context,
};

/// Rough number of characters in a token, to estimate the context before the next reply.
const CHARS_PER_TOKEN: usize = 4;

/// Estimates the tokens that the messages take.
pub fn estimated_tokens(messages: &[ChatMessage]) -> u64 {
    let characters: usize = messages
        .iter()
        .map(|message: &ChatMessage| message.content.len())
        .sum();
    (characters / CHARS_PER_TOKEN) as u64
}

/// Forks the chat on screen when the user presses a button: the whole of it or up to a
/// message. The model is not asked, so it is immediate.
pub fn connect(window: &AppWindow, conversing: Conversing, folder: PathBuf) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let shared: Conversing = conversing.clone();
    let workspace: PathBuf = folder.clone();
    window.on_fork(move || {
        if let Some(window) = window_handle.upgrade()
            && is_free(&window)
        {
            fork_whole(&window, &shared, &workspace);
        }
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_fork_from(move |row: i32| {
        if let Some(window) = window_handle.upgrade()
            && let Ok(row) = usize::try_from(row)
            && is_free(&window)
        {
            fork_from(&window, &conversing, &folder, row);
        }
    });
}

/// Whether nothing is being answered or recorded.
fn is_free(window: &AppWindow) -> bool {
    !window.get_busy() && window.get_voice_mode() == VoiceMode::Idle
}

/// The messages on screen that a fork keeps showing.
fn said(entries: impl Iterator<Item = ChatEntry>) -> Vec<ChatEntry> {
    entries
        .filter(|entry: &ChatEntry| matches!(entry.kind, EntryKind::User | EntryKind::Assistant))
        .collect()
}

/// Replaces the chat on screen with a new one that keeps what was said and what was being
/// written.
fn fork_whole(window: &AppWindow, conversing: &Conversing, folder: &Path) {
    let kept: Vec<ChatEntry> = said(window.get_entries().iter());
    let carried: Vec<ChatMessage> = lock(&conversing.session).conversation.carried_over();
    let prompt: SharedString = window.get_prompt();
    replace(window, conversing, folder, kept, carried, prompt);
}

/// Replaces the chat on screen with a new one that ends at the message of `row`. A message
/// of the user is left out and put in the prompt box instead, to be sent again or changed.
fn fork_from(window: &AppWindow, conversing: &Conversing, folder: &Path, row: usize) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    let Some(chosen) = entries.row_data(row) else {
        return;
    };
    let asked: bool = chosen.kind == EntryKind::User;
    let end: usize = if asked { row } else { row + 1 };
    let kept: Vec<ChatEntry> = said(entries.iter().take(end));
    let spoken: Vec<ChatMessage> = kept
        .iter()
        .map(|entry: &ChatEntry| match entry.kind {
            EntryKind::User => ChatMessage::user(entry.content.to_string()),
            _ => ChatMessage::assistant(entry.content.to_string()),
        })
        .collect();
    let prompt: SharedString = if asked {
        chosen.content
    } else {
        window.get_prompt()
    };
    replace(
        window,
        conversing,
        folder,
        kept,
        chat::carried(&spoken),
        prompt,
    );
}

/// Starts a new chat that shows `kept` and tells the model `carried`. The earlier chat
/// stays in the history, and the new one keeps its attachments and whether it read
/// external content.
fn replace(
    window: &AppWindow,
    conversing: &Conversing,
    folder: &Path,
    kept: Vec<ChatEntry>,
    carried: Vec<ChatMessage>,
    prompt: SharedString,
) {
    let tainted: bool = conversing.agent.is_tainted();
    let attachments: Vec<Attachment> = std::mem::take(&mut lock(&conversing.session).attachments);
    chats::clear(window, conversing, folder);

    let entries: ModelRc<ChatEntry> = window.get_entries();
    if let Some(model) = entries.as_any().downcast_ref::<VecModel<ChatEntry>>() {
        model.extend(kept);
    }
    push_entry(
        window,
        EntryKind::Tool,
        "Forked: attached files and tool results were left behind".into(),
    );
    window.set_prompt(prompt);
    conversing.agent.set_tainted(tainted);

    let mut state: MutexGuard<'_, Session> = lock(&conversing.session);
    let session: &mut Session = &mut state;
    session.context_tokens = estimated_tokens(&carried);
    session.conversation.resume(carried);
    session.attachments = attachments;
    attach::show(window, &session.attachments);
    show_context(
        window,
        session.context_tokens,
        conversing.agent.context_tokens(),
    );
    session.keeper.keep(
        window,
        &mut session.chat,
        &session.conversation,
        session.context_tokens,
    );
}
