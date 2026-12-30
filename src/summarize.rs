//! Summarizes the chat on screen when the user asks for it, to free its context.

use std::sync::{Arc, MutexGuard};

use koi::chat::{self, ReplyEvent};
use ollama_rs::generation::chat::ChatMessage;
use slint::{ComponentHandle, Weak};

use crate::{AppWindow, Conversing, Session, VoiceMode, apply_event, lock, retry};

/// Summarizes the chat on screen when the user presses the button.
pub fn connect(window: &AppWindow, conversing: Conversing) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_summarize(move || {
        if let Some(window) = window_handle.upgrade()
            && !window.get_busy()
            && window.get_voice_mode() == VoiceMode::Idle
        {
            summarize(&window, &conversing);
        }
    });
}

/// Replaces the older messages of the conversation with a summary in the background. The
/// messages on screen stay. A chat of a single turn is summarized whole.
fn summarize(window: &AppWindow, conversing: &Conversing) {
    let turn: u64 = conversing.open_turn(window);
    let mut state: MutexGuard<'_, Session> = lock(&conversing.session);
    state.turn_started = None;
    let messages: Vec<ChatMessage> = state.conversation.messages().to_vec();
    let end: usize = chat::summary_end(&messages).unwrap_or(messages.len());
    let events_window: Weak<AppWindow> = window.as_weak();
    let events_conversing: Conversing = conversing.clone();
    let agent: Arc<koi::agent::Agent> = conversing.agent.clone();
    state.task = Some(conversing.runtime().spawn(async move {
        let on_event = move |event: ReplyEvent| {
            let conversing: Conversing = events_conversing.clone();
            let _ = events_window.upgrade_in_event_loop(move |window: AppWindow| {
                apply_event(&window, &mut lock(&conversing.session), turn, event);
            });
        };
        agent.compact(messages, end, &on_event).await;
        on_event(ReplyEvent::SummaryDone);
    }));
}

/// Saves the summarized chat and lets the user write again.
pub fn finish(window: &AppWindow, session: &mut Session) {
    session.task = None;
    retry::offer(window, &session.conversation);
    session.keeper.keep(
        window,
        &mut session.chat,
        &session.conversation,
        session.context_tokens,
    );
    window.set_busy(false);
}
