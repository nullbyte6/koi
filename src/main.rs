//! Koi desktop application: connects the Slint window to the core library.

#![windows_subsystem = "windows"]

mod about;
mod appearance;
mod arrange;
mod attach;
mod autostart;
mod box_rows;
mod calendar_page;
mod change_card;
mod chats;
mod cli;
mod command_palette;
mod copy_chat;
mod display;
mod due;
mod find;
mod fish;
mod folder_picker;
mod fonts;
mod fork;
mod gaming;
mod git_helper;
mod grab;
mod grip;
mod header;
mod instance;
mod key_hook;
mod memories;
mod memory_request;
mod mention_box;
mod mini;
mod narrator;
mod notify;
mod own_commands;
mod player_panel;
mod player_rows;
mod progress;
mod rating;
mod read_aloud;
mod reply_format;
mod reply_stamp;
mod retry;
mod ripples;
mod routines_page;
mod screen;
mod screen_edges;
mod setup;
mod shell;
mod sidebar;
mod spotify_panel;
mod summarize;
mod summary_page;
mod tasks_page;
mod themes;
mod thumbnail;
mod training_export;
mod tray;
mod update;
mod vault_panel;
mod voice;
mod welcome;

use std::cell::RefCell;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use grip::Grip;
use koi::action_claims::{LINK_NOTE, asks_for_action, holds_link};
use koi::agent::Agent;
use koi::attachments::{self, Attachment, Content};
use koi::audit::AuditLog;
use koi::catch_up;
use koi::chat::{self, Conversation, ReplyEvent};
use koi::choices;
use koi::folder;
use koi::launch;
use koi::permissions::Approval;
use koi::recall;
use koi::settings::Settings;
use koi::speech::{Speaker, VoiceOutput};
use koi::store::{Memory, Store};
use koi::style::Mode;
use koi::tools::Environment;
use koi::transcribe::Transcriber;
use koi::user_command;
use ollama_rs::generation::chat::{ChatMessage, MessageRole};
use ollama_rs::generation::images::Image;
use reef_core::{App, install};
use ripples::Ripples;
use sidebar::Folders;
use slint::winit_030::winit::event::WindowEvent as WinitEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::runtime::{Handle, Runtime};
use tokio::sync::oneshot;
use tokio::task::{JoinError, JoinHandle};
use tray_icon::TrayIcon;

slint::include_modules!();

/// Folder in the user's home that holds all the application data.
const DATA_FOLDER: &str = ".koi";

/// Pause between checks of the branch shown below the prompt.
const BRANCH_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// Long-lived parts of the application, created before the window.
struct Application {
    agent: Arc<Agent>,
    store: Arc<Store>,
    workspace: PathBuf,
    folder_error: Option<String>,
    data: PathBuf,
    settings_path: PathBuf,
    model_path: PathBuf,
}

/// A request to remember that is being saved, which ends with the note that was kept.
type Saving = JoinHandle<Result<String, String>>;

/// What a turn needs to reach the model, shared by typed and spoken messages.
#[derive(Clone)]
struct Conversing {
    session: Arc<Mutex<Session>>,
    agent: Arc<Agent>,
    store: Arc<Store>,
    runtime: Handle,
    speaker: Speaker,
}

impl Conversing {
    /// Runtime that runs the background work.
    fn runtime(&self) -> &Handle {
        &self.runtime
    }

    /// Loads the model of the current mode in the background.
    fn load_model(&self) {
        let mode: Mode = lock(&self.session).mode;
        let agent: Arc<Agent> = self.agent.clone();
        self.runtime
            .spawn(async move { agent.load_model(mode).await });
    }

    /// Silences the voice, including the rest of a reply that is still arriving.
    fn hush(&self) {
        self.speaker.stop();
    }

    /// Marks the window busy and returns the number of the new turn.
    fn open_turn(&self, window: &AppWindow) -> u64 {
        window.set_error_text(SharedString::new());
        window.set_busy(true);
        show_options(window, Vec::new());
        vault_panel::ask::dismiss(window);
        let mut state: MutexGuard<'_, Session> = lock(&self.session);
        state.turn += 1;
        state.turn_started = Some(Instant::now());
        state.unshown_reply.clear();
        progress::step(window, "");
        self.speaker.stop();
        state.turn
    }

    /// Sends `prompt` to the model and shows the reply once it has arrived.
    fn reply_to(&self, window: &AppWindow, prompt: &str, turn: u64) {
        self.reply_with_pictures(window, prompt, Vec::new(), turn);
    }

    /// Starts saving the prompt to memory in the background if it asks for that. The
    /// saving goes on even if the reply is stopped.
    fn save_if_asked(&self, prompt: &str, earlier: &[ChatMessage]) -> Option<Saving> {
        let typed: String = attachments::without_contents(prompt).to_string();
        if !memory_request::asks_to_remember(&typed) {
            return None;
        }
        let spoken: Vec<ChatMessage> = earlier
            .iter()
            .filter(|message: &&ChatMessage| {
                matches!(message.role, MessageRole::User | MessageRole::Assistant)
            })
            .cloned()
            .collect();
        let agent: Arc<Agent> = self.agent.clone();
        Some(
            self.runtime
                .spawn(async move { agent.remember_request(&typed, &spoken).await }),
        )
    }

