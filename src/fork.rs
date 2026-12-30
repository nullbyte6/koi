//! Continues a chat that is running out of context in a new one without its heavy parts.

use std::path::{Path, PathBuf};
use std::sync::MutexGuard;

use koi::attachments::Attachment;
use ollama_rs::generation::chat::ChatMessage;
use slint::{ComponentHandle, Model, SharedString, Weak};

use crate::{
    AppWindow, ChatEntry, Conversing, EntryKind, Session, VoiceMode, attach, chats, lock,
    push_entry, push_message, show_context,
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

/// Forks the chat on screen when the user presses the button. The model is not asked, so it
/// is immediate.
pub fn connect(window: &AppWindow, conversing: Conversing, folder: PathBuf) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_fork(move || {
        if let Some(window) = window_handle.upgrade()
            && !window.get_busy()
            && window.get_voice_mode() == VoiceMode::Idle
        {
            fork(&window, &conversing, &folder);
        }
    });
}

/// Replaces the chat on screen with a new one that keeps what was said. The earlier chat
/// stays in the history, and the new one keeps its attachments, the text being written and
/// whether it read external content.
fn fork(window: &AppWindow, conversing: &Conversing, folder: &Path) {
    let said: Vec<ChatEntry> = window
        .get_entries()
        .iter()
        .filter(|entry: &ChatEntry| matches!(entry.kind, EntryKind::User | EntryKind::Assistant))
        .collect();
    let carried: Vec<ChatMessage> = lock(&conversing.session).conversation.carried_over();
    let tainted: bool = conversing.agent.is_tainted();
    let attachments: Vec<Attachment> = std::mem::take(&mut lock(&conversing.session).attachments);
    let prompt: SharedString = window.get_prompt();
    chats::clear(window, conversing, folder);

    for entry in said {
        push_message(
            window,
            entry.kind,
            entry.content,
            entry.pictures.iter().collect(),
        );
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
