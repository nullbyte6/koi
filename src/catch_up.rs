//! Gathers where the user left off: the state of a project, what is pending and the latest chats.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

use crate::folder;
use crate::store::{ChatSummary, Reminder, Store, Task};
use crate::tools::{CREATE_NO_WINDOW, is_hidden};

/// Name of the file, among the other JSON data, that remembers the last project.
pub const PROJECT_FILE: &str = "project.json";

/// Most entries visited while looking for recently changed files.
const MAX_VISITED_ENTRIES: usize = 5_000;

/// Most recently changed files reported.
const MAX_RECENT_FILES: usize = 8;

/// Age beyond which a file does not count as recently changed.
const RECENT_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Most lines of the git status reported.
const MAX_STATUS_LINES: usize = 20;

/// Most chats reported.
const MAX_CHATS: usize = 5;

/// Folders whose content is generated or downloaded rather than written by the user.
const GENERATED_FOLDERS: [&str; 2] = ["target", "node_modules"];

/// Keeps the folder as the last project, when it belongs to a git repository.
pub fn remember_project(folder: &Path, memory: &Path) -> Result<(), String> {
    if folder::branch(folder).is_none() {
        return Ok(());
    }
    let encoded: String =
        serde_json::to_string(folder).map_err(|error: serde_json::Error| error.to_string())?;
    if let Some(parent) = memory.parent() {
        fs::create_dir_all(parent).map_err(|error: std::io::Error| error.to_string())?;
    }
    fs::write(memory, encoded).map_err(|error: std::io::Error| error.to_string())
}

/// The folder if it belongs to a git repository, or else the last project remembered.
pub fn project(folder: &Path, memory: &Path) -> Option<PathBuf> {
    if folder::branch(folder).is_some() {
        return Some(folder.to_path_buf());
    }
    let encoded: String = fs::read_to_string(memory).ok()?;
    let remembered: PathBuf = serde_json::from_str(&encoded).ok()?;
    folder::branch(&remembered).map(|_: String| remembered)
}

/// Describes the project, the pending tasks and reminders and the latest chats, without
/// changing anything. Loose files outside a project say little, so none are listed then.
pub fn gather(store: &Store, project: Option<&Path>) -> Result<String, String> {
    let now: String = store
        .time_after(0)
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let sections: [String; 6] = [
        format!("Now: {now}"),
        project.map(project_section).unwrap_or_default(),
        project.map(files_section).unwrap_or_default(),
        tasks_section(store, &now)?,
        reminders_section(store, &now)?,
        chats_section(store)?,
    ];
    let filled: Vec<String> = sections
        .into_iter()
        .filter(|section: &String| !section.is_empty())
        .collect();
    Ok(filled.join("\n\n"))
}

/// The same description, only when something is pending: uncommitted changes, a task due
/// today or overdue, or a reminder for today.
pub fn gather_if_pending(store: &Store, project: Option<&Path>) -> Result<Option<String>, String> {
    let now: String = store
        .time_after(0)
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let today: &str = day(&now);
    let tasks: Vec<Task> = store
        .tasks()
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let task_due: bool = tasks.iter().any(|task: &Task| {
        !task.done
            && task
                .due_at
                .as_deref()
                .is_some_and(|due: &str| day(due) <= today)
    });
    let uncommitted: bool =
        project.is_some_and(|folder: &Path| !git(folder, &["status", "--porcelain"], 1).is_empty());
    if uncommitted || task_due || !reminders_section(store, &now)?.is_empty() {
        gather(store, project).map(Some)
    } else {
        Ok(None)
    }
}

/// Date part of a `YYYY-MM-DD HH:MM` time.
fn day(time: &str) -> &str {
    time.split(' ').next().unwrap_or(time)
}

/// A titled list, or nothing when it has no lines.
fn section(title: &str, lines: Vec<String>) -> String {
    if lines.is_empty() {
        String::new()
    } else {
        format!("{title}:\n{}", lines.join("\n"))
    }
}