    /// Sends `prompt` and the pictures attached to it to the model.
    fn reply_with_pictures(
        &self,
        window: &AppWindow,
        prompt: &str,
        pictures: Vec<Image>,
        turn: u64,
    ) {
        let now: String = match self.store.now_description() {
            Ok(now) => now,
            Err(error) => format!("unknown ({error})"),
        };
        self.speaker.hear(&attachments::without_contents(prompt));
        let mut state: MutexGuard<'_, Session> = lock(&self.session);
        let saving: Option<Saving> = if window.get_incognito() {
            None
        } else {
            self.save_if_asked(prompt, state.conversation.turns())
        };
        let messages: Vec<ChatMessage> =
            state
                .conversation
                .begin_turn(prompt, &now, saving.is_some(), pictures);
        self.generate(window, &mut state, messages, prompt, saving, turn);
    }

    /// Asks the model to answer `messages`, the last of which holds `prompt`.
    fn generate(
        &self,
        window: &AppWindow,
        state: &mut Session,
        mut messages: Vec<ChatMessage>,
        prompt: &str,
        saving: Option<Saving>,
        turn: u64,
    ) {
        state.wants_options = choices::asks_for_options(&attachments::without_contents(prompt));
        let mut mode: Mode = state.mode;
        if state.wants_options
            && mode != Mode::Conversation
            && let Some(message) = messages.last_mut()
        {
            message.content.push_str(choices::NOTE);
            mode = Mode::Agent;
        }
        if prompt.contains(grab::SELECTION_NAME)
            && let Some(message) = messages.last_mut()
        {
            message.content.push_str(chat::SELECTION_NOTE);
        }
        if holds_link(&attachments::without_contents(prompt))
            && let Some(message) = messages.last_mut()
            && !message.content.contains(LINK_NOTE)
        {
            message.content.push_str(LINK_NOTE);
        }
        if window.get_live() != LiveState::Off
            && let Some(message) = messages.last_mut()
        {
            message.content.push_str(chat::SPOKEN_NOTE);
        }
        if state.routine.is_some()
            && let Some(message) = messages.last_mut()
        {
            message.content.push_str(chat::ROUTINE_NOTE);
        }
        let calculation: bool = chat::holds_calculation(&messages);
        let action: bool = asks_for_action(&attachments::without_contents(prompt));
        if mode == Mode::Automatic && (calculation || action) {
            mode = Mode::Agent;
        }
        if state.fish_memory && !window.get_incognito() {
            self.remind_past_chats(window, state, &mut messages, prompt);
        }
        let events_window: Weak<AppWindow> = window.as_weak();
        let events_session: Arc<Mutex<Session>> = self.session.clone();
        let agent: Arc<Agent> = self.agent.clone();
        let full: bool = agent.is_nearly_full(state.context_tokens);
        let added: &[ChatMessage] = match state.context_tokens {
            0 => &messages,
            _ => &messages[messages.len().saturating_sub(1)..],
        };
        let added_tokens: u64 = fork::estimated_tokens(added);
        grow_context(window, state, added_tokens);
        state.task = Some(self.runtime.spawn(async move {
            let on_event = move |event: ReplyEvent| {
                let session: Arc<Mutex<Session>> = events_session.clone();
                let _ = events_window.upgrade_in_event_loop(move |window: AppWindow| {
                    apply_event(&window, &mut lock(&session), turn, event);
                });
            };
            if let Some(saving) = saving {
                let outcome: Result<String, String> = saving
                    .await
                    .unwrap_or_else(|error: JoinError| Err(error.to_string()));
                on_event(ReplyEvent::Activity(match outcome {
                    Ok(note) => format!("Remember: {note}"),
                    Err(error) => format!("Could not save the memory: {error}"),
                }));
            }
            if full {
                let end: usize = chat::summary_end(&messages).unwrap_or_default();
                messages = agent.compact(messages, end, &on_event).await;
            }
            agent.reply(messages, mode, calculation, on_event).await;
        }));
    }

    /// Tells the model about the other chats of the folder, only in the messages of this
    /// request, so that nothing of them is saved with the chat.
    fn remind_past_chats(
        &self,
        window: &AppWindow,
        state: &Session,
        messages: &mut [ChatMessage],
        prompt: &str,
    ) {
        match self
            .store
            .chats_in(&state.keeper.folder, state.home_folder, state.chat)
        {
            Ok(chats) => recall::remind(messages, &chats, prompt),
            Err(error) => {
                window.set_error_text(format!("Could not recall earlier chats: {error}").into());
            }
        }
    }
}

/// State shared between the window callbacks and the reply events.
struct Session {
    conversation: Conversation,
    turn: u64,
    task: Option<JoinHandle<()>>,
    confirmation: Option<oneshot::Sender<Approval>>,
    question: Option<oneshot::Sender<String>>,
    wants_options: bool,
    chat: Option<i64>,
    keeper: chats::Keeper,
    mode: Mode,
    attachments: Vec<Attachment>,
    selection_source: i32,
    context_tokens: u64,
    unshown_reply: String,
    fish_memory: bool,
    home_folder: bool,
    last_turn: Option<Instant>,
    routine: Option<String>,
    turn_started: Option<Instant>,
}

