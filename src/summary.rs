//! What the summary page shows: what is due today, the repositories Koi has worked in and
//! what its tools did lately.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::audit::{AuditLog, Call};
use crate::calendar::{Day, Event};
use crate::catch_up;
use crate::folder;
use crate::git::{self, State};
use crate::permissions::is_network_path;
use crate::store::{Reminder, Store, Task};

/// Most repositories looked at.
const MAX_REPOSITORIES: usize = 20;

/// Most calls named in the report for the model.
const REPORTED_CALLS: usize = 30;

/// Arguments that say what a call acted on, the most telling first.
const TARGET_ARGUMENTS: [&str; 8] = [
    "path", "command", "query", "url", "name", "content", "title", "from",
];

/// Most characters reported of what a call acted on.
const TARGET_CHARS: usize = 100;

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

/// Describes in text what the tools did over the last `days` days and what the repositories
/// have pending, for the model.
pub async fn report(
    store: &Store,
    audit: &AuditLog,
    workspace: &Path,
    project_file: &Path,
    days: u32,
) -> Result<String, String> {
    let activity: Activity = Activity::read(audit, days)?;
    let per_day: Vec<String> = activity
        .days
        .iter()
        .map(|(day, count): &(String, usize)| format!("{day}: {count}"))
        .collect();
    let mut tools: BTreeMap<&str, usize> = BTreeMap::new();
    for call in &activity.calls {
        *tools.entry(call.tool.as_str()).or_default() += 1;
    }
    let per_tool: Vec<String> = tools
        .iter()
        .map(|(tool, count): (&&str, &usize)| format!("{tool}: {count}"))
        .collect();
    let latest: Vec<String> = activity
        .calls
        .iter()
        .take(REPORTED_CALLS)
        .map(|call: &Call| {
            format!(
                "{} {} ({}) {}",
                call.time,
                call.tool,
                call.decision,
                target(&call.arguments)
            )
        })
        .collect();
    let pending: Vec<String> = repositories(store, workspace, project_file)
        .await?
        .iter()
        .map(described)
        .collect();
    Ok(format!(
        "Calls per day:\n{}\n\nCalls per tool:\n{}\n\nLatest calls:\n{}\n\nRepositories:\n{}",
        per_day.join("\n"),
        per_tool.join("\n"),
        latest.join("\n"),
        pending.join("\n")
    ))
}

/// What a call acted on, such as its path, command or query, shortened.
fn target(arguments: &str) -> String {
    let parsed: Value = serde_json::from_str(arguments).unwrap_or_default();
    TARGET_ARGUMENTS
        .iter()
        .find_map(|name: &&str| parsed.get(name)?.as_str())
        .map_or_else(String::new, |text: &str| {
            text.chars().take(TARGET_CHARS).collect()
        })
}

/// One line about what a repository has pending.
fn described(repository: &Repository) -> String {
    let root: String = repository.root.display().to_string();
    match &repository.state {
        Ok(state) => {
            let ahead: usize = if state.upstream { state.ahead } else { 0 };
            format!(
                "{root} ({}): {} files to commit, {ahead} commits to push",
                state.branch,
                state.changes.len()
            )
        }
        Err(error) => format!("{root}: {error}"),
    }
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
