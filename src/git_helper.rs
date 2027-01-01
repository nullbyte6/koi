//! Offers to commit and push the work of the project once it has settled, or when asked.

use std::cell::RefCell;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use koi::git::{self, State};
use koi::settings::Settings;
use koi::{catch_up, folder, oxide};
use slint::{ComponentHandle, SharedString, Timer, TimerMode, Weak};

use crate::{
    AppWindow, Conversing, EntryKind, Git, GitAction, GitOffer, Summary, VoiceMode, notify,
    push_entry, tray,
};

/// Time between looks at the repository.
const CHECK_INTERVAL: Duration = Duration::from_secs(60);

/// Most changed files that the card names.
const NAMED_FILES: usize = 4;

/// Windows process creation flag that gives a program its own console window.
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// The offer on screen and the last one that was turned down.
#[derive(Default)]
struct Offer {
    root: PathBuf,
    staged: bool,
    fingerprint: String,
    dismissed: String,
    checking: bool,
}

/// What the helper works with besides the window.
#[derive(Clone)]
struct Helper {
    conversing: Conversing,
    workspace: PathBuf,
    project_file: PathBuf,
    offer: Arc<Mutex<Offer>>,
}

impl Helper {
    /// Locks the offer, which stays usable even if another holder panicked.
    fn offer(&self) -> MutexGuard<'_, Offer> {
        self.offer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks at the repository and shows what can be offered. When the user did not ask,
    /// only settled work that was not turned down is offered.
    fn check(&self, window: &AppWindow, asked: bool) {
        self.check_in(window, None, asked);
    }

    /// Looks at the repository of the folder, or at that of the project without one.
    fn check_in(&self, window: &AppWindow, folder: Option<PathBuf>, asked: bool) {
        if std::mem::replace(&mut self.offer().checking, true) {
            return;
        }
        let helper: Helper = self.clone();
        let window: Weak<AppWindow> = window.as_weak();
        self.conversing.runtime().spawn(async move {
            if let Err(error) = helper.look(&window, folder, asked).await
                && asked
            {
                report(&window, error);
            }
            helper.offer().checking = false;
        });
    }

    /// Reads the repository, writes the message of the commit and shows the card.
    async fn look(
        &self,
        window: &Weak<AppWindow>,
        folder: Option<PathBuf>,
        asked: bool,
    ) -> Result<(), String> {
        let project: PathBuf = folder
            .or_else(|| catch_up::project(&self.workspace, &self.project_file))
            .ok_or("no git repository to work with")?;
        let state: State = git::state(&project).await?;
        let pushable: bool = state.upstream && state.ahead > 0;
        if state.changes.is_empty() && !pushable {
            return Err("there is nothing to commit or push".to_string());
        }
        let fingerprint: String = state.fingerprint();
        let settled: bool = state.changes.is_empty() || state.is_quiet();
        if !asked && (!settled || self.offer().dismissed == fingerprint) {
            return Ok(());
        }
        let message: String = if state.changes.is_empty() {
            String::new()
        } else {
            let diff: String = git::diff(&state).await?;
            let previous: String = git::subjects(&state.root).await;
            self.conversing
                .agent
                .commit_message(&state.changes, &diff, &previous)
                .await?
        };
        {
            let mut offer: MutexGuard<'_, Offer> = self.offer();
            offer.root = state.root.clone();
            offer.staged = state.staged;
            offer.fingerprint = fingerprint;
        }
        let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
            show(&window, &state, &message);
        });
        Ok(())
    }

    /// Does what the pressed button says.
    fn act(&self, window: &AppWindow, action: GitAction) {
        let (root, staged): (PathBuf, bool) = {
            let offer: MutexGuard<'_, Offer> = self.offer();
            (offer.root.clone(), offer.staged)
        };
        match action {
            GitAction::Dismiss => {
                let mut offer: MutexGuard<'_, Offer> = self.offer();
                offer.dismissed = offer.fingerprint.clone();
                window.global::<Git>().set_offer(GitOffer::None);
            }
            GitAction::OpenOxide => {
                if let Err(error) = open_oxide(&root) {
                    window.set_error_text(format!("Could not open Oxide: {error}").into());
                }
            }
            GitAction::Commit | GitAction::CommitAndPush => {
                let message: String = window.global::<Git>().get_message().trim().to_string();
                if message.is_empty() {
                    window.set_error_text("Write a message for the commit".into());
                    return;
                }
                let then_push: bool = action == GitAction::CommitAndPush;
                let handle: Weak<AppWindow> = window.as_weak();
                self.run(window, root.clone(), async move {
                    let commit: String = git::commit(&root, &message, staged).await?;
                    note(&handle, format!("Committed: {commit}"));
                    if then_push {
                        git::push(&root).await?;
                        note(&handle, "Pushed".to_string());
                    }
                    Ok(())
                });
            }
            GitAction::Push => {
                let handle: Weak<AppWindow> = window.as_weak();
                self.run(window, root.clone(), async move {
                    git::push(&root).await?;
                    note(&handle, "Pushed".to_string());
                    Ok(())
                });
            }
        }
    }

    /// Runs git work away from the window, closing the card when it succeeds. After a
    /// commit that was not pushed, the push is offered.
    fn run(
        &self,
        window: &AppWindow,
        root: PathBuf,
        work: impl Future<Output = Result<(), String>> + Send + 'static,
    ) {
        window.global::<Git>().set_working(true);
        window.set_error_text(SharedString::new());
        let helper: Helper = self.clone();
        let handle: Weak<AppWindow> = window.as_weak();
        self.conversing.runtime().spawn(async move {
            let done: Result<(), String> = work.await;
            let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
                window.global::<Git>().set_working(false);
                match done {
                    Ok(()) => {
                        window.global::<Git>().set_offer(GitOffer::None);
                        window.global::<Summary>().invoke_refresh();
                        helper.check_in(&window, Some(root), false);
                    }
                    Err(error) => window.set_error_text(format!("Git: {error}").into()),
                }
            });
        });
    }
}