/// Koi as Reef needs to know it to install and update it.
const APP: App = App {
    name: env!("REEF_NAME"),
    executable: env!("REEF_EXECUTABLE"),
    repository: env!("REEF_REPOSITORY"),
};

/// Gives the window the icon drawn when the application was compiled.
fn show_app_icon(window: &AppWindow) {
    let drawing: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.svg"));
    if let Ok(icon) = slint::Image::load_from_svg_data(drawing) {
        window.set_app_icon(icon);
    }
}

/// Runs Koi until the user quits, with its window open unless it starts in the background.
fn main() -> Result<(), Box<dyn Error>> {
    unsafe { install::remove_download(&APP) };
    let (request, background): (cli::Request, bool) = match cli::parse(std::env::args_os().skip(1))
    {
        cli::Command::Open {
            request,
            background,
        } => (request, background),
        cli::Command::Print(text) => {
            cli::print(&text);
            return Ok(());
        }
        cli::Command::Reject(message) => {
            cli::print(&format!("koi: {message}\nTry koi --help"));
            std::process::exit(2);
        }
    };
    if install::hand_over(&APP) {
        return Ok(());
    }
    if install::is_installed(&APP)
        && autostart::is_enabled()
        && let Err(error) = autostart::set_enabled(true)
    {
        eprintln!("Koi could not start with Windows from its new place: {error}");
    }
    let runtime: Runtime = Runtime::new()?;
    let pipe: Option<NamedPipeServer> = match runtime.block_on(instance::claim(&request)) {
        instance::Claim::Only(server) => Some(server),
        instance::Claim::HandedOver => return Ok(()),
        instance::Claim::Unknown => None,
    };
    let Application {
        agent,
        store,
        workspace,
        folder_error,
        data,
        settings_path,
        model_path,
    } = create_application(request.folder.clone())?;
    let cache: PathBuf = apps_cache(&data);
    runtime.spawn_blocking(move || launch::refresh_programs(&cache));
    let pinned: Vec<Memory> = store.pinned_memories()?;
    let settings: Settings = Settings::load(&settings_path);
    let mut conversation: Conversation = Conversation::new(&workspace, &pinned);
    conversation.set_style(settings.style());
    conversation.set_instructions(&settings.instructions);
    conversation.set_nickname(&settings.nickname);
    agent.set_automatic(settings.automatic_permissions);
    agent.set_models(settings.models());
    agent.set_context(settings.context_tokens);
    agent.set_idle_minutes(u64::from(settings.idle_minutes.unsigned_abs()));
    let folder: String = recall::folder_key(&workspace);
    let session: Arc<Mutex<Session>> = Arc::new(Mutex::new(Session {
        conversation,
        turn: 0,
        task: None,
        confirmation: None,
        question: None,
        wants_options: false,
        chat: None,
        keeper: chats::Keeper {
            store: store.clone(),
            agent: agent.clone(),
            runtime: runtime.handle().clone(),
            folder: folder.clone(),
        },
        mode: settings.mode,
        attachments: Vec::new(),
        selection_source: 0,
        context_tokens: 0,
        unshown_reply: String::new(),
        fish_memory: settings.fish_memory,
        home_folder: dirs::home_dir()
            .is_some_and(|home: PathBuf| recall::folder_key(&home).eq_ignore_ascii_case(&folder)),
        last_turn: None,
        routine: None,
        turn_started: None,
    }));

    let window: AppWindow = AppWindow::new()?;
    let entries: ModelRc<ChatEntry> = ModelRc::new(VecModel::<ChatEntry>::default());
    window.set_entries(entries);
    window.global::<Markdown>().on_parse(reply_format::parse);
    window.global::<Charts>().on_draw(reply_format::redraw);
    connect_forms(&window);
    if let Some(message) = folder_error {
        window.set_error_text(message.into());
    }
    let _branch: Timer = show_folder(&window, workspace.clone());
    let conversing: Conversing = Conversing {
        session: session.clone(),
        agent: agent.clone(),
        store: store.clone(),
        runtime: runtime.handle().clone(),
        speaker: Speaker::start(VoiceOutput {
            voice: settings.voice.clone(),
            level: settings.voice_level(),
        }),
    };
    let settings: Rc<RefCell<Settings>> = Rc::new(RefCell::new(settings));
    about::connect(
        &window,
        runtime.handle().clone(),
        &model_path,
        &data,
        &workspace,
        &settings.borrow().models(),
        settings.borrow().context_tokens,
    );
    memories::connect(&window, conversing.clone(), workspace.clone());
    chats::connect(&window, conversing.clone(), workspace.clone());
    narrator::connect(&window, settings.clone(), conversing.speaker.clone());
    screen::connect(&window, runtime.handle().clone(), data.clone());
    arrange::connect(
        &window,
        data.join("json").join("layout.json"),
        settings.clone(),
        settings_path.clone(),
    );
    let setup_context: setup::Context = setup::Context {
        runtime: runtime.handle().clone(),
        data: data.clone(),
        agent: agent.clone(),
        settings: settings.clone(),
        settings_path: settings_path.clone(),
    };
    let data_folder: PathBuf = data.clone();
    let project_file: PathBuf = data.join("json").join(catch_up::PROJECT_FILE);
    let folders: Folders = Folders {
        data,
        workspace: workspace.clone(),
    };
    sidebar::connect(
        &window,
        settings.clone(),
        settings_path.clone(),
        folders,
        conversing.clone(),
    );
    setup::connect(&window, setup_context);
    show_app_icon(&window);
    let _header: Timer = header::connect(&window, data_folder.join("facts.txt"));
    if let Err(error) = notify::register(&data_folder) {
        window.set_error_text(format!("Could not set up the notifications: {error}").into());
    }
    command_palette::connect(
        &window,
        command_palette::Context {
            store: store.clone(),
            data: data_folder,
            workspace: workspace.clone(),
            conversing: conversing.clone(),
            settings: settings.clone(),
        },
    );
    attach::connect(&window, conversing.clone(), workspace.clone());
    folder_picker::connect(&window, workspace.clone());
    fork::connect(&window, conversing.clone(), workspace.clone());
    calendar_page::connect(&window, store.clone());
    summary_page::connect(
        &window,
        summary_page::Context {
            store: store.clone(),
            agent: agent.clone(),
            runtime: runtime.handle().clone(),
            workspace: workspace.clone(),
            project_file: project_file.clone(),
            settings: settings.clone(),
            settings_path: settings_path.clone(),
        },
    );
    player_panel::connect(&window);
    spotify_panel::connect(&window, runtime.handle().clone());
    let _routines: Timer = routines_page::connect(&window, conversing.clone());
    let _gaming: Timer = gaming::watch(
        &window,
        agent.clone(),
        settings.clone(),
        runtime.handle().clone(),
    );
    let _git: Timer = git_helper::connect(
        &window,
        conversing.clone(),
        workspace.clone(),
        project_file.clone(),
        settings.clone(),
    );
    reef_core::update::remove_replaced();
    let _updates: Timer = update::connect(&window, workspace.clone());
    let _welcome: Timer =
        welcome::connect(&window, conversing.clone(), workspace.clone(), project_file);
    mention_box::connect(&window, &workspace);
    connect_send(
        &window,
        conversing.clone(),
        workspace.clone(),
        settings.clone(),
    );
    own_commands::connect(
        &window,
        conversing.clone(),
        workspace.clone(),
        settings.clone(),
    );
    retry::connect(&window, conversing.clone());
    summarize::connect(&window, conversing.clone());
    rating::connect(&window, conversing.clone());
    copy_chat::connect(&window);
    find::connect(&window);
    grab::connect(&window, conversing.clone());
    let _reading: Timer = read_aloud::connect(&window, conversing.speaker.clone());
    connect_stop(&window, conversing.clone());
    let speaker: Speaker = conversing.speaker.clone();
    mini::connect(&window, settings.clone())?;
    let _tray: Option<TrayIcon> = tray::connect(&window);
    let _vault: Option<Timer> = vault_panel::connect(&window);
    appearance::dress(&window);
    if let Some(server) = pipe {
        instance::serve(&window, server, runtime.handle(), workspace.clone());
    }
    let _listener: Timer =
        voice::connect(&window, conversing, Arc::new(Transcriber::new(model_path)));
    due::watch(&window, store, runtime.handle());
    start_server(&window, agent.clone(), runtime.handle());
    connect_answer(&window, session.clone());
    connect_choose(&window, session);

    if !background || _tray.is_none() || request.acts() {
        let setup: Setup<'_> = window.global::<Setup>();
        setup.set_splash(!setup.get_active());
        window.show()?;
    }
    let ripples: Ripples = Ripples::default();
    let grip: Grip = Grip::default();
    place_window(
        &window,
        settings.clone(),
        settings_path,
        ripples.clone(),
        grip.clone(),
    )?;
    let _fish: Timer = fish::animate(&window, speaker, ripples, grip, settings);
    let requested: Weak<AppWindow> = window.as_weak();
    Timer::single_shot(Duration::ZERO, move || {
        if let Some(window) = requested.upgrade() {
            cli::run(&window, &request);
        }
    });
    slint::run_event_loop_until_quit()?;
    vault_panel::forget_copies();
    Ok(())
}

