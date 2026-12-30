//! About page of the sidebar: the version of Koi, its models and the computer.

use std::path::Path;

use koi::models::Models;
use koi::system;
use slint::{ComponentHandle, Model, ModelRc, VecModel, Weak};
use tokio::runtime::Handle;

use crate::{AboutKoi, AppWindow, Fact};

/// Model that speaks the replies.
const VOICE_MODEL: &str = "Fun-CosyVoice3-0.5B";

/// Version of Koi as `vyy.MM`, the year and month of the release.
fn version() -> String {
    let year: &str = env!("CARGO_PKG_VERSION_MAJOR");
    let month: &str = env!("CARGO_PKG_VERSION_MINOR");
    format!("v{year}.{month:0>2}")
}

/// Name of the fact that tells the model that chats.
const CONVERSATION_FACT: &str = "Conversation model";

/// Name of the fact that tells the model that uses the tools.
const AGENT_FACT: &str = "Agent model";

/// Name of the fact that tells the context window.
const CONTEXT_FACT: &str = "Context window";

/// Puts the context window in use among the facts of the application.
pub fn show_context_window(window: &AppWindow, tokens: u64) {
    let facts: ModelRc<Fact> = window.global::<AboutKoi>().get_application();
    for row in 0..facts.row_count() {
        if facts
            .row_data(row)
            .is_some_and(|shown: Fact| shown.name == CONTEXT_FACT)
        {
            facts.set_row_data(row, fact(CONTEXT_FACT, &format!("{tokens} tokens")));
        }
    }
}

/// Puts the models in use among the facts of the application.
pub fn show_models(window: &AppWindow, models: &Models) {
    let facts: ModelRc<Fact> = window.global::<AboutKoi>().get_application();
    for row in 0..facts.row_count() {
        let Some(shown) = facts.row_data(row) else {
            continue;
        };
        if shown.name == CONVERSATION_FACT {
            facts.set_row_data(row, fact(CONVERSATION_FACT, &models.conversation));
        } else if shown.name == AGENT_FACT {
            facts.set_row_data(row, fact(AGENT_FACT, &models.agent));
        }
    }
}

/// Fills the facts of the application and reads those of the computer on first request.
pub fn connect(
    window: &AppWindow,
    runtime: Handle,
    model_path: &Path,
    data: &Path,
    workspace: &Path,
    models: &Models,
    context_tokens: u64,
) {
    let whisper: String = model_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let application: Vec<Fact> = vec![
        fact("Koi version", &version()),
        fact("License", "GNU GPL v3"),
        fact(CONVERSATION_FACT, &models.conversation),
        fact(AGENT_FACT, &models.agent),
        fact(CONTEXT_FACT, &format!("{context_tokens} tokens")),
        fact("Speech to text", &format!("Whisper ({whisper})")),
        fact("Voice model", VOICE_MODEL),
        fact("Data folder", &data.display().to_string()),
        fact("Working folder", &workspace.display().to_string()),
    ];
    let about: AboutKoi<'_> = window.global::<AboutKoi>();
    about.set_application(ModelRc::new(VecModel::from(application)));

    let handle: Weak<AppWindow> = window.as_weak();
    about.on_refresh(move || {
        if let Some(window) = handle.upgrade()
            && window.global::<AboutKoi>().get_computer().row_count() == 0
        {
            read_computer(&runtime, handle.clone());
        }
    });
}

/// Asks Windows about the computer in the background and shows the answer.
fn read_computer(runtime: &Handle, handle: Weak<AppWindow>) {
    runtime.spawn_blocking(move || {
        let facts: Vec<(String, String)> = system::describe()
            .unwrap_or_else(|error: String| vec![("System details".to_string(), error)]);
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            let computer: Vec<Fact> = facts
                .iter()
                .map(|(name, value): &(String, String)| fact(name, value))
                .collect();
            window
                .global::<AboutKoi>()
                .set_computer(ModelRc::new(VecModel::from(computer)));
        });
    });
}

/// A named value as the interface understands it.
fn fact(name: &str, value: &str) -> Fact {
    Fact {
        name: name.into(),
        value: value.into(),
    }
}
