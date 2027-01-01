//! Summary page of the sidebar: fills its panels and remembers which are open.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use koi::folder;
use koi::settings::Settings;
use koi::store::Store;
use koi::summary::{self, DueItem, Repository};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use tokio::runtime::Handle;

use crate::{AppWindow, DueRow, RepositoryRow, Summary};

/// What the page reads from and where it remembers its panels.
pub struct Context {
    pub store: Arc<Store>,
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
    page.on_toggle_repositories(move || {
        if let Some(window) = handle.upgrade() {
            context.choose(&window, |settings: &mut Settings| {
                settings.summary_repositories = !settings.summary_repositories;
            });
        }
    });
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