/// Maximizes the window once it first opens and keeps its zoom, which the user changes
/// from the keyboard.
fn place_window(
    window: &AppWindow,
    settings: Rc<RefCell<Settings>>,
    settings_path: PathBuf,
    ripples: Ripples,
    grip: Grip,
) -> Result<(), Box<dyn Error>> {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let zoomed: Rc<RefCell<Settings>> = settings.clone();
    window.on_zoom(move |direction: i32| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let mut settings: std::cell::RefMut<'_, Settings> = zoomed.borrow_mut();
        settings.step_zoom(direction);
        display::apply_zoom(window.window(), settings.zoom);
        if let Err(error) = settings.save(&settings_path) {
            window.set_error_text(format!("Could not save the zoom level: {error}").into());
        }
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    slint::spawn_local(async move {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        if let Err(error) = display::open_maximized(window.window()).await {
            window.set_error_text(format!("Could not maximize the window: {error}").into());
        }
        display::apply_zoom(window.window(), settings.borrow().zoom);
        appearance::dress(&window);
        watch_window_events(&window, settings, ripples, grip);
    })?;
    Ok(())
}

/// Applies the zoom again after a monitor change resets the scale of the window, ends the
/// arranging when the window loses the focus, as the release of Alt is then lost, follows
/// the light or dark mode of Windows, reads the fonts folder again on focus, attaches the
/// files dropped on it and lets the mouse disturb the water and grab the koi.
fn watch_window_events(
    window: &AppWindow,
    settings: Rc<RefCell<Settings>>,
    ripples: Ripples,
    grip: Grip,
) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window
        .window()
        .on_winit_window_event(move |_: &slint::Window, event: &WinitEvent| {
            if matches!(event, WinitEvent::Focused(true))
                && let Some(window) = window_handle.upgrade()
            {
                appearance::dress(&window);
            }
            if matches!(event, WinitEvent::Focused(false))
                && let Some(window) = window_handle.upgrade()
            {
                window.global::<Desk>().invoke_stop();
            }
            if matches!(event, WinitEvent::ScaleFactorChanged { .. }) {
                let window_handle: Weak<AppWindow> = window_handle.clone();
                let settings: Rc<RefCell<Settings>> = settings.clone();
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(window) = window_handle.upgrade() {
                        display::apply_zoom(window.window(), settings.borrow().zoom);
                    }
                });
            }
            if let Some(window) = window_handle.upgrade() {
                if matches!(event, WinitEvent::ThemeChanged(_)) {
                    appearance::follow_windows(&window);
                }
                if matches!(event, WinitEvent::Focused(true)) {
                    appearance::dress(&window);
                    window.global::<Preferences>().invoke_refresh_fonts();
                }
                if let WinitEvent::DroppedFile(path) = event {
                    window.invoke_drop_file(path.to_string_lossy().as_ref().into());
                }
                ripples.follow(&window, event);
                let scale: f32 = window.window().scale_factor();
                let on_top: bool = window.get_koi_surface() >= 0.5;
                if !window.global::<Setup>().get_active() && grip.follow(event, scale, on_top) {
                    return EventResult::PreventDefault;
                }
            }
            EventResult::Propagate
        });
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

