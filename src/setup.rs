//! Screen of the first start, which installs what is missing: Ollama, the models that
//! answer and what the voice needs. It asks where to put the large parts, and each step is
//! left out when it is already done.

use std::cell::RefCell;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koi::agent::Agent;
use koi::model_download::{self, ModelFile, Progress};
use koi::models::{self, Models};
use koi::settings::Settings;
use koi::{server, voice_server, voice_setup};
use rfd::{AsyncFileDialog, FileHandle};
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING;

use crate::{AppWindow, ModelChoice, Preferences, Setup, SetupStage};

/// Pause between updates of the progress on screen.
const UPDATE_INTERVAL: Duration = Duration::from_millis(200);

/// Bytes in the gigabyte that the screen counts in.
const GIGABYTE: f64 = 1_000_000_000.0;

/// What the setup works with.
pub struct Context {
    pub runtime: Handle,
    pub data: PathBuf,
    pub agent: Arc<Agent>,
    pub settings: Rc<RefCell<Settings>>,
    pub settings_path: PathBuf,
}

/// Folders that the user chose for what is about to be installed.
struct Chosen {
    ollama: PathBuf,
    models: PathBuf,
    voice: PathBuf,
}

/// The setup and the step that is running in the background.
struct Flow {
    context: Context,
    task: RefCell<Option<JoinHandle<()>>>,
}

/// How a step running in the background ended.
enum Outcome {
    /// The models in use are not installed, so the user has to choose; holds those that are.
    ChooseModels(Vec<String>),
    /// Nothing is left to install.
    Done,
}

/// Shows the screen if something is missing, and otherwise starts the voice.
pub fn connect(window: &AppWindow, context: Context) {
    let has_ollama: bool = server::available();
    let first_start: bool = !has_ollama || !context.settings_path.is_file();
    let incomplete: bool = !model_download::missing(&context.data).is_empty();
    let flow: Rc<Flow> = Rc::new(Flow {
        context,
        task: RefCell::new(None),
    });
    connect_callbacks(window, &flow);
    let setup: Setup<'_> = window.global::<Setup>();
    setup.set_ask_nickname(flow.context.settings.borrow().nickname.is_empty());
    if first_start {
        setup.set_stage(SetupStage::Welcome);
        setup.set_active(true);
    } else {
        setup.set_active(incomplete);
        start(window, &flow);
    }
}