/// Puts the offer on the card, and notifies it when Koi is out of sight.
fn show(window: &AppWindow, state: &State, message: &str) {
    let card: Git<'_> = window.global::<Git>();
    let repository: String = folder::name(&state.root);
    let mut files: String = state
        .changes
        .iter()
        .take(NAMED_FILES)
        .map(|change: &String| change.get(3..).unwrap_or(change))
        .collect::<Vec<&str>>()
        .join(", ");
    if state.changes.len() > NAMED_FILES {
        files.push_str(", …");
    }
    card.set_repository(repository.as_str().into());
    card.set_branch(state.branch.as_str().into());
    card.set_files(files.into());
    card.set_changed(i32::try_from(state.changes.len()).unwrap_or(i32::MAX));
    card.set_ahead(i32::try_from(state.ahead).unwrap_or(i32::MAX));
    card.set_upstream(state.upstream);
    card.set_oxide(oxide::program().is_some());
    card.set_message(message.into());
    card.set_offer(if state.changes.is_empty() {
        GitOffer::Push
    } else {
        GitOffer::Commit
    });
    if tray::is_hidden(window) {
        let text: &str = if message.is_empty() {
            "Commits to push"
        } else {
            message
        };
        if let Err(error) = notify::show(&format!("Koi · {repository}"), text) {
            window.set_error_text(error.into());
        }
    }
}

/// Adds a line about what was done to the conversation on screen.
fn note(window: &Weak<AppWindow>, line: String) {
    let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
        push_entry(&window, EntryKind::Tool, line.into());
    });
}

/// Shows why nothing could be offered.
fn report(window: &Weak<AppWindow>, error: String) {
    let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
        window.set_error_text(format!("Git: {error}").into());
    });
}

/// Opens Oxide on the repository, in a console of its own.
fn open_oxide(root: &Path) -> std::io::Result<()> {
    let program: PathBuf = oxide::program().ok_or(std::io::ErrorKind::NotFound)?;
    Command::new(program)
        .arg(root)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_: std::process::Child| ())
}

/// Connects the buttons of the card and looks at the project every so often, while the
/// returned timer lives.
pub fn connect(
    window: &AppWindow,
    conversing: Conversing,
    workspace: PathBuf,
    project_file: PathBuf,
    settings: Rc<RefCell<Settings>>,
) -> Timer {
    let helper: Helper = Helper {
        conversing,
        workspace,
        project_file,
        offer: Arc::default(),
    };
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Helper = helper.clone();
    window.global::<Git>().on_act(move |action: GitAction| {
        if let Some(window) = handle.upgrade() {
            shared.act(&window, action);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Helper = helper.clone();
    window.global::<Git>().on_check(move |root: SharedString| {
        if let Some(window) = handle.upgrade() {
            push_entry(&window, EntryKind::Tool, "Looking at the repository".into());
            shared.check_in(&window, Some(PathBuf::from(root.as_str())), true);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Helper = helper.clone();
    window.on_check_git(move || {
        if let Some(window) = handle.upgrade() {
            push_entry(&window, EntryKind::Tool, "Looking at the repository".into());
            shared.check(&window, true);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, CHECK_INTERVAL, move || {
        if let Some(window) = handle.upgrade()
            && settings.borrow().git_suggestions
            && !window.get_busy()
            && window.get_voice_mode() == VoiceMode::Idle
            && window.global::<Git>().get_offer() == GitOffer::None
        {
            helper.check(&window, false);
        }
    });
    timer
}