/// File that remembers where the programs, folders and files to open are.
fn apps_cache(data: &Path) -> PathBuf {
    data.join("json").join("apps.json")
}

/// Shows the folder Koi works in and keeps its branch up to date while the timer lives.
fn show_folder(window: &AppWindow, workspace: PathBuf) -> Timer {
    window.set_folder(folder::name(&workspace).into());
    show_branch(window, &workspace);
    let window_handle: Weak<AppWindow> = window.as_weak();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, BRANCH_CHECK_INTERVAL, move || {
        if let Some(window) = window_handle.upgrade() {
            show_branch(&window, &workspace);
        }
    });
    timer
}

/// Shows the branch checked out in the folder, or none outside a repository.
fn show_branch(window: &AppWindow, workspace: &Path) {
    window.set_branch(folder::branch(workspace).unwrap_or_default().into());
}

/// Prepares the data folders, chooses the folder to work in and opens the databases.
fn create_application(argument: Option<PathBuf>) -> Result<Application, Box<dyn Error>> {
    let home: PathBuf = dirs::home_dir().ok_or("home folder not found")?;
    let (workspace, folder_error): (PathBuf, Option<String>) = match folder::opened(argument, &home)
    {
        Ok(workspace) => (workspace, None),
        Err(message) => (home.clone(), Some(message)),
    };
    let data: PathBuf = home.join(DATA_FOLDER);
    let databases: PathBuf = data.join("db");
    let logs: PathBuf = data.join("log");
    fs::create_dir_all(&databases)?;
    fs::create_dir_all(&logs)?;
    let project_file: PathBuf = data.join("json").join(catch_up::PROJECT_FILE);
    if let Err(error) = catch_up::remember_project(&workspace, &project_file) {
        eprintln!("Could not remember the project: {error}");
    }

    let audit: Arc<AuditLog> = Arc::new(AuditLog::open(&logs.join("audit.sqlite3"))?);
    let store: Arc<Store> = Arc::new(Store::open(&databases.join("memory.sqlite3"))?);
    let environment: Environment = Environment {
        workspace: fs::canonicalize(&workspace)?,
        backups: data.join("backups"),
        apps_cache: apps_cache(&data),
        store: store.clone(),
        audit,
    };
    Ok(Application {
        agent: Arc::new(Agent::new(environment)),
        store,
        workspace,
        folder_error,
        settings_path: data.join("json").join("config.json"),
        model_path: data.join("models").join("ggml-small.bin"),
        data,
    })
}

/// Locks the session, which stays usable even if another holder panicked.
fn lock(session: &Mutex<Session>) -> MutexGuard<'_, Session> {
    session
        .lock()
        .unwrap_or_else(|poisoned: PoisonError<MutexGuard<'_, Session>>| poisoned.into_inner())
}

