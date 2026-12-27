//! Rumbo desktop application: connects the Slint window to the chat core.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::error::Error;
use std::sync::{Arc, Mutex, MutexGuard};

use rumbo::chat::{self, Conversation, ReplyEvent};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use tokio::runtime::{Handle, Runtime};
use tokio::task::JoinHandle;

slint::include_modules!();

/// State shared between the window callbacks and the reply events.
#[derive(Default)]
struct Session {
    conversation: Conversation,
    turn: u64,
    task: Option<JoinHandle<()>>,
}

/// Opens the window and runs it until the user closes it.
fn main() -> Result<(), Box<dyn Error>> {
    let runtime: Runtime = Runtime::new()?;
    let window: AppWindow = AppWindow::new()?;
    let session: Arc<Mutex<Session>> = Arc::default();
    let entries: ModelRc<ChatEntry> = ModelRc::new(VecModel::<ChatEntry>::default());
    window.set_entries(entries);

    connect_send(&window, session.clone(), runtime.handle().clone());
    connect_stop(&window, session);

    window.run()?;
    Ok(())
}

/// Locks the session, which stays usable even if another holder panicked.
fn lock(session: &Mutex<Session>) -> MutexGuard<'_, Session> {
    session
        .lock()
        .unwrap_or_else(|poisoned: std::sync::PoisonError<_>| poisoned.into_inner())
}

/// Starts a new turn when the user sends a prompt.
fn connect_send(window: &AppWindow, session: Arc<Mutex<Session>>, runtime: Handle) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_send(move || {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let prompt: SharedString = window.get_prompt().trim().into();
        if prompt.is_empty() || window.get_busy() {
            return;
        }

        push_entry(&window, "Tú", prompt.clone(), true);
        push_entry(&window, "Rumbo", SharedString::new(), false);
        window.set_prompt(SharedString::new());
        window.set_error_text(SharedString::new());
        window.set_busy(true);

        let mut state: MutexGuard<'_, Session> = lock(&session);
        state.turn += 1;
        let turn: u64 = state.turn;
        let messages: Vec<_> = state.conversation.begin_turn(&prompt);
        let events_window: Weak<AppWindow> = window_handle.clone();
        let events_session: Arc<Mutex<Session>> = session.clone();

        state.task = Some(
            runtime.spawn(chat::stream_reply(messages, move |event: ReplyEvent| {
                let session: Arc<Mutex<Session>> = events_session.clone();
                let _ = events_window.upgrade_in_event_loop(move |window: AppWindow| {
                    apply_event(&window, &mut lock(&session), turn, event);
                });
            })),
        );
    });
}

/// Cancels the reply in progress when the user presses the stop button.
fn connect_stop(window: &AppWindow, session: Arc<Mutex<Session>>) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_stop(move || {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let mut state: MutexGuard<'_, Session> = lock(&session);
        if let Some(task) = state.task.take() {
            task.abort();
        }
        finish_turn(&window, &mut state);
    });
}

/// Shows a reply event, ignoring those left over from a stopped turn.
fn apply_event(window: &AppWindow, session: &mut Session, turn: u64, event: ReplyEvent) {
    if turn != session.turn || !window.get_busy() {
        return;
    }
    match event {
        ReplyEvent::Chunk(chunk) => {
            session.conversation.append_reply(&chunk);
            append_to_last_entry(window, &chunk);
        }
        ReplyEvent::Finished => finish_turn(window, session),
        ReplyEvent::Failed(message) => {
            let text: String = format!("No se pudo obtener respuesta de Ollama: {message}");
            window.set_error_text(text.into());
            finish_turn(window, session);
        }
    }
}

/// Closes the current turn and lets the user write again.
fn finish_turn(window: &AppWindow, session: &mut Session) {
    session.conversation.end_turn();
    session.task = None;
    window.set_busy(false);
}

/// Adds a message at the end of the conversation shown in the window.
fn push_entry(window: &AppWindow, author: &str, content: SharedString, from_user: bool) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    if let Some(model) = entries.as_any().downcast_ref::<VecModel<ChatEntry>>() {
        model.push(ChatEntry {
            author: author.into(),
            content,
            from_user,
        });
    }
}

/// Appends a fragment to the reply that is being shown.
fn append_to_last_entry(window: &AppWindow, chunk: &str) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    let Some(last_row) = entries.row_count().checked_sub(1) else {
        return;
    };
    if let Some(mut entry) = entries.row_data(last_row) {
        entry.content.push_str(chunk);
        entries.set_row_data(last_row, entry);
    }
}
