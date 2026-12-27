//! Rumbo desktop application: connects the Slint window to the core library.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rumbo::agent::Agent;
use rumbo::audit::AuditLog;
use rumbo::chat::{Conversation, ReplyEvent};
use rumbo::tools::Environment;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

slint::include_modules!();

/// Name shown above the model's replies.
const ASSISTANT_NAME: &str = "Rumbo";

/// State shared between the window callbacks and the reply events.
struct Session {
    conversation: Conversation,
    turn: u64,
    task: Option<JoinHandle<()>>,
    confirmation: Option<oneshot::Sender<bool>>,
}

/// Opens the window and runs it until the user closes it.
fn main() -> Result<(), Box<dyn Error>> {
    let runtime: Runtime = Runtime::new()?;
    let (agent, workspace): (Arc<Agent>, PathBuf) = create_agent()?;
    let session: Arc<Mutex<Session>> = Arc::new(Mutex::new(Session {
        conversation: Conversation::new(&workspace),
        turn: 0,
        task: None,
        confirmation: None,
    }));

    let window: AppWindow = AppWindow::new()?;
    let entries: ModelRc<ChatEntry> = ModelRc::new(VecModel::<ChatEntry>::default());
    window.set_entries(entries);
    connect_send(
        &window,
        session.clone(),
        agent.clone(),
        runtime.handle().clone(),
    );
    connect_stop(&window, session.clone());
    start_server(&window, agent.clone(), runtime.handle());
    connect_answer(&window, session);

    window.show()?;
    window.window().set_maximized(true);
    slint::run_event_loop()?;
    Ok(())
}

/// Starts Ollama in the background and reports a failure in the window.
fn start_server(window: &AppWindow, agent: Arc<Agent>, runtime: &Handle) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    runtime.spawn(async move {
        if let Err(message) = agent.start_server().await {
            let _ = window_handle.upgrade_in_event_loop(move |window: AppWindow| {
                window.set_error_text(message.into());
            });
        }
    });
}

/// Prepares the workspace and data folders and returns the agent with its workspace.
fn create_agent() -> Result<(Arc<Agent>, PathBuf), Box<dyn Error>> {
    let documents: PathBuf = dirs::document_dir().ok_or("Documents folder not found")?;
    let local_data: PathBuf = dirs::data_local_dir().ok_or("local data folder not found")?;
    let workspace: PathBuf = documents.join(ASSISTANT_NAME);
    let data: PathBuf = local_data.join(ASSISTANT_NAME);
    fs::create_dir_all(&workspace)?;
    fs::create_dir_all(&data)?;

    let audit: AuditLog = AuditLog::open(&data.join("audit.db"))?;
    let environment: Environment = Environment {
        workspace: fs::canonicalize(&workspace)?,
        backups: data.join("backups"),
    };
    Ok((Arc::new(Agent::new(environment, audit)), workspace))
}

/// Locks the session, which stays usable even if another holder panicked.
fn lock(session: &Mutex<Session>) -> MutexGuard<'_, Session> {
    session
        .lock()
        .unwrap_or_else(|poisoned: PoisonError<MutexGuard<'_, Session>>| poisoned.into_inner())
}

/// Starts a new turn when the user sends a prompt.
fn connect_send(
    window: &AppWindow,
    session: Arc<Mutex<Session>>,
    agent: Arc<Agent>,
    runtime: Handle,
) {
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
        window.set_prompt(SharedString::new());
        window.set_error_text(SharedString::new());
        window.set_busy(true);

        let mut state: MutexGuard<'_, Session> = lock(&session);
        state.turn += 1;
        let turn: u64 = state.turn;
        let messages: Vec<_> = state.conversation.begin_turn(&prompt);
        let events_window: Weak<AppWindow> = window_handle.clone();
        let events_session: Arc<Mutex<Session>> = session.clone();
        let agent: Arc<Agent> = agent.clone();

        state.task = Some(runtime.spawn(async move {
            let on_event = move |event: ReplyEvent| {
                let session: Arc<Mutex<Session>> = events_session.clone();
                let _ = events_window.upgrade_in_event_loop(move |window: AppWindow| {
                    apply_event(&window, &mut lock(&session), turn, event);
                });
            };
            agent.reply(messages, on_event).await;
        }));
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

/// Delivers the user's decision about the pending tool call.
fn connect_answer(window: &AppWindow, session: Arc<Mutex<Session>>) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_answer(move |approved: bool| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        if let Some(answer) = lock(&session).confirmation.take() {
            let _ = answer.send(approved);
        }
        window.set_confirmation(SharedString::new());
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
            append_reply(window, &chunk);
        }
        ReplyEvent::Activity(text) => push_entry(window, "Herramienta", text.into(), false),
        ReplyEvent::Confirm(request) => {
            session.confirmation = Some(request.answer);
            window.set_confirmation(request.description.into());
        }
        ReplyEvent::Step(messages) => session.conversation.add_step(messages),
        ReplyEvent::Finished => finish_turn(window, session),
        ReplyEvent::Failed(message) => {
            let text: String = format!("No se pudo completar la respuesta: {message}");
            window.set_error_text(text.into());
            finish_turn(window, session);
        }
    }
}

/// Closes the current turn and lets the user write again.
fn finish_turn(window: &AppWindow, session: &mut Session) {
    session.conversation.end_turn();
    session.task = None;
    session.confirmation = None;
    window.set_confirmation(SharedString::new());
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

/// Extends the reply being shown, starting a new one after other kinds of messages.
fn append_reply(window: &AppWindow, chunk: &str) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    let last_row: Option<usize> = entries.row_count().checked_sub(1);
    let last_reply: Option<(usize, ChatEntry)> = last_row
        .and_then(|row: usize| entries.row_data(row).map(|entry: ChatEntry| (row, entry)))
        .filter(|(_, entry): &(usize, ChatEntry)| entry.author == ASSISTANT_NAME);

    match last_reply {
        Some((row, mut entry)) => {
            entry.content.push_str(chunk);
            entries.set_row_data(row, entry);
        }
        None => push_entry(window, ASSISTANT_NAME, chunk.into(), false),
    }
}