/// Starts a new turn when the user sends a prompt, or runs the command it calls.
fn connect_send(
    window: &AppWindow,
    conversing: Conversing,
    workspace: PathBuf,
    settings: Rc<RefCell<Settings>>,
) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_send(move || {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let mut prompt: SharedString = window.get_prompt().trim().into();
        if !prompt.is_empty() && answer_question(&window, &mut lock(&conversing.session), &prompt) {
            window.set_prompt(SharedString::new());
            return;
        }
        if window.get_busy() || window.get_voice_mode() != VoiceMode::Idle {
            return;
        }
        let action: Option<String> = user_command::typed(&settings.borrow().commands, &prompt);
        if let Some(action) = action {
            if user_command::shell(&action).is_some() {
                window.set_prompt(SharedString::new());
                own_commands::run(&window, &conversing, &workspace, &action);
                return;
            }
            prompt = action.into();
        }
        let mut attached: Vec<Attachment> =
            std::mem::take(&mut lock(&conversing.session).attachments);
        mention_box::attach(&prompt, &workspace, &mut attached);
        if prompt.is_empty() && attached.is_empty() {
            return;
        }

        let pictures: Vec<slint::Image> = attached.iter().filter_map(attach::preview).collect();
        let holds_selection: bool = attached
            .iter()
            .any(|attachment: &Attachment| attachment.name == grab::SELECTION_NAME);
        push_message(
            &window,
            EntryKind::User,
            shown_message(&prompt, &attached),
            pictures,
        );
        if holds_selection {
            mark_selection_source(&window, lock(&conversing.session).selection_source);
        }
        window.set_prompt(SharedString::new());
        attach::show(&window, &[]);
        if !attached.is_empty() {
            conversing.agent.set_tainted(true);
        }
        let turn: u64 = conversing.open_turn(&window);
        let (text, pictures): (String, Vec<Image>) = attachments::compose(&prompt, attached);
        conversing.reply_with_pictures(&window, &text, pictures, turn);
    });
}

/// The message as the conversation shows it: the text and the names of its files that are
/// not pictures, which are shown as thumbnails instead.
fn shown_message(prompt: &str, attached: &[Attachment]) -> SharedString {
    let names: Vec<&str> = attached
        .iter()
        .filter(|attachment: &&Attachment| matches!(attachment.content, Content::Text(_)))
        .map(|attachment: &Attachment| attachment.name.as_str())
        .collect();
    if names.is_empty() {
        prompt.into()
    } else if prompt.is_empty() {
        format!("+ {}", names.join(", ")).into()
    } else {
        format!("{prompt}\n\n+ {}", names.join(", ")).into()
    }
}

/// Cancels the reply in progress when the user presses the stop button.
fn connect_stop(window: &AppWindow, conversing: Conversing) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_stop(move || {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        conversing.hush();
        let mut state: MutexGuard<'_, Session> = lock(&conversing.session);
        if let Some(task) = state.task.take() {
            task.abort();
        }
        finish_turn(&window, &mut state);
    });
}

/// Delivers the user's decision about the pending tool call.
fn connect_answer(window: &AppWindow, session: Arc<Mutex<Session>>) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let answered: Arc<Mutex<Session>> = session.clone();
    window.on_answer(move |approved: bool| {
        let approval: Approval = if approved {
            Approval::Allow
        } else {
            Approval::Deny
        };
        if let Some(window) = window_handle.upgrade() {
            deliver_approval(&window, &answered, approval);
        }
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_isolate(move || {
        if let Some(window) = window_handle.upgrade() {
            deliver_approval(&window, &session, Approval::Isolate);
        }
    });
}

/// Sends the decision to the call that waits for it and hides the card.
fn deliver_approval(window: &AppWindow, session: &Mutex<Session>, approval: Approval) {
    if let Some(answer) = lock(session).confirmation.take() {
        let _ = answer.send(approval);
    }
    show_confirmation(window, "");
}

/// Delivers the option that the user pressed.
fn connect_choose(window: &AppWindow, session: Arc<Mutex<Session>>) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_choose(move |option: SharedString| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let answered: bool = answer_question(&window, &mut lock(&session), &option);
        if !answered && !window.get_busy() {
            send_option(&window, option);
        }
    });
}

/// Draws the forms of the replies again and sends what their buttons say, as an option that
/// was pressed.
fn connect_forms(window: &AppWindow) {
    window
        .global::<Forms>()
        .on_change(reply_format::change_form);
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.global::<Forms>().on_send(move |form: Form| {
        if let Some(window) = window_handle.upgrade()
            && let Some(message) = reply_format::form_message(&form)
        {
            window.invoke_choose(message.into());
        }
    });
}

/// Sends an option that a finished reply wrote as the next message, keeping what was being
/// written in the prompt.
fn send_option(window: &AppWindow, option: SharedString) {
    let draft: SharedString = window.get_prompt();
    window.set_prompt(option);
    window.invoke_send();
    window.set_prompt(draft);
}

/// The options that the reply on screen wrote out instead of asking with buttons.
fn written_options(window: &AppWindow, asked: bool) -> Vec<String> {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    (0..entries.row_count())
        .rev()
        .filter_map(|row: usize| entries.row_data(row))
        .find(|entry: &ChatEntry| entry.kind != EntryKind::Result)
        .filter(|entry: &ChatEntry| entry.kind == EntryKind::Assistant)
        .map(|entry: ChatEntry| choices::written_in(&entry.content, asked))
        .unwrap_or_default()
}

/// Answers the question that is waiting, showing the answer in the chat, and tells whether
/// there was one.
fn answer_question(window: &AppWindow, session: &mut Session, reply: &str) -> bool {
    let Some(answer) = session.question.take() else {
        return false;
    };
    push_entry(window, EntryKind::User, reply.into());
    show_options(window, Vec::new());
    let _ = answer.send(reply.to_string());
    true
}

