//! Screen of the first start, which installs what is missing: Ollama, the models that
//! answer and the models of the voice. Each step is left out when it is already done.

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
use koi::{server, voice_server};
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
    let incomplete: bool = first_start || !model_download::missing(&context.data).is_empty();
    let flow: Rc<Flow> = Rc::new(Flow {
        context,
        task: RefCell::new(None),
    });
    connect_callbacks(window, &flow);
    let setup: Setup<'_> = window.global::<Setup>();
    if first_start {
        setup.set_stage(SetupStage::Welcome);
        setup.set_active(true);
    } else {
        setup.set_active(incomplete);
        prepare(window, &flow);
    }
}

/// Answers the buttons of the screen.
fn connect_callbacks(window: &AppWindow, flow: &Rc<Flow>) {
    let setup: Setup<'_> = window.global::<Setup>();
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Flow> = flow.clone();
    setup.on_begin(move || {
        if let Some(window) = handle.upgrade() {
            prepare(&window, &shared);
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

/// Installs Ollama if it is missing, asks for the models if those in use are missing and
/// otherwise downloads the voice.
fn prepare(window: &AppWindow, flow: &Rc<Flow>) {
    let handle: Weak<AppWindow> = window.as_weak();
    let data: PathBuf = flow.context.data.clone();
    let agent: Arc<Agent> = flow.context.agent.clone();
    let chosen: Models = flow.context.settings.borrow().models();
    window.global::<Setup>().set_stage(SetupStage::Checking);
    run(window, flow, async move {
        if !server::available() {
            install_ollama(&handle, &data).await?;
        }
        agent.start_server().await?;
        let installed: Vec<String> = models::installed().await?;
        if !installed.contains(&chosen.conversation) || !installed.contains(&chosen.agent) {
            return Ok(Outcome::ChooseModels(installed));
        }
        download_voice(&handle, &data).await?;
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
        download_voice(&handle, &data).await?;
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
    if let Err(message) = voice_server::start(&context.data) {
        window.set_error_text(message.into());
    }
}

/// Downloads the installer of Ollama and runs it.
async fn install_ollama(handle: &Weak<AppWindow>, data: &Path) -> Result<(), String> {
    show_stage(handle, SetupStage::Ollama);
    let installer: ModelFile = model_download::ollama_installer(data).await?;
    if !installer.path().is_file() {
        download(handle, std::slice::from_ref(&installer)).await?;
    }
    show_stage(handle, SetupStage::Installing);
    server::install(installer.path()).await?;
    let _ = tokio::fs::remove_file(installer.path()).await;
    Ok(())
}

/// Downloads the models of the voice that are not there yet.
async fn download_voice(handle: &Weak<AppWindow>, data: &Path) -> Result<(), String> {
    let files: Vec<ModelFile> = model_download::missing(data);
    if files.is_empty() {
        return Ok(());
    }
    show_stage(handle, SetupStage::Voice);
    download(handle, &files).await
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

/// A number of bytes in gigabytes with one decimal.
fn gigabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / GIGABYTE)
}
