//! About page of the sidebar: the version of Koi, its models and the computer.

use std::path::Path;

use koi::agent::{AGENT_MODEL, CONTEXT_TOKENS, CONVERSATION_MODEL};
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

/// Fills the facts of the application and reads those of the computer on first request.
pub fn connect(
    window: &AppWindow,
    runtime: Handle,
    model_path: &Path,
    data: &Path,
    workspace: &Path,
) {
    let whisper: String = model_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let application: Vec<Fact> = vec![
        fact("Koi version", &version()),
        fact("License", "GNU GPL v3"),
        fact("Conversation model", CONVERSATION_MODEL),
        fact("Agent model", AGENT_MODEL),
        fact("Context window", &format!("{CONTEXT_TOKENS} tokens")),
        fact("Speech to text", &format!("Whisper ({whisper})")),
        fact("Voice model", VOICE_MODEL),
        fact("Data folder", &data.display().to_string()),
        fact("Documents folder", &workspace.display().to_string()),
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