/// Shows the buttons of a question, or hides them if there are none.
fn show_options(window: &AppWindow, options: Vec<String>) {
    let options: Vec<SharedString> = options.into_iter().map(SharedString::from).collect();
    window.set_question_options(ModelRc::new(VecModel::from(options)));
}

/// Shows a reply event, ignoring those left over from a stopped turn.
fn apply_event(window: &AppWindow, session: &mut Session, turn: u64, event: ReplyEvent) {
    if let ReplyEvent::StepAside(aside) = event {
        window.invoke_step_aside(aside);
        return;
    }
    if turn != session.turn || !window.get_busy() {
        return;
    }
    match event {
        ReplyEvent::Chunk(chunk) => {
            session.conversation.append_reply(&chunk);
            session.unshown_reply.push_str(&chunk);
            progress::write(window);
            grow_context(window, session, 1);
            window.invoke_reply_chunk(chunk.into());
        }
        ReplyEvent::Thinking => {
            progress::think(window);
            grow_context(window, session, 1);
        }
        ReplyEvent::Activity(text) => {
            reveal_reply(window, session);
            progress::step(window, &text);
            push_step(window, text.into());
        }
        ReplyEvent::QueryResult(tables) => {
            reveal_reply(window, session);
            push_entry(window, EntryKind::Result, tables.into());
        }
        ReplyEvent::Confirm(request) => {
            reveal_reply(window, session);
            session.confirmation = Some(request.answer);
            window.set_can_isolate(request.shares_folder.is_some());
            window.set_shares_folder(request.shares_folder.unwrap_or(false));
            show_confirmation(window, &request.description);
            if session.routine.is_some() {
                announce(window, "Koi asks for permission", &request.description);
            }
        }
        ReplyEvent::Ask(request) => {
            if session.routine.is_some() {
                announce(window, "Koi has a question", &request.question.text);
            }
            window.invoke_reply_chunk(format!("{}\n", request.question.text).into());
            reveal_reply(window, session);
            push_entry(window, EntryKind::Assistant, request.question.text.into());
            animate_last_entry(window);
            show_options(window, request.question.options);
            session.question = Some(request.answer);
        }
        ReplyEvent::Vault(request) => {
            reveal_reply(window, session);
            if session.routine.is_some() {
                announce(window, "Koi has a question", &request.query);
            }
            vault_panel::ask::ask(window, request);
        }
        ReplyEvent::Screen(change) => screen::present(window, change),
        ReplyEvent::StepAside(_) => {}
        ReplyEvent::ContextUsed(tokens) => {
            session.context_tokens = tokens;
            show_context(window, tokens, session.keeper.agent.context_tokens());
        }
        ReplyEvent::Step(messages) => {
            reveal_reply(window, session);
            let results: u64 = messages.get(1..).map_or(0, fork::estimated_tokens);
            grow_context(window, session, results);
            session.conversation.add_step(messages);
        }
        ReplyEvent::Summarized { end, summary } => {
            session.conversation.compact(end, summary);
            session.context_tokens = fork::estimated_tokens(session.conversation.turns());
            show_context(
                window,
                session.context_tokens,
                session.keeper.agent.context_tokens(),
            );
        }
        ReplyEvent::SummaryDone => summarize::finish(window, session),
        ReplyEvent::Discarded => discard_reply(window, session),
        ReplyEvent::HandOver => {
            discard_reply(window, session);
            push_step(window, "Switched to agent mode".into());
        }
        ReplyEvent::Finished => {
            reveal_reply(window, session);
            let options: Vec<String> = written_options(window, session.wants_options);
            if let Some(routine) = &session.routine {
                announce(window, "Routine finished", &reply_or(window, routine));
            }
            finish_turn(window, session);
            show_options(window, options);
            window.global::<Calendar>().invoke_refresh();
        }
        ReplyEvent::Failed(message) => {
            let text: String = format!("Could not complete the reply: {message}");
            if let Some(routine) = &session.routine {
                announce(window, "Routine failed", routine);
            }
            window.set_error_text(text.into());
            finish_turn(window, session);
        }
    }
}

/// Shows a notification, reporting in the window if it could not.
fn announce(window: &AppWindow, title: &str, text: &str) {
    if let Err(message) = notify::show(title, text) {
        window.set_error_text(message.into());
    }
}

/// The reply at the end of the conversation, or `otherwise` if there is none.
fn reply_or(window: &AppWindow, otherwise: &str) -> String {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    entries
        .row_count()
        .checked_sub(1)
        .and_then(|row: usize| entries.row_data(row))
        .filter(|entry: &ChatEntry| entry.kind == EntryKind::Assistant)
        .map_or_else(
            || otherwise.to_string(),
            |entry: ChatEntry| entry.content.into(),
        )
}

/// Takes back what has arrived of the reply in progress.
fn discard_reply(window: &AppWindow, session: &mut Session) {
    window.invoke_reply_discarded();
    session.conversation.discard_reply();
    session.unshown_reply.clear();
}

/// Shows the part of the reply that has been accepted, whole and with its arrival animated.
fn reveal_reply(window: &AppWindow, session: &mut Session) {
    let reply: String = std::mem::take(&mut session.unshown_reply);
    if reply.is_empty() {
        return;
    }
    append_reply(window, &reply);
    animate_last_entry(window);
}