/// Path, branch, uncommitted changes and latest commits of the project.
fn project_section(folder: &Path) -> String {
    let status: Vec<String> = git(folder, &["status", "--short", "--branch"], MAX_STATUS_LINES);
    let commits: Vec<String> = git(
        folder,
        &["log", "-5", "--date=relative", "--format=%h %ad: %s"],
        MAX_STATUS_LINES,
    );
    let mut parts: Vec<String> = vec![
        format!("Project: {}", folder.display()),
        section("Git status (branch, then uncommitted changes)", status),
        section("Latest commits", commits),
    ];
    parts.retain(|part: &String| !part.is_empty());
    parts.join("\n\n")
}

/// First lines printed by a git command that only reads, or none if it fails.
fn git(folder: &Path, arguments: &[&str], max_lines: usize) -> Vec<String> {
    let output: std::io::Result<Output> = Command::new("git")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        .args(["-c", "log.showSignature=false"])
        .args(arguments)
        .current_dir(folder)
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match output {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .take(max_lines)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// Files of the folder changed lately, newest first.
fn files_section(folder: &Path) -> String {
    let mut files: Vec<(Duration, PathBuf)> = recent_files(folder);
    files.sort();
    let lines: Vec<String> = files
        .into_iter()
        .take(MAX_RECENT_FILES)
        .map(|(age, path): (Duration, PathBuf)| {
            let relative: &Path = path.strip_prefix(folder).unwrap_or(&path);
            format!(
                "{} ({} hours ago)",
                relative.display(),
                age.as_secs() / 3600
            )
        })
        .collect();
    section("Recently changed files", lines)
}

/// Visible files changed within the recent age, with how long ago each one was.
fn recent_files(folder: &Path) -> Vec<(Duration, PathBuf)> {
    let now: SystemTime = SystemTime::now();
    let mut found: Vec<(Duration, PathBuf)> = Vec::new();
    let mut folders: Vec<PathBuf> = vec![folder.to_path_buf()];
    let mut visited: usize = 0;

    while let Some(current) = folders.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_VISITED_ENTRIES {
                return found;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() && !is_hidden(&entry) && !is_generated(&entry) {
                folders.push(entry.path());
            } else if metadata.is_file() && !is_hidden(&entry) {
                let age: Option<Duration> = metadata
                    .modified()
                    .ok()
                    .and_then(|modified: SystemTime| now.duration_since(modified).ok());
                if let Some(age) = age.filter(|age: &Duration| *age <= RECENT_AGE) {
                    found.push((age, entry.path()));
                }
            }
        }
    }
    found
}

/// Whether the folder holds build output or dependencies.
fn is_generated(entry: &fs::DirEntry) -> bool {
    GENERATED_FOLDERS
        .iter()
        .any(|name: &&str| entry.file_name() == *name)
}

/// Open tasks, saying which are due today or overdue.
fn tasks_section(store: &Store, now: &str) -> Result<String, String> {
    let tasks: Vec<Task> = store
        .tasks()
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let lines: Vec<String> = tasks
        .into_iter()
        .filter(|task: &Task| !task.done)
        .map(|task: Task| match task.due_at {
            Some(due_at) if due_at.as_str() < now => {
                format!("{} (overdue since {due_at})", task.content)
            }
            Some(due_at) => format!("{} (due {due_at})", task.content),
            None => format!("{} (no date)", task.content),
        })
        .collect();
    Ok(section("Open tasks", lines))
}

/// Pending reminders that are due before the day ends.
fn reminders_section(store: &Store, now: &str) -> Result<String, String> {
    let today: &str = day(now);
    let reminders: Vec<Reminder> = store
        .pending_reminders()
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let lines: Vec<String> = reminders
        .into_iter()
        .filter(|reminder: &Reminder| day(&reminder.due_at) <= today)
        .map(|reminder: Reminder| format!("{} ({})", reminder.content, reminder.due_at))
        .collect();
    Ok(section("Reminders for today", lines))
}

/// Titles and dates of the latest saved chats.
fn chats_section(store: &Store) -> Result<String, String> {
    let chats: Vec<ChatSummary> = store
        .chats()
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let lines: Vec<String> = chats
        .into_iter()
        .take(MAX_CHATS)
        .map(|chat: ChatSummary| format!("{}: {}", chat.date, chat.title))
        .collect();
    Ok(section("Latest chats with you", lines))
}
