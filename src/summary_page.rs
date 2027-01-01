//! Summary page of the sidebar: fills its panels and remembers which are open.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use koi::agent::Agent;
use koi::audit::Call;
use koi::folder;
use koi::settings::Settings;
use koi::store::Store;
use koi::summary::{self, Activity, DueItem, Repository};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use tokio::runtime::Handle;

use crate::{AppWindow, CallRow, DayBar, DueRow, RepositoryRow, Summary};

/// Days of activity shown.
const ACTIVITY_DAYS: u32 = 7;

/// Most calls listed.
const LISTED_CALLS: usize = 15;

/// Most characters shown of what a call was asked and of what it answered.
const DETAIL_CHARS: usize = 300;

/// What the page reads from and where it remembers its panels.
pub struct Context {
    pub store: Arc<Store>,
    pub agent: Arc<Agent>,
    pub runtime: Handle,
    pub workspace: PathBuf,
    pub project_file: PathBuf,
    pub settings: Rc<RefCell<Settings>>,
    pub settings_path: PathBuf,
}

impl Context {
    /// Shows what is due at once and the repositories when git has looked at them.
    fn refresh(&self, window: &AppWindow) {
        let page: Summary<'_> = window.global::<Summary>();
        match summary::due_today(&self.store) {
            Ok(items) => {
                let rows: Vec<DueRow> = items.iter().map(due_row).collect();
                page.set_due(ModelRc::new(VecModel::from(rows)));
            }
            Err(error) => window.set_error_text(format!("Could not sum up: {error}").into()),
        }
        match self.agent.activity(ACTIVITY_DAYS) {
            Ok(activity) => show_activity(&page, &activity),
            Err(error) => window.set_error_text(format!("Could not sum up: {error}").into()),
        }
        page.set_loading(true);
        let store: Arc<Store> = self.store.clone();
        let workspace: PathBuf = self.workspace.clone();
        let project_file: PathBuf = self.project_file.clone();
        let handle: Weak<AppWindow> = window.as_weak();
        self.runtime.spawn(async move {
            let found: Result<Vec<Repository>, String> =
                summary::repositories(&store, &workspace, &project_file).await;
            let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
                let page: Summary<'_> = window.global::<Summary>();
                page.set_loading(false);
                match found {
                    Ok(repositories) => {
                        let rows: Vec<RepositoryRow> =
                            repositories.iter().map(repository_row).collect();
                        page.set_repositories(ModelRc::new(VecModel::from(rows)));
                    }
                    Err(error) => {
                        window.set_error_text(format!("Could not sum up: {error}").into());
                    }
                }
            });
        });
    }

    /// Opens or closes panels as `change` says, and saves the choice.
    fn choose(&self, window: &AppWindow, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings.borrow_mut());
        self.show_panels(window);
        if let Err(error) = self.settings.borrow().save(&self.settings_path) {
            window.set_error_text(format!("Could not save the settings: {error}").into());
        }
    }

    /// Tells the page which panels are open.
    fn show_panels(&self, window: &AppWindow) {
        let settings: std::cell::Ref<'_, Settings> = self.settings.borrow();
        let page: Summary<'_> = window.global::<Summary>();
        page.set_show_due(settings.summary_today);
        page.set_show_repositories(settings.summary_repositories);
        page.set_show_activity(settings.summary_activity);
    }
}

/// Reacts to the controls of the summary page.
pub fn connect(window: &AppWindow, context: Context) {
    let context: Rc<Context> = Rc::new(context);
    context.show_panels(window);
    let page: Summary<'_> = window.global::<Summary>();

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Context> = context.clone();
    page.on_refresh(move || {
        if let Some(window) = handle.upgrade() {
            shared.refresh(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Context> = context.clone();
    page.on_toggle_due(move || {
        if let Some(window) = handle.upgrade() {
            shared.choose(&window, |settings: &mut Settings| {
                settings.summary_today = !settings.summary_today;
            });
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Context> = context.clone();
    page.on_toggle_activity(move || {
        if let Some(window) = handle.upgrade() {
            shared.choose(&window, |settings: &mut Settings| {
                settings.summary_activity = !settings.summary_activity;
            });
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    page.on_toggle_repositories(move || {
        if let Some(window) = handle.upgrade() {
            context.choose(&window, |settings: &mut Settings| {
                settings.summary_repositories = !settings.summary_repositories;
            });
        }
    });
}

/// Draws the bars of each day and lists the latest calls.
fn show_activity(page: &Summary<'_>, activity: &Activity) {
    let busiest: usize = activity
        .days
        .iter()
        .map(|(_, count): &(String, usize)| *count)
        .max()
        .unwrap_or_default()
        .max(1);
    let days: Vec<DayBar> = activity
        .days
        .iter()
        .map(|(day, count): &(String, usize)| DayBar {
            label: day.get(8..).unwrap_or(day).into(),
            count: i32::try_from(*count).unwrap_or(i32::MAX),
            share: *count as f32 / busiest as f32,
        })
        .collect();
    let calls: Vec<CallRow> = activity
        .calls
        .iter()
        .take(LISTED_CALLS)
        .map(call_row)
        .collect();
    page.set_total(i32::try_from(activity.calls.len()).unwrap_or(i32::MAX));
    page.set_days(ModelRc::new(VecModel::from(days)));
    page.set_calls(ModelRc::new(VecModel::from(calls)));
}

/// A call as the interface understands it, with its date as month and day.
fn call_row(call: &Call) -> CallRow {
    let shortened = |text: &str| -> String { text.chars().take(DETAIL_CHARS).collect::<String>() };
    CallRow {
        time: call.time.get(5..).unwrap_or(&call.time).into(),
        tool: call.tool.as_str().into(),
        decision: call.decision.as_str().into(),
        detail: format!(
            "{}\n{}",
            shortened(&call.arguments),
            shortened(&call.result)
        )
        .into(),
    }
}

/// A due thing as the interface understands it.
fn due_row(item: &DueItem) -> DueRow {
    DueRow {
        title: item.title.as_str().into(),
        when: item.when.as_str().into(),
    }
}

/// A repository as the interface understands it.
fn repository_row(repository: &Repository) -> RepositoryRow {
    let mut row: RepositoryRow = RepositoryRow {
        path: repository.root.display().to_string().into(),
        name: folder::name(&repository.root).into(),
        ..RepositoryRow::default()
    };
    match &repository.state {
        Ok(state) => {
            row.branch = state.branch.as_str().into();
            row.changed = i32::try_from(state.changes.len()).unwrap_or(i32::MAX);
            if state.upstream {
                row.ahead = i32::try_from(state.ahead).unwrap_or(i32::MAX);
            }
        }
        Err(error) => row.error = error.as_str().into(),
    }
    row
}