/// Makes the last message of the conversation grow into place.
fn animate_last_entry(window: &AppWindow) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    if let Some(row) = entries.row_count().checked_sub(1)
        && let Some(mut entry) = entries.row_data(row)
    {
        entry.arriving = true;
        entries.set_row_data(row, entry);
    }
}

/// Closes the current turn and lets the user write again.
fn finish_turn(window: &AppWindow, session: &mut Session) {
    reveal_reply(window, session);
    session.conversation.end_turn();
    if let Some(started) = session.turn_started.take() {
        reply_stamp::stamp(window, started, &session.keeper.agent.take_changes());
    }
    retry::offer(window, &session.conversation);
    session.keeper.keep(
        window,
        &mut session.chat,
        &session.conversation,
        session.context_tokens,
    );
    session.task = None;
    session.confirmation = None;
    session.question = None;
    show_options(window, Vec::new());
    session.last_turn = Some(Instant::now());
    session.routine = None;
    show_confirmation(window, "");
    vault_panel::ask::cancel(window);
    window.set_busy(false);
}

/// Adds an estimate of what the reply in progress takes of the context, which the model
/// corrects with the real figure when each request ends.
fn grow_context(window: &AppWindow, session: &mut Session, tokens: u64) {
    session.context_tokens += tokens;
    show_context(
        window,
        session.context_tokens,
        session.keeper.agent.context_tokens(),
    );
}

/// Shows how much of the context of the model the chat takes.
fn show_context(window: &AppWindow, tokens: u64, capacity: u64) {
    window.set_context_used(tokens as f32 / capacity as f32);
}

/// Shows the approval card for a description, or hides it if the description is empty.
///
/// The first paragraph names the action; the rest, if any, is shown word for word.
fn show_confirmation(window: &AppWindow, description: &str) {
    let (action, detail): (&str, &str) =
        description.split_once("\n\n").unwrap_or((description, ""));
    window.set_confirmation_action(action.into());
    window.set_confirmation(detail.into());
}

/// Adds what a tool does to the conversation, together with the steps right before it.
fn push_step(window: &AppWindow, step: SharedString) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    let previous: Option<ChatEntry> = entries
        .row_count()
        .checked_sub(1)
        .and_then(|row: usize| entries.row_data(row))
        .filter(|entry: &ChatEntry| entry.kind == EntryKind::Tool);
    let shown: SharedString = progress::summary(&step).into();
    if let Some(mut entry) = previous
        && let Some(steps) = entry
            .steps
            .as_any()
            .downcast_ref::<VecModel<SharedString>>()
    {
        steps.push(step);
        entry.content = shown;
        entries.set_row_data(entries.row_count() - 1, entry);
    } else if let Some(model) = entries.as_any().downcast_ref::<VecModel<ChatEntry>>() {
        model.push(ChatEntry {
            kind: EntryKind::Tool,
            content: shown,
            steps: ModelRc::new(VecModel::from(vec![step])),
            ..ChatEntry::default()
        });
    }
}

/// Adds a message at the end of the conversation shown in the window.
fn push_entry(window: &AppWindow, kind: EntryKind, content: SharedString) {
    push_message(window, kind, content, Vec::new());
}

/// Adds a message and the thumbnails of its pictures at the end of the conversation.
fn push_message(
    window: &AppWindow,
    kind: EntryKind,
    content: SharedString,
    pictures: Vec<slint::Image>,
) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    if let Some(model) = entries.as_any().downcast_ref::<VecModel<ChatEntry>>() {
        let time: SharedString = if kind == EntryKind::User {
            reply_stamp::clock_time().into()
        } else {
            SharedString::new()
        };
        model.push(ChatEntry {
            kind,
            content,
            time,
            pictures: ModelRc::new(VecModel::from(pictures)),
            ..ChatEntry::default()
        });
    }
}

/// Notes on the last message the window whose selection it asks about, so that the replies
/// from then on can be put back there.
fn mark_selection_source(window: &AppWindow, source: i32) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    if let Some(row) = entries.row_count().checked_sub(1)
        && let Some(mut entry) = entries.row_data(row)
    {
        entry.source_window = source;
        entries.set_row_data(row, entry);
    }
}

/// Removes the last message of the conversation shown in the window.
fn remove_last_entry(window: &AppWindow) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    if let Some(model) = entries.as_any().downcast_ref::<VecModel<ChatEntry>>()
        && let Some(last) = model.row_count().checked_sub(1)
    {
        model.remove(last);
    }
}

/// Extends the reply being shown, starting a new one after other kinds of messages.
fn append_reply(window: &AppWindow, chunk: &str) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    let last_row: Option<usize> = entries.row_count().checked_sub(1);
    let last_reply: Option<(usize, ChatEntry)> = last_row
        .and_then(|row: usize| entries.row_data(row).map(|entry: ChatEntry| (row, entry)))
        .filter(|(_, entry): &(usize, ChatEntry)| entry.kind == EntryKind::Assistant);

    match last_reply {
        Some((row, mut entry)) => {
            entry.content.push_str(chunk);
            entries.set_row_data(row, entry);
        }
        None => push_entry(window, EntryKind::Assistant, chunk.into()),
    }
}