/// Answers the buttons of the screen.
fn connect_callbacks(window: &AppWindow, flow: &Rc<Flow>) {
    let setup: Setup<'_> = window.global::<Setup>();
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Flow> = flow.clone();
    setup.on_begin(move || {
        if let Some(window) = handle.upgrade() {
            start(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Flow> = flow.clone();
    setup.on_confirm_folders(move || {
        if let Some(window) = handle.upgrade() {
            prepare(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    setup.on_choose_folder(move |which: i32| {
        if let Some(window) = handle.upgrade() {
            choose_folder(&window, which);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    setup.on_choose(move |index: i32, chosen: bool| {
        if let Some(window) = handle.upgrade() {
            let choices: ModelRc<ModelChoice> = window.global::<Setup>().get_choices();
            let row: usize = usize::try_from(index).unwrap_or_default();
            if let Some(mut choice) = choices.row_data(row) {
                choice.chosen = chosen;
                choices.set_row_data(row, choice);
            }
            let any: bool = choices.iter().any(|choice: ModelChoice| choice.chosen);
            window.global::<Setup>().set_any_chosen(any);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Flow> = flow.clone();
    setup.on_confirm(move || {
        if let Some(window) = handle.upgrade() {
            download_models(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Flow> = flow.clone();
    setup.on_use_models(move |conversation: SharedString, agent: SharedString| {
        if let Some(window) = handle.upgrade() {
            use_models(&window, &shared.context, conversation.into(), agent.into());
        }
    });

    setup.on_warn(play_warning_sound);

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Flow> = flow.clone();
    setup.on_skip(move || {
        if let Some(task) = shared.task.take() {
            task.abort();
        }
        if let Some(window) = handle.upgrade() {
            window.global::<Setup>().invoke_finish();
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Flow> = flow.clone();
    setup.on_finish(move || {
        if let Some(window) = handle.upgrade() {
            finish(&window, &shared.context);
        }
    });
}

/// Plays the sound that Windows uses for warnings.
fn play_warning_sound() {
    let _ = unsafe { MessageBeep(MB_ICONWARNING) };
}

/// Asks for folders if something large is about to be installed and has no place yet, and
/// otherwise goes on with the installation.
fn start(window: &AppWindow, flow: &Rc<Flow>) {
    let data: &Path = &flow.context.data;
    let ask_ollama: bool = !server::available();
    let ask_voice: bool = !model_download::missing(data).is_empty()
        && ["models", "venv"]
            .iter()
            .any(|name: &&str| !data.join(name).exists());
    let setup: Setup<'_> = window.global::<Setup>();
    setup.set_ask_ollama(ask_ollama);
    setup.set_ask_voice(ask_voice);
    if ask_ollama || ask_voice {
        setup.set_stage(SetupStage::Folders);
        setup.set_active(true);
    } else {
        prepare(window, flow);
    }
}

/// Opens the dialog that chooses one of the folders: Ollama, its models or the voice.
/// Koi takes a folder of its own inside the chosen one.
fn choose_folder(window: &AppWindow, which: i32) {
    let dialog =
        window
            .window()
            .with_winit_window(|parent: &slint::winit_030::winit::window::Window| {
                Box::pin(AsyncFileDialog::new().set_parent(parent).pick_folder())
                    as std::pin::Pin<Box<dyn Future<Output = Option<FileHandle>>>>
            });
    let Some(dialog) = dialog else {
        return;
    };
    let handle: Weak<AppWindow> = window.as_weak();
    let spawned: Result<slint::JoinHandle<()>, slint::EventLoopError> =
        slint::spawn_local(async move {
            let (Some(picked), Some(window)) = (dialog.await, handle.upgrade()) else {
                return;
            };
            let setup: Setup<'_> = window.global::<Setup>();
            let inside = |name: &str| -> SharedString {
                picked.path().join(name).display().to_string().into()
            };
            match which {
                0 => setup.set_ollama_folder(inside("Ollama")),
                1 => setup.set_models_folder(inside("OllamaModels")),
                _ => setup.set_voice_folder(inside("KoiVoice")),
            }
        });
    if let Err(error) = spawned {
        window.set_error_text(format!("Could not open the folder dialog: {error}").into());
    }
}

/// Installs Ollama if it is missing, asks for the models if those in use are missing and
/// otherwise downloads the voice.
fn prepare(window: &AppWindow, flow: &Rc<Flow>) {
    let handle: Weak<AppWindow> = window.as_weak();
    let data: PathBuf = flow.context.data.clone();
    let agent: Arc<Agent> = flow.context.agent.clone();
    let chosen: Models = flow.context.settings.borrow().models();
    let setup: Setup<'_> = window.global::<Setup>();
    let folders: Chosen = Chosen {
        ollama: PathBuf::from(setup.get_ollama_folder().as_str()),
        models: PathBuf::from(setup.get_models_folder().as_str()),
        voice: PathBuf::from(setup.get_voice_folder().as_str()),
    };
    setup.set_stage(SetupStage::Checking);
    run(window, flow, async move {
        if !folders.voice.as_os_str().is_empty() {
            voice_setup::keep_in(&data, &folders.voice)?;
        }
        if !server::available() {
            install_ollama(&handle, &folders).await?;
        }
        agent.start_server().await?;
        let installed: Vec<String> = models::installed().await?;
        if !installed.contains(&chosen.conversation) || !installed.contains(&chosen.agent) {
            return Ok(Outcome::ChooseModels(installed));
        }
        install_voice(&handle, &data, &folders.voice).await?;
        Ok(Outcome::Done)
    });
}

/// Downloads the chosen models and the voice. The smallest chosen model chats and the
/// largest one is the agent.
fn download_models(window: &AppWindow, flow: &Rc<Flow>) {
    let choices: Vec<ModelChoice> = window
        .global::<Setup>()
        .get_choices()
        .iter()
        .filter(|choice: &ModelChoice| choice.chosen)
        .collect();
    let (Some(first), Some(last)) = (choices.first(), choices.last()) else {
        return;
    };
    let conversation: SharedString = first.name.clone();
    let agent: SharedString = last.name.clone();
    let wanted: Vec<String> = choices
        .iter()
        .filter(|choice: &&ModelChoice| !choice.installed)
        .map(|choice: &ModelChoice| choice.name.to_string())
        .collect();
    let total: u64 = models::CATALOG
        .iter()
        .filter(|(name, _): &&(&str, u64)| wanted.iter().any(|model: &String| model == name))
        .map(|(_, size): &(&str, u64)| size)
        .sum();

    let handle: Weak<AppWindow> = window.as_weak();
    let data: PathBuf = flow.context.data.clone();
    let voice: PathBuf = PathBuf::from(window.global::<Setup>().get_voice_folder().as_str());
    run(window, flow, async move {
        show_stage(&handle, SetupStage::Pulling);
        let mut progress: Reporter = Reporter::new(handle.clone());
        models::pull(&wanted, |name: &str, downloaded: u64| {
            progress.report(name, downloaded.min(total), total);
        })
        .await?;
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            window
                .global::<Setup>()
                .invoke_use_models(conversation, agent);
        });
        install_voice(&handle, &data, &voice).await?;
        Ok(Outcome::Done)
    });
}

/// Runs a step in the background and shows how it ended. A failure while the screen is
/// hidden is left for the first message to report.
fn run(
    window: &AppWindow,
    flow: &Rc<Flow>,
    step: impl Future<Output = Result<Outcome, String>> + Send + 'static,
) {
    window.global::<Setup>().set_error("".into());
    let handle: Weak<AppWindow> = window.as_weak();
    let task: JoinHandle<()> = flow.context.runtime.spawn(async move {
        let outcome: Result<Outcome, String> = step.await;
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            let setup: Setup<'_> = window.global::<Setup>();
            match outcome {
                Ok(Outcome::ChooseModels(installed)) => show_choices(&setup, &installed),
                Err(error) if setup.get_active() => setup.set_error(error.into()),
                Ok(Outcome::Done) | Err(_) => setup.invoke_finish(),
            }
        });
    });
    flow.task.replace(Some(task));
}

/// Offers the catalog of models with the default ones already chosen.
fn show_choices(setup: &Setup<'_>, installed: &[String]) {
    let choices: Vec<ModelChoice> = models::CATALOG
        .iter()
        .map(|(name, size): &(&str, u64)| {
            let recommended: bool = [
                models::DEFAULT_CONVERSATION_MODEL,
                models::DEFAULT_AGENT_MODEL,
            ]
            .contains(name);
            ModelChoice {
                name: (*name).into(),
                size: gigabytes(*size).into(),
                recommended,
                installed: installed.iter().any(|model: &String| model == name),
                chosen: recommended,
            }
        })
        .collect();
    setup.set_choices(ModelRc::new(VecModel::from(choices)));
    setup.set_any_chosen(true);
    setup.set_stage(SetupStage::Models);
    setup.set_active(true);
}

/// Saves the models that were chosen and puts them to use.
fn use_models(window: &AppWindow, context: &Context, conversation: String, agent: String) {
    let mut settings: std::cell::RefMut<'_, Settings> = context.settings.borrow_mut();
    settings.conversation_model = conversation;
    settings.agent_model = agent;
    let chosen: Models = settings.models();
    drop(settings);
    crate::about::show_models(window, &chosen);
    context.agent.set_models(chosen);
    window.global::<Preferences>().invoke_refresh_models();
}

/// Closes the screen, remembers that the first start is over and starts the voice.
fn finish(window: &AppWindow, context: &Context) {
    let setup: Setup<'_> = window.global::<Setup>();
    if setup.get_active() {
        setup.set_active(false);
        window.invoke_focus_prompt();
    }
    if !context.settings_path.is_file()
        && let Err(error) = context.settings.borrow().save(&context.settings_path)
    {
        window.set_error_text(format!("Could not save the settings: {error}").into());
    }
    window.global::<Preferences>().invoke_refresh_models();
    if let Err(message) =
        voice_setup::update(&context.data).and_then(|()| voice_server::start(&context.data))
    {
        window.set_error_text(message.into());
    }
}

/// Downloads the installer of Ollama and runs it.
async fn install_ollama(handle: &Weak<AppWindow>, folders: &Chosen) -> Result<(), String> {
    show_stage(handle, SetupStage::Ollama);
    let installer: ModelFile = model_download::ollama_installer(&folders.ollama).await?;
    if !installer.path().is_file() {
        download(handle, std::slice::from_ref(&installer)).await?;
    }
    show_stage(handle, SetupStage::Installing);
    server::install(installer.path(), &folders.ollama, &folders.models).await?;
    let _ = tokio::fs::remove_file(installer.path()).await;
    Ok(())
}

/// Downloads the models of the voice that are not there yet and installs its environment.
async fn install_voice(handle: &Weak<AppWindow>, data: &Path, folder: &Path) -> Result<(), String> {
    let files: Vec<ModelFile> = model_download::missing(data);
    if !files.is_empty() {
        show_stage(handle, SetupStage::Voice);
        download(handle, &files).await?;
    }
    if voice_setup::ready(data) {
        return Ok(());
    }
    show_stage(handle, SetupStage::Environment);
    let python_folder: Option<PathBuf> =
        (!folder.as_os_str().is_empty()).then(|| folder.join("Python"));
    let mut reporter: Reporter = Reporter::new(handle.clone());
    voice_setup::install(data, python_folder, |line: &str| reporter.line(line)).await
}

/// Downloads the files and shows how far it has got.
async fn download(handle: &Weak<AppWindow>, files: &[ModelFile]) -> Result<(), String> {
    let mut reporter: Reporter = Reporter::new(handle.clone());
    model_download::download(files, |progress: Progress<'_>| {
        reporter.report(progress.file, progress.downloaded, progress.total);
    })
    .await
}

/// Moves the screen to a step, with its progress empty.
fn show_stage(handle: &Weak<AppWindow>, stage: SetupStage) {
    let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
        let setup: Setup<'_> = window.global::<Setup>();
        setup.set_file("".into());
        setup.set_fraction(0.0);
        setup.set_total("".into());
        setup.set_stage(stage);
        setup.set_active(true);
    });
}

/// Puts the progress of a download on the screen, at a pace that the eye can follow.
struct Reporter {
    handle: Weak<AppWindow>,
    updated: Option<Instant>,
}

impl Reporter {
    /// A reporter that has not shown anything yet.
    fn new(handle: Weak<AppWindow>) -> Self {
        Self {
            handle,
            updated: None,
        }
    }

    /// Shows how much of `total` is downloaded, unless it was shown a moment ago.
    fn report(&mut self, file: &str, downloaded: u64, total: u64) {
        let due: bool = self
            .updated
            .is_none_or(|updated: Instant| updated.elapsed() >= UPDATE_INTERVAL);
        if !due && downloaded != total {
            return;
        }
        self.updated = Some(Instant::now());
        let file: String = file.to_string();
        let _ = self.handle.upgrade_in_event_loop(move |window: AppWindow| {
            let setup: Setup<'_> = window.global::<Setup>();
            setup.set_file(file.into());
            setup.set_fraction((downloaded as f64 / total.max(1) as f64) as f32);
            setup.set_downloaded(gigabytes(downloaded).into());
            setup.set_total(gigabytes(total).into());
        });
    }
}

impl Reporter {
    /// Shows a line that an installation printed, unless one was shown a moment ago.
    fn line(&mut self, line: &str) {
        let due: bool = self
            .updated
            .is_none_or(|updated: Instant| updated.elapsed() >= UPDATE_INTERVAL);
        if !due {
            return;
        }
        self.updated = Some(Instant::now());
        let line: String = line.to_string();
        let _ = self.handle.upgrade_in_event_loop(move |window: AppWindow| {
            window.global::<Setup>().set_file(line.into());
        });
    }
}

/// A number of bytes in gigabytes with one decimal.
fn gigabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / GIGABYTE)
}
