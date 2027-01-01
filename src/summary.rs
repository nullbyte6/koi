//! What the summary page shows: what is due today, the repositories Koi has worked in and
//! what its tools did lately.

use std::path::{Path, PathBuf};

use crate::audit::{AuditLog, Call};
use crate::calendar::{Day, Event};
use crate::catch_up;
use crate::folder;
use crate::git::{self, State};
use crate::permissions::is_network_path;
use crate::store::{Reminder, Store, Task};

/// Most repositories looked at.
const MAX_REPOSITORIES: usize = 20;

/// What the tools did over some days: the calls of each day and every call, newest first.
pub struct Activity {
    pub days: Vec<(String, usize)>,
    pub calls: Vec<Call>,
}

impl Activity {
    /// Reads the last `days` days of the audit log.
    pub fn read(audit: &AuditLog, days: u32) -> Result<Self, String> {
        let database = |error: rusqlite::Error| -> String { error.to_string() };
        let calls: Vec<Call> = audit.recent(days).map_err(database)?;
        let days: Vec<(String, usize)> = audit
            .days(days)
            .map_err(database)?
            .into_iter()
            .map(|day: String| {
                let count: usize = calls
                    .iter()
                    .filter(|call: &&Call| call.time.starts_with(&day))
                    .count();
                (day, count)
            })
            .collect();
        Ok(Self { days, calls })
    }
}

/// One thing due today or overdue.
pub struct DueItem {
    pub title: String,
    pub when: String,
}

/// A repository and what it has pending, or why it could not be read.
pub struct Repository {
    pub root: PathBuf,
    pub state: Result<State, String>,
}

/// The events of today, the reminders up to today and the open tasks due or overdue.
pub fn due_today(store: &Store) -> Result<Vec<DueItem>, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let now: String = store.time_after(0).map_err(database)?;
    let today: &str = now.split(' ').next().unwrap_or(&now);
    let mut items: Vec<DueItem> = store
        .events()
        .map_err(database)?
        .iter()
        .filter(|event: &&Event| {
            Day::parse(today).is_some_and(|day: Day| event.occurrence_on(day).is_some())
        })
        .map(|event: &Event| DueItem {
            title: event.title.clone(),
            when: event.start_time().unwrap_or_default().to_string(),
        })
        .collect();
    items.extend(
        store
            .pending_reminders()
            .map_err(database)?
            .into_iter()
            .filter(|reminder: &Reminder| is_by(&reminder.due_at, today))
            .map(|reminder: Reminder| DueItem {
                when: short_time(&reminder.due_at, today),
                title: reminder.content,
            }),
    );
    items.extend(
        store
            .tasks()
            .map_err(database)?
            .into_iter()
            .filter(|task: &Task| !task.done)
            .filter_map(|task: Task| {
                let due_at: String = task.due_at.filter(|due: &String| is_by(due, today))?;
                Some(DueItem {
                    when: short_time(&due_at, today),
                    title: task.content,
                })
            }),
    );
    Ok(items)
}

/// Whether the time falls on that day or before it.
fn is_by(time: &str, day: &str) -> bool {
    time.get(..day.len()).unwrap_or(time) <= day
}

/// The hour of a time of today, or else the whole time.
fn short_time(time: &str, today: &str) -> String {
    match time.strip_prefix(today) {
        Some(hour) => hour.trim().to_string(),
        None => time.to_string(),
    }
}

/// The repositories of the project and of the folders of the saved chats, without asking
/// the disk for any other. Network paths are left out.
pub async fn repositories(
    store: &Store,
    workspace: &Path,
    project_file: &Path,
) -> Result<Vec<Repository>, String> {
    let mut folders: Vec<PathBuf> = catch_up::project(workspace, project_file)
        .into_iter()
        .collect();
    folders.extend(
        store
            .chat_folders()
            .map_err(|error: rusqlite::Error| error.to_string())?
            .into_iter()
            .map(PathBuf::from),
    );
    let mut found: Vec<Repository> = Vec::new();
    for candidate in folders {
        if found.len() == MAX_REPOSITORIES {
            break;
        }
        if is_network_path(&candidate) || folder::branch(&candidate).is_none() {
            continue;
        }
        let state: Result<State, String> = git::state(&candidate).await;
        let root: PathBuf = match &state {
            Ok(state) => state.root.clone(),
            Err(_) => candidate,
        };
        if !found
            .iter()
            .any(|repository: &Repository| repository.root == root)
        {
            found.push(Repository { root, state });
        }
    }
    Ok(found)
}
