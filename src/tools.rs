//! Tools offered to the model: their definitions, validation and execution.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::Arc;
use std::time::Duration;

use ollama_rs::generation::images::Image;
use ollama_rs::generation::tools::{ToolFunctionInfo, ToolInfo, ToolType};
use schemars::Schema;
use serde_json::{Map, Value, json};

use crate::audit::AuditLog;
use crate::calendar::{Day, Event, Repeat};
use crate::capture;
use crate::catch_up;
use crate::desktop_control;
use crate::disk;
use crate::documents;
use crate::launch::{self, Target};
use crate::media::{self, Screen};
use crate::music;
use crate::oxide;
use crate::permissions::{Risk, is_network_path, resolve_in_workspace};
use crate::routine::{self, Routine};
use crate::sql;
use crate::store::{Memory, Reminder, ReminderState, Store, Task};
use crate::summary;
use crate::system_info;
use crate::undo::{self, Change};
use crate::vault::guard;
use crate::web;

/// Names of the weekdays, from Monday as [`Day::weekday`] counts them.
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// Answer of the tools that could read the vault while it is in use.
const VAULT_OPEN: &str =
    "The password vault of the user is in use, so this is not available until it is closed.";

/// Longest text returned to the model by a single tool call, in bytes.
const MAX_OUTPUT_BYTES: usize = 16_000;

/// Largest file whose content is searched, in bytes.
const MAX_SEARCHED_FILE_BYTES: u64 = 1_000_000;

/// Days of activity reported when none are asked for.
const DEFAULT_ACTIVITY_DAYS: u32 = 7;

/// Most days of activity that can be asked for.
const MAX_ACTIVITY_DAYS: i64 = 31;

/// Most matches returned by a search.
const MAX_SEARCH_MATCHES: usize = 50;

/// Most characters shown of each line that a search finds.
const MAX_MATCH_CHARS: usize = 200;

/// Most bytes of a file that are loaded to read a part of it.
const MAX_READ_FILE_BYTES: u64 = 8_000_000;

/// Folders of build results and downloaded packages, which searches skip.
const GENERATED_FOLDERS: [&str; 2] = ["target", "node_modules"];

/// Length from which a page of a passage ends with the paragraph in progress, in bytes.
const PASSAGE_PAGE_BYTES: usize = 1_500;

/// Length from which a line was wrapped to fit a width, rather than ended on purpose.
const WRAPPED_LINE_CHARS: usize = 55;

/// Length from which a paragraph is prose rather than a heading or an entry of contents.
const PROSE_BYTES: usize = 300;

/// Paragraphs after an occurrence of the first words of a passage among which prose tells
/// it apart from an entry of the contents.
const PARAGRAPHS_TO_PROSE: usize = 3;

/// What the model is told after a passage was put in the chat.
const PASSAGE_NOTE: &str = "The passage is now in the chat, copied exactly from the source.";

/// Longest time a command may run, which leaves room to build a project or install its
/// packages.
pub(crate) const COMMAND_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Windows process creation flag that prevents a console window from appearing.
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Windows file attribute of hidden files and folders.
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;

/// Folders and files the tools work with.
pub struct Environment {
    pub workspace: PathBuf,
    pub backups: PathBuf,
    pub apps_cache: PathBuf,
    pub store: Arc<Store>,
    pub audit: Arc<AuditLog>,
}

/// Where a passage is copied from.
pub enum Source {
    File(PathBuf),
    Address(String),
}

/// A validated tool call, with its paths already resolved inside the workspace.
pub enum Action {
    ListDirectory {
        path: PathBuf,
    },
    ReadFile {
        path: PathBuf,
        line: usize,
    },
    RunSql {
        script: String,
    },
    SearchFiles {
        query: String,
    },
    WriteFile {
        path: PathBuf,
        content: String,
    },
    EditFile {
        path: PathBuf,
        old_text: String,
        new_text: String,
    },
    DeleteFile {
        path: PathBuf,
    },
    MoveFile {
        from: PathBuf,
        to: PathBuf,
    },
    RunCommand {
        command: String,
    },
    SearchMemory {
        query: String,
    },
    Remember {
        content: String,
        pinned: bool,
    },
    Forget {
        id: i64,
    },
    ListReminders,
    CreateReminder {
        content: String,
        due_at: String,
    },
    CancelReminder {
        id: i64,
    },
    ListTasks,
    CreateTask {
        content: String,
        due_at: Option<String>,
    },
    CompleteTask {
        id: i64,
    },
    DeleteTask {
        id: i64,
    },
    ListEvents,
    CreateEvent {
        event: Event,
    },
    DeleteEvent {
        id: i64,
        date: Option<Day>,
    },
    ListRoutines,
    CreateRoutine {
        prompt: String,
        time: String,
        days: u8,
    },
    CancelRoutine {
        id: i64,
    },
    UndoLastChange,
    WebSearch {
        query: String,
    },
    ReadPage {
        url: String,
    },
    ReadPassage {
        source: Source,
        start: Option<String>,
        page: i64,
    },
    ShowMedia {
        query: String,
    },
    ShowFiles {
        path: PathBuf,
    },
    ControlVideo {
        command: VideoCommand,
    },
    LookAtScreen,
    SystemInfo,
    ReadClipboard,
    PendingRepositories,
    WriteClipboard {
        text: String,
    },
    SetVolume {
        level: Option<u8>,
        mute: Option<bool>,
    },
    SetDarkMode {
        dark: bool,
    },
    DoNotDisturb,
    ListPrograms,
    CloseProgram {
        name: String,
    },
    DiskUsage {
        path: PathBuf,
    },
    CatchUp {
        project: Option<PathBuf>,
    },
    Activity {
        days: u32,
    },
    Open {
        target: Target,
    },
    PlayMusic {
        query: String,
        kind: music::Kind,
    },
}

/// What a call gives back to the model, and what it puts in the chat as the reply.
pub struct Outcome {
    pub text: String,
    pub picture: Option<Image>,
    pub shown: Option<String>,
}

/// What can be asked of the video on screen.
#[derive(Clone, Copy)]
pub enum VideoCommand {
    Play,
    Pause,
    Close,
}

impl Action {
    /// Validates the name and arguments received from the model.
    pub fn parse(name: &str, arguments: &Value, environment: &Environment) -> Result<Self, String> {
        let path = |key: &str| -> Result<PathBuf, String> {
            resolve_in_workspace(&environment.workspace, &text_argument(arguments, key)?)
        };
        match name {
            "list_directory" => Ok(Self::ListDirectory {
                path: path("path")?,
            }),
            "read_file" => Ok(Self::ReadFile {
                path: path("path")?,
                line: integer_argument(arguments, "line")
                    .map_or(1, |line: i64| line.max(1) as usize),
            }),
            "search_files" => Ok(Self::SearchFiles {
                query: text_argument(arguments, "query")?,
            }),
            "write_file" => Ok(Self::WriteFile {
                path: path("path")?,
                content: text_argument(arguments, "content")?,
            }),
            "edit_file" => Ok(Self::EditFile {
                path: path("path")?,
                old_text: text_argument(arguments, "old_text")?,
                new_text: text_argument(arguments, "new_text")?,
            }),
            "delete_file" => Ok(Self::DeleteFile {
                path: path("path")?,
            }),
            "move_file" => {
                let from: PathBuf = path("from")?;
                let to: PathBuf = move_destination(
                    &environment.workspace,
                    &from,
                    &text_argument(arguments, "to")?,
                )?;
                Ok(Self::MoveFile { from, to })
            }
            "run_sql" => Ok(Self::RunSql {
                script: text_argument(arguments, "sql")?,
            }),
            "run_command" => Ok(Self::RunCommand {
                command: text_argument(arguments, "command")?,
            }),
            "search_memory" => Ok(Self::SearchMemory {
                query: text_argument(arguments, "query")?,
            }),
            "remember" => Ok(Self::Remember {
                content: text_argument(arguments, "content")?,
                pinned: arguments.get("pinned").and_then(Value::as_bool) != Some(false),
            }),
            "forget" => Ok(Self::Forget {
                id: integer_argument(arguments, "id")?,
            }),
            "list_reminders" => Ok(Self::ListReminders),
            "create_reminder" => Ok(Self::CreateReminder {
                content: text_argument(arguments, "content")?,
                due_at: due_time(arguments, &environment.store)?,
            }),
            "cancel_reminder" => Ok(Self::CancelReminder {
                id: integer_argument(arguments, "id")?,
            }),
            "list_tasks" => Ok(Self::ListTasks),
            "create_task" => Ok(Self::CreateTask {
                content: text_argument(arguments, "content")?,
                due_at: optional_due_time(arguments, &environment.store)?,
            }),
            "complete_task" => Ok(Self::CompleteTask {
                id: integer_argument(arguments, "id")?,
            }),
            "delete_task" => Ok(Self::DeleteTask {
                id: integer_argument(arguments, "id")?,
            }),
            "list_events" => Ok(Self::ListEvents),
            "create_event" => Ok(Self::CreateEvent {
                event: event_argument(arguments)?,
            }),
            "delete_event" => Ok(Self::DeleteEvent {
                id: integer_argument(arguments, "id")?,
                date: occurrence_argument(arguments)?,
            }),
            "list_routines" => Ok(Self::ListRoutines),
            "create_routine" => Ok(Self::CreateRoutine {
                prompt: text_argument(arguments, "prompt")?,
                time: routine::parse_trigger(&text_argument(arguments, "time")?)?,
                days: routine::parse_days(&text_argument(arguments, "days").unwrap_or_default())?,
            }),
            "cancel_routine" => Ok(Self::CancelRoutine {
                id: integer_argument(arguments, "id")?,
            }),
            "undo_last_change" => Ok(Self::UndoLastChange),
            "web_search" => Ok(Self::WebSearch {
                query: text_argument(arguments, "query")?,
            }),
            "read_page" if arguments.get("source").is_none() => Ok(Self::ReadPage {
                url: web::public_address(&text_argument(arguments, "url")?)?.to_string(),
            }),
            "read_passage" | "read_page" => Ok(Self::ReadPassage {
                source: passage_source(&text_argument(arguments, "source")?, environment)?,
                start: text_argument(arguments, "start")
                    .ok()
                    .filter(|start: &String| !start.trim().is_empty()),
                page: integer_argument(arguments, "page")
                    .ok()
                    .filter(|page: &i64| *page != 0)
                    .unwrap_or(1),
            }),
            "show_media" => Ok(Self::ShowMedia {
                query: text_argument(arguments, "query")?,
            }),
            "show_files" => Ok(Self::ShowFiles {
                path: path("path")?,
            }),
            "control_video" => Ok(Self::ControlVideo {
                command: match text_argument(arguments, "action")?.as_str() {
                    "play" => VideoCommand::Play,
                    "pause" => VideoCommand::Pause,
                    "close" => VideoCommand::Close,
                    other => return Err(format!("unknown action: {other}")),
                },
            }),
            "look_at_screen" => Ok(Self::LookAtScreen),
            "system_info" => Ok(Self::SystemInfo),
            "pending_repositories" => Ok(Self::PendingRepositories),
            "read_clipboard" => Ok(Self::ReadClipboard),
            "write_clipboard" => Ok(Self::WriteClipboard {
                text: text_argument(arguments, "text")?,
            }),
            "set_volume" => volume_change(arguments),
            "set_dark_mode" => Ok(Self::SetDarkMode {
                dark: arguments
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .ok_or("missing boolean argument: enabled")?,
            }),
            "do_not_disturb" => Ok(Self::DoNotDisturb),
            "list_programs" => Ok(Self::ListPrograms),
            "close_program" => Ok(Self::CloseProgram {
                name: desktop_control::closable_program(&text_argument(arguments, "name")?)?,
            }),
            "disk_usage" => Ok(Self::DiskUsage {
                path: match text_argument(arguments, "path") {
                    Ok(given) if is_network_path(Path::new(given.trim())) => {
                        return Err("network paths are not allowed".to_string());
                    }
                    Ok(given) if !given.trim().is_empty() => {
                        environment.workspace.join(given.trim())
                    }
                    _ => dirs::home_dir().ok_or("home folder not found")?,
                },
            }),
            "catch_up" => Ok(Self::CatchUp {
                project: catch_up::project(
                    &resolve_in_workspace(
                        &environment.workspace,
                        &text_argument(arguments, "path")
                            .unwrap_or_else(|_: String| ".".to_string()),
                    )?,
                    &environment
                        .apps_cache
                        .with_file_name(catch_up::PROJECT_FILE),
                ),
            }),
            "activity" => Ok(Self::Activity {
                days: integer_argument(arguments, "days")
                    .map_or(DEFAULT_ACTIVITY_DAYS, |days: i64| {
                        days.clamp(1, MAX_ACTIVITY_DAYS) as u32
                    }),
            }),
            "open" => Ok(Self::Open {
                target: launch::resolve(
                    &text_argument(arguments, "name")?,
                    &environment.apps_cache,
                )?,
            }),
            "play_music" => Ok(Self::PlayMusic {
                query: text_argument(arguments, "query")?,
                kind: music::Kind::parse(&text_argument(arguments, "kind").unwrap_or_default())?,
            }),
            _ => Err(format!("unknown tool: {name}")),
        }
    }

    /// Risk level used by the permission rules.
    pub fn risk(&self) -> Risk {
        match self {
            Self::ListDirectory { .. }
            | Self::ReadFile { .. }
            | Self::SearchFiles { .. }
            | Self::SearchMemory { .. }
            | Self::ListReminders
            | Self::ListTasks
            | Self::ListEvents
            | Self::ListRoutines
            | Self::ShowFiles { .. }
            | Self::ControlVideo { .. }
            | Self::DiskUsage { .. }
            | Self::SystemInfo
            | Self::PendingRepositories
            | Self::ListPrograms
            | Self::CatchUp { .. }
            | Self::Activity { .. }
            | Self::RunSql { .. }
            | Self::ReadPassage {
                source: Source::File(_),
                ..
            } => Risk::Read,
            Self::WriteFile { .. }
            | Self::EditFile { .. }
            | Self::DeleteFile { .. }
            | Self::MoveFile { .. }
            | Self::Remember { .. }
            | Self::Forget { .. }
            | Self::CreateReminder { .. }
            | Self::CancelReminder { .. }
            | Self::CreateTask { .. }
            | Self::CompleteTask { .. }
            | Self::DeleteTask { .. }
            | Self::CreateEvent { .. }
            | Self::DeleteEvent { .. }
            | Self::CancelRoutine { .. }
            | Self::UndoLastChange
            | Self::ReadClipboard
            | Self::WriteClipboard { .. }
            | Self::SetVolume { .. }
            | Self::SetDarkMode { .. }
            | Self::DoNotDisturb => Risk::Write,
            Self::RunCommand { .. }
            | Self::CloseProgram { .. }
            | Self::CreateRoutine { .. }
            | Self::ReadPage { .. }
            | Self::ReadPassage {
                source: Source::Address(_),
                ..
            } => Risk::Execute,
            Self::WebSearch { .. } | Self::ShowMedia { .. } | Self::PlayMusic { .. } => {
                Risk::Network
            }
            Self::LookAtScreen => Risk::Screen,
            Self::Open {
                target: Target::Folder(_),
            } => Risk::Write,
            Self::Open { .. } => Risk::Execute,
        }
    }

    /// Whether the result can carry text written by someone other than the user.
    pub fn brings_external_content(&self) -> bool {
        matches!(
            self,
            Self::ListDirectory { .. }
                | Self::ReadFile { .. }
                | Self::SearchFiles { .. }
                | Self::RunCommand { .. }
                | Self::WebSearch { .. }
                | Self::ReadPage { .. }
                | Self::ReadPassage { .. }
                | Self::ShowMedia { .. }
                | Self::ShowFiles { .. }
                | Self::LookAtScreen
                | Self::ReadClipboard
                | Self::DiskUsage { .. }
                | Self::CatchUp { .. }
                | Self::Activity { .. }
                | Self::PendingRepositories
        )
    }

    /// Exact description of the effect, shown to the user.
    pub fn describe(&self, environment: &Environment) -> String {
        match self {
            Self::ListDirectory { path } => format!("List {}", display_path(path)),
            Self::ReadFile { path, .. } => format!("Read {}", display_path(path)),
            Self::SearchFiles { query } => format!("Search for “{query}”"),
            Self::WriteFile { path, content } => {
                format!("Write {}\n\n{content}", display_path(path))
            }
            Self::EditFile {
                path,
                old_text,
                new_text,
            } => format!(
                "Edit {}\n\nReplace:\n{old_text}\n\nWith:\n{new_text}",
                display_path(path)
            ),
            Self::DeleteFile { path } => format!("Delete {}", display_path(path)),
            Self::MoveFile { from, to } => {
                format!("Move {}\n\nTo {}", display_path(from), display_path(to))
            }
            Self::RunCommand { command } => format!("Run in PowerShell\n\n{command}"),
            Self::RunSql { .. } => "Run SQL in a temporary database".to_string(),
            Self::SearchMemory { query } => format!("Search memory: “{query}”"),
            Self::Remember { content, .. } => format!("Remember: {content}"),
            Self::Forget { id } => match environment.store.memory(*id) {
                Ok(Some(memory)) => format!("Forget: {}", memory.content),
                _ => format!("Forget memory #{id}"),
            },
            Self::ListReminders => "List the reminders".to_string(),
            Self::CreateReminder { content, due_at } => {
                format!("Reminder for {due_at}: {content}")
            }
            Self::CancelReminder { id } => match environment.store.pending_reminder(*id) {
                Ok(Some(reminder)) => format!(
                    "Cancel the reminder for {}: {}",
                    reminder.due_at, reminder.content
                ),
                _ => format!("Cancel reminder #{id}"),
            },
            Self::ListTasks => "List the tasks".to_string(),
            Self::CreateTask { content, due_at } => match due_at {
                Some(due_at) => format!("Task due {due_at}: {content}"),
                None => format!("Task: {content}"),
            },
            Self::CompleteTask { id } => match environment.store.task(*id) {
                Ok(Some(task)) => format!("Mark as completed: {}", task.content),
                _ => format!("Complete task #{id}"),
            },
            Self::DeleteTask { id } => match environment.store.task(*id) {
                Ok(Some(task)) => format!("Delete the task: {}", task.content),
                _ => format!("Delete task #{id}"),
            },
            Self::ListEvents => "List the events".to_string(),
            Self::CreateEvent { event } => format!("Event {}", describe_event(event)),
            Self::DeleteEvent { id, date } => {
                let what: String = match environment.store.event(*id) {
                    Ok(Some(event)) => describe_event(&event),
                    _ => format!("#{id}"),
                };
                match date {
                    Some(date) => format!("Skip {} of the event: {what}", date.text()),
                    None => format!("Delete the event: {what}"),
                }
            }
            Self::ListRoutines => "List the routines".to_string(),
            Self::CreateRoutine { prompt, time, days } => format!(
                "Routine {}\n\n{prompt}",
                routine::describe_schedule(time, *days)
            ),
            Self::CancelRoutine { id } => match environment.store.routine(*id) {
                Ok(Some(routine)) => format!("Delete the routine: {}", routine.prompt),
                _ => format!("Delete routine #{id}"),
            },
            Self::UndoLastChange => "Undo the last change".to_string(),
            Self::WebSearch { query } => format!("Search the web (DuckDuckGo): “{query}”"),
            Self::ReadPage { url } => format!("Read the web page\n\n{url}"),
            Self::ReadPassage { source, page, .. } => {
                format!("Copy page {page} of a passage\n\n{}", source_label(source))
            }
            Self::ShowMedia { query } => {
                format!("Search photos and videos (DuckDuckGo, Wikimedia Commons): “{query}”")
            }
            Self::ShowFiles { path } => format!("Show {}", display_path(path)),
            Self::ControlVideo { command } => match command {
                VideoCommand::Play => "Resume the video".to_string(),
                VideoCommand::Pause => "Pause the video".to_string(),
                VideoCommand::Close => "Close the video".to_string(),
            },
            Self::LookAtScreen => "Look at your screen\n\nKoi steps aside, takes one picture of \
                the main screen and gives it to the local model. The picture is not saved."
                .to_string(),
            Self::SystemInfo => "Look up the facts of this computer".to_string(),
            Self::PendingRepositories => "Look for repositories with pending work".to_string(),
            Self::ReadClipboard => "Read what you have copied".to_string(),
            Self::WriteClipboard { text } => format!("Copy to the clipboard\n\n{text}"),
            Self::SetVolume { level, mute } => match (level, mute) {
                (Some(level), _) => format!("Set the volume to {level}%"),
                (None, Some(false)) => "Unmute the sound".to_string(),
                _ => "Mute the sound".to_string(),
            },
            Self::SetDarkMode { dark: true } => "Turn on the dark mode of Windows".to_string(),
            Self::SetDarkMode { dark: false } => "Turn off the dark mode of Windows".to_string(),
            Self::DoNotDisturb => "Open the settings of Do Not Disturb".to_string(),
            Self::ListPrograms => "List the programs that are open".to_string(),
            Self::CloseProgram { name } => format!("Close {name}"),
            Self::DiskUsage { path } => format!("Measure {}", display_path(path)),
            Self::CatchUp { project } => match project {
                Some(project) => format!("Catch up on {}", display_path(project)),
                None => "Catch up on your tasks and chats".to_string(),
            },
            Self::Activity { days } => format!("Look up the activity of the last {days} days"),
            Self::Open { target } => format!("Open\n\n{}", target.label()),
            Self::PlayMusic { query, .. } => format!("Play in Spotify: “{query}”"),
        }
    }

    /// Runs the call. Permission must have been granted beforehand.
    pub async fn execute(
        &self,
        environment: &Environment,
        show: impl Fn(Screen),
    ) -> Result<Outcome, String> {
        let reads_what_is_shown: bool = matches!(
            self,
            Self::LookAtScreen | Self::ReadClipboard | Self::RunCommand { .. }
        );
        if reads_what_is_shown && guard::is_exposed() {
            return Err(VAULT_OPEN.to_string());
        }
        let picture: Option<Image> = match self {
            Self::LookAtScreen => Some(capture::main_screen()?),
            _ => None,
        };
        let mut text: String = self.run(environment, show).await?;
        let mut shown: Option<String> = None;
        if matches!(self, Self::ReadPassage { .. }) {
            shown = Some(std::mem::replace(&mut text, PASSAGE_NOTE.to_string()));
        }
        Ok(Outcome {
            text,
            picture,
            shown,
        })
    }

    /// Does what the call asks for and returns the text that describes the result.
    async fn run(
        &self,
        environment: &Environment,
        show: impl Fn(Screen),
    ) -> Result<String, String> {
        let store: &Store = &environment.store;
        match self {
            Self::ListDirectory { path } => list_directory(path),
            Self::SystemInfo => describe_computer().await,
            Self::PendingRepositories => oxide::pending_repositories().await.map(truncate),
            Self::ReadClipboard => desktop_control::read_clipboard().map(truncate),
            Self::WriteClipboard { text } => desktop_control::write_clipboard(text),
            Self::SetVolume { level, mute } => desktop_control::set_volume(*level, *mute),
            Self::SetDarkMode { dark } => desktop_control::set_dark_mode(*dark),
            Self::DoNotDisturb => desktop_control::open_do_not_disturb(),
            Self::ListPrograms => {
                run_command(desktop_control::LIST_PROGRAMS, &environment.workspace).await
            }
            Self::CloseProgram { name } => desktop_control::close_program(name),
            Self::DiskUsage { path } => measure_disk(path.clone()).await,
            Self::ReadFile { path, line } => read_file(path, *line),
            Self::SearchFiles { query } => Ok(search_files(&environment.workspace, query)),
            Self::WriteFile { path, content } => write_file(path, content, environment),
            Self::EditFile {
                path,
                old_text,
                new_text,
            } => edit_file(path, old_text, new_text, environment),
            Self::DeleteFile { path } => delete_file(path, environment),
            Self::MoveFile { from, to } => move_file(from, to, environment),
            Self::RunCommand { command } => run_command(command, &environment.workspace).await,
            Self::RunSql { script } => sql::run(script).await.map(truncate),
            Self::SearchMemory { query } => search_memory(store, query),
            Self::Remember { content, pinned } => remember(store, content, *pinned),
            Self::Forget { id } => forget(store, *id),
            Self::ListReminders => list_reminders(store),
            Self::CreateReminder { content, due_at } => create_reminder(store, content, due_at),
            Self::CancelReminder { id } => cancel_reminder(store, *id),
            Self::ListTasks => list_tasks(store),
            Self::CreateTask { content, due_at } => create_task(store, content, due_at.as_deref()),
            Self::CompleteTask { id } => complete_task(store, *id),
            Self::DeleteTask { id } => delete_task(store, *id),
            Self::ListEvents => list_events(store),
            Self::CreateEvent { event } => create_event(store, event),
            Self::DeleteEvent { id, date } => delete_event(store, *id, *date),
            Self::ListRoutines => list_routines(store),
            Self::CreateRoutine { prompt, time, days } => {
                create_routine(store, prompt, time, *days)
            }
            Self::CancelRoutine { id } => cancel_routine(store, *id),
            Self::UndoLastChange => undo::undo_last(store, &environment.backups),
            Self::WebSearch { query } => web::search(query).await.map(truncate),
            Self::ReadPage { url } => read_page(url).await.map(truncate),
            Self::ReadPassage {
                source,
                start,
                page,
            } => read_passage(source, start.as_deref(), *page).await,
            Self::ShowMedia { query } => Ok(put_on_screen(media::search(query).await?, show)),
            Self::ShowFiles { path } => Ok(put_on_screen(media::files(path)?, show)),
            Self::ControlVideo { command } => {
                show(match command {
                    VideoCommand::Play => Screen::Play,
                    VideoCommand::Pause => Screen::Pause,
                    VideoCommand::Close => Screen::Close,
                });
                Ok("done".to_string())
            }
            Self::LookAtScreen => Ok("The picture of the screen is attached.".to_string()),
            Self::CatchUp { project } => catch_up::gather(store, project.as_deref()).map(truncate),
            Self::Activity { days } => summary::report(
                store,
                &environment.audit,
                &environment.workspace,
                &environment
                    .apps_cache
                    .with_file_name(catch_up::PROJECT_FILE),
                *days,
            )
            .await
            .map(truncate),
            Self::Open { target } => launch::open(target),
            Self::PlayMusic { query, kind } => music::play(query, *kind).await,
        }
    }
}

/// Shows the items and tells the model what the user is now looking at.
fn put_on_screen(items: Vec<media::MediaItem>, show: impl Fn(Screen)) -> String {
    let titles: Vec<&str> = items
        .iter()
        .map(|item: &media::MediaItem| item.title.as_str())
        .collect();
    let summary: String = format!(
        "These are now on screen, where the user can click them. Do not list them or give \
         links.\n{}",
        titles.join("\n")
    );
    show(Screen::Show(items));
    truncate(summary)
}

/// Kills a process and everything it started, unless disarmed first.
struct ProcessTreeGuard {
    process_id: Option<u32>,
}

impl Drop for ProcessTreeGuard {
    /// Runs when the command times out or the user stops the reply.
    fn drop(&mut self) {
        if let Some(process_id) = self.process_id {
            let _ = std::process::Command::new("taskkill.exe")
                .args(["/T", "/F", "/PID", &process_id.to_string()])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
    }
}

/// Definitions sent to the model with every request.
pub fn definitions() -> Vec<ToolInfo> {
    let mut definitions: Vec<ToolInfo> = vec![
        definition(
            "list_directory",
            "List a folder of the workspace. Use '.' for its root.",
            &[("path", "string")],
            &["path"],
        ),
        definition(
            "read_file",
            "Read a text file, CSV, PDF, Word document (.docx) or spreadsheet (.xlsx, .xls, .ods) of the workspace. A long file comes in parts: to go on, give as line the number that the part ends with.",
            &[("path", "string"), ("line", "integer")],
            &["path"],
        ),
        definition(
            "search_files",
            "Find text in file names and file contents of the workspace.",
            &[("query", "string")],
            &["query"],
        ),
        definition(
            "system_info",
            "The version of Windows, processor, graphics card, installed and free RAM and free space of every disk of this PC. Use it for any of these, never run_command.",
            &[],
            &[],
        ),
        definition(
            "read_clipboard",
            "Read the text the user has copied. Use it when they speak of what they copied or of their clipboard.",
            &[],
            &[],
        ),
        definition(
            "write_clipboard",
            "Put a text in the clipboard, so that the user can paste it.",
            &[("text", "string")],
            &["text"],
        ),
        definition(
            "set_volume",
            "Change the volume of the PC. level goes from 0 to 100 and mute silences it or not. Give at least one.",
            &[("level", "integer"), ("mute", "boolean")],
            &[],
        ),
        definition(
            "set_dark_mode",
            "Turn the dark mode of Windows on or off.",
            &[("enabled", "boolean")],
            &["enabled"],
        ),
        definition(
            "do_not_disturb",
            "Open the settings where the user turns Do Not Disturb on or off.",
            &[],
            &[],
        ),
        definition(
            "list_programs",
            "List the open programs that take the most memory, for example to find what is slowing the PC down.",
            &[],
            &[],
        ),
        definition(
            "close_program",
            "Close a program as its close button does. name is the one that list_programs gives.",
            &[("name", "string")],
            &["name"],
        ),
        definition(
            "disk_usage",
            "Show the free space of a disk and the largest folders and files inside a folder. Use it for anything about disk space, never run_command. To see inside a large folder, call it again with its full path. path is a full path such as C:\\ or empty for the user's folder.",
            &[("path", "string")],
            &[],
        ),
        definition(
            "write_file",
            "Create or replace a text file of the workspace with the full content.",
            &[("path", "string"), ("content", "string")],
            &["path", "content"],
        ),
        definition(
            "edit_file",
            "Change part of a text file of the workspace. old_text is copied exactly from the file and must appear in it once; new_text replaces it. Read the file first. Prefer this to write_file for any change to an existing file.",
            &[
                ("path", "string"),
                ("old_text", "string"),
                ("new_text", "string"),
            ],
            &["path", "old_text", "new_text"],
        ),
        definition(
            "delete_file",
            "Delete one file of the workspace, not a folder. Use it instead of run_command to delete a file: a copy is kept, so it can be undone. Call it as soon as the user asks, since the app itself asks for approval when needed.",
            &[("path", "string")],
            &["path"],
        ),
        definition(
            "move_file",
            "Move or rename one file of the workspace, not a folder. from is the file. to is its new path with its name, or an existing folder to move it into. Use it instead of run_command to move or rename files, once for each file: it never replaces another file and it can be undone.",
            &[("from", "string"), ("to", "string")],
            &["from", "to"],
        ),
        definition(
            "run_command",
            "Run a PowerShell command in the workspace. The app asks the user for approval by itself, so never ask in the chat. It also shuts down or restarts the PC, now or after a delay: to shut down run shutdown /s /t SECONDS /c 'message', and to restart run shutdown /r /t SECONDS /c 'message', where 5 minutes are 300 seconds and no delay is 0. Never add /f. shutdown /a cancels it.",
            &[("command", "string")],
            &["command"],
        ),
        definition(
            "run_sql",
            "Run SQL in an empty SQLite database that lives only in memory and see what it returns. Nothing is kept between calls, so give in one script the CREATE TABLE statements, the rows and the queries. Always use it to check a query and its result before you report them.",
            &[("sql", "string")],
            &["sql"],
        ),
        definition(
            "remember",
            "Save a lasting fact or preference, such as how the user wants something done from now on, only when they ask you to remember it or state it about themselves. Write it as a note to yourself in the language of the user, where I means you, Koi, and you means the user, such as 'I know that you are allergic to nuts.' Never use it for reminders, events or things you have done. Set pinned to false for details only needed on request.",
            &[("content", "string"), ("pinned", "boolean")],
            &["content"],
        ),
        definition(
            "search_memory",
            "Search the facts saved in earlier conversations.",
            &[("query", "string")],
            &["query"],
        ),
        definition(
            "forget",
            "Delete a saved fact by its id.",
            &[("id", "integer")],
            &["id"],
        ),
        definition(
            "create_reminder",
            "Remind the user later. It only shows a notification and runs nothing. Give either in_minutes, or at as 'YYYY-MM-DD HH:MM' in local time.",
            &[
                ("content", "string"),
                ("in_minutes", "integer"),
                ("at", "string"),
            ],
            &["content"],
        ),
        definition("list_reminders", "List the pending reminders.", &[], &[]),
        definition(
            "cancel_reminder",
            "Cancel a pending reminder by its id.",
            &[("id", "integer")],
            &["id"],
        ),
        definition(
            "create_task",
            "Add a task to the user's to-do list. A due time is optional: give in_minutes, or at as 'YYYY-MM-DD HH:MM' in local time, only if the user says when.",
            &[
                ("content", "string"),
                ("in_minutes", "integer"),
                ("at", "string"),
            ],
            &["content"],
        ),
        definition(
            "list_tasks",
            "List the tasks and whether each one is completed.",
            &[],
            &[],
        ),
        definition(
            "complete_task",
            "Mark a task as completed by its id.",
            &[("id", "integer")],
            &["id"],
        ),
        definition(
            "delete_task",
            "Delete a task by its id.",
            &[("id", "integer")],
            &["id"],
        ),
        definition(
            "create_event",
            "Add an event to the user's calendar: an appointment, meeting, class, trip or birthday, which takes place at a time. start and end are 'YYYY-MM-DD HH:MM' in local time, or 'YYYY-MM-DD' for all day. repeat is 'daily', 'weekly', 'monthly' or 'yearly', only if the user says it happens again; every is the interval, such as repeat 'weekly' with every 2 for every two weeks; with 'weekly', days is a list such as 'mon,fri'; until is the last date of the repetition. alert_minutes is how long before it to notify.",
            &[
                ("title", "string"),
                ("start", "string"),
                ("end", "string"),
                ("place", "string"),
                ("repeat", "string"),
                ("every", "integer"),
                ("days", "string"),
                ("until", "string"),
                ("alert_minutes", "integer"),
            ],
            &["title", "start"],
        ),
        definition(
            "list_events",
            "List the events of the calendar with their ids, the next ones first. Each says its weekday and how far it is: repeat them as written, never work them out.",
            &[],
            &[],
        ),
        definition(
            "delete_event",
            "Delete an event and all its repetitions by its id. To skip only one repetition, also give its date as 'YYYY-MM-DD'.",
            &[("id", "integer"), ("date", "string")],
            &["id"],
        ),
        definition(
            "create_routine",
            "Schedule a notification that repeats, such as every morning or every Friday, or that shows when something happens. It only shows the text to the user and you do nothing then, unless the user turns on in the Routines page that you carry it out. prompt is the text of the notification. time is 'HH:MM' in local time, or 'startup' when Koi starts, 'download' when a file is downloaded or 'low disk' when the disk runs low on space. days is 'daily', 'weekdays', 'weekends' or a list such as 'mon,fri'. For a single time use create_reminder instead.",
            &[("prompt", "string"), ("time", "string"), ("days", "string")],
            &["prompt", "time"],
        ),
        definition("list_routines", "List the routines.", &[], &[]),
        definition(
            "cancel_routine",
            "Delete a routine by its id.",
            &[("id", "integer")],
            &["id"],
        ),
        definition(
            "undo_last_change",
            "Revert the last file, memory, reminder, task, event or routine change. Commands cannot be undone.",
            &[],
            &[],
        ),
        definition(
            "web_search",
            "Search the web for current information. The user must approve each search.",
            &[("query", "string")],
            &["query"],
        ),
        definition(
            "read_page",
            "Read the text of a public web page, such as one the user gives or a result of web_search. For a YouTube video it gives its title, description and subtitles.",
            &[("url", "string")],
            &["url"],
        ),
        definition(
            "read_passage",
            "Put a page or passage of a book or long text in the chat, copied exactly. Always \
             use it when the user asks to read or quote one, never write it from memory. source \
             is the address of a page with the full text, such as a plain text of Project \
             Gutenberg found with web_search, or a file of the workspace. Unless the user names a \
             file, find a book with web_search, not with search_files. start is the first \
             words of the passage as the source writes them, in its language. page counts from 1, \
             from start onwards, and -1 is the last one, to read the end of the text.",
            &[
                ("source", "string"),
                ("start", "string"),
                ("page", "integer"),
            ],
            &["source"],
        ),
        definition(
            "show_media",
            "Put photos and videos about a subject on the user's screen. Use it when they want \
             to see something or when pictures would answer better than words. Always call it when \
             they ask you to show them something, or for photos or videos. Never use it to draw, \
             plot or animate a function, a chart or a diagram: write it in your reply instead.",
            &[("query", "string")],
            &["query"],
        ),
        definition(
            "show_files",
            "Put the images and videos of a folder or file of the workspace on screen.",
            &[("path", "string")],
            &["path"],
        ),
        definition(
            "control_video",
            "Act on the video on screen. action is 'play', 'pause' or 'close'.",
            &[("action", "string")],
            &["action"],
        ),
        definition(
            "open",
            "Open a program, folder or file anywhere on this PC, or a web page in the default \
             browser. name is what the user calls it, its full path or the address of the page \
             starting with https://. Subfolders are searched for it. If nothing is found, try \
             its English name.",
            &[("name", "string")],
            &["name"],
        ),
        definition(
            "play_music",
            "Play a song, album, artist or playlist in Spotify. Use it instead of open whenever \
             the user asks to hear something. query is its name followed by the artist, without \
             years or other words, such as 'Breach Twenty One Pilots'. kind is 'song', 'album', \
             'artist' or 'playlist'.",
            &[("query", "string"), ("kind", "string")],
            &["query", "kind"],
        ),
        definition(
            "catch_up",
            "See where the user left off: git changes and recent files of a folder, pending \
             tasks and reminders and the latest chats. path is a folder of the workspace and \
             defaults to its root. Outside a git repository, the last project opened is used.",
            &[("path", "string")],
            &[],
        ),
        definition(
            "activity",
            "Figures of what you did with your tools over the last days: calls per day and per \
             tool, the latest calls and what the repositories the user works in have pending. \
             Use it when the user asks what you did, how much, or for a summary or chart of it. \
             days counts back from today and is 7 unless given.",
            &[("days", "integer")],
            &[],
        ),
        definition(
            "look_at_screen",
            "Take a picture of the user's screen to see what they are looking at. The user must \
             approve each picture.",
            &[],
            &[],
        ),
    ];
    if oxide::program().is_some() {
        definitions.push(definition(
            "pending_repositories",
            "Check every git repository on this PC for uncommitted changes and commits to push \
             or pull. Use it when the user asks what is pending in their repositories or \
             projects, never run_command.",
            &[],
            &[],
        ));
    }
    definitions
}

/// Builds one function definition from its `(name, type)` parameters.
pub(crate) fn definition(
    name: &str,
    description: &str,
    parameters: &[(&str, &str)],
    required: &[&str],
) -> ToolInfo {
    let properties: Map<String, Value> = parameters
        .iter()
        .map(|(parameter, kind): &(&str, &str)| (parameter.to_string(), json!({ "type": kind })))
        .collect();
    let mut schema: Map<String, Value> = Map::new();
    schema.insert("type".to_string(), json!("object"));
    schema.insert("properties".to_string(), Value::Object(properties));
    schema.insert("required".to_string(), json!(required));
    ToolInfo {
        tool_type: ToolType::Function,
        function: ToolFunctionInfo {
            name: name.to_string(),
            description: description.to_string(),
            parameters: Schema::from(schema),
        },
    }
}

/// Extracts a required string argument.
fn text_argument(arguments: &Value, key: &str) -> Result<String, String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("missing string argument: {key}"))
}

/// Extracts a required integer argument, also accepting it written as text.
fn integer_argument(arguments: &Value, key: &str) -> Result<i64, String> {
    arguments
        .get(key)
        .and_then(|value: &Value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|text: &str| text.parse().ok()))
        })
        .ok_or_else(|| format!("missing integer argument: {key}"))
}

/// The change of volume that the arguments ask for.
fn volume_change(arguments: &Value) -> Result<Action, String> {
    let level: Option<u8> = integer_argument(arguments, "level")
        .ok()
        .map(|level: i64| level.clamp(0, 100) as u8);
    let mute: Option<bool> = arguments.get("mute").and_then(Value::as_bool);
    if level.is_none() && mute.is_none() {
        return Err("give level or mute".to_string());
    }
    Ok(Action::SetVolume { level, mute })
}

/// Resolves when a reminder is due from `in_minutes` or `at`.
fn due_time(arguments: &Value, store: &Store) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    if let Ok(minutes) = integer_argument(arguments, "in_minutes")
        && minutes > 0
    {
        return store.time_after(minutes).map_err(database);
    }
    let text: String =
        text_argument(arguments, "at").map_err(|_: String| "give in_minutes or at".to_string())?;
    store
        .future_time(&text)
        .map_err(database)?
        .ok_or_else(|| format!("'{text}' is not a future time written as YYYY-MM-DD HH:MM"))
}

/// Resolves the due time of a task, which may have none.
fn optional_due_time(arguments: &Value, store: &Store) -> Result<Option<String>, String> {
    let given = |key: &str| -> bool {
        match arguments.get(key) {
            None | Some(Value::Null) => false,
            Some(Value::String(text)) => !text.trim().is_empty(),
            Some(value) => value.as_i64() != Some(0),
        }
    };
    if given("in_minutes") || given("at") {
        due_time(arguments, store).map(Some)
    } else {
        Ok(None)
    }
}

/// Reads the event that the arguments describe. One notifies 10 minutes before unless
/// they say otherwise.
fn event_argument(arguments: &Value) -> Result<Event, String> {
    let optional = |key: &str| -> String { text_argument(arguments, key).unwrap_or_default() };
    let days: String = optional("days");
    let (repeat, every): (Repeat, i64) = repetition_argument(arguments)?;
    Event {
        id: 0,
        title: text_argument(arguments, "title")?,
        place: optional("place"),
        starts: text_argument(arguments, "start")?,
        ends: optional("end"),
        repeat,
        every,
        days: if days.trim().is_empty() {
            0
        } else {
            routine::parse_days(&days)?
        },
        until: Some(optional("until")),
        skipped: Vec::new(),
        alert: Some(
            integer_argument(arguments, "alert_minutes").map_or(10, |minutes: i64| minutes.max(0)),
        ),
    }
    .checked()
}

/// How often the event repeats and at what interval. Models also name every two weeks in
/// a word of its own.
fn repetition_argument(arguments: &Value) -> Result<(Repeat, i64), String> {
    let name: String = text_argument(arguments, "repeat").unwrap_or_default();
    let every: i64 = integer_argument(arguments, "every").unwrap_or(1);
    match name.trim().to_lowercase().as_str() {
        "biweekly" | "fortnightly" => Ok((Repeat::Weekly, 2)),
        _ => Ok((Repeat::parse(&name)?, every)),
    }
}

/// The day of the only repetition to delete, if the arguments name one.
fn occurrence_argument(arguments: &Value) -> Result<Option<Day>, String> {
    match text_argument(arguments, "date") {
        Ok(text) if !text.trim().is_empty() => Day::parse(text.trim())
            .map(Some)
            .ok_or_else(|| format!("'{text}' is not a date written as YYYY-MM-DD")),
        _ => Ok(None),
    }
}

/// An event in one line: when it is, what it is, where and how often.
fn describe_event(event: &Event) -> String {
    let mut text: String = event.starts.clone();
    if event.ends != event.starts {
        text.push_str(&format!(" to {}", event.ends));
    }
    text.push_str(&format!(": {}", event.title));
    if !event.place.is_empty() {
        text.push_str(&format!(", at {}", event.place));
    }
    if event.repeat != Repeat::Never {
        let often: String = match (event.every, event.repeat) {
            (..=1, repeat) => repeat.as_str().to_string(),
            (every, Repeat::Daily) => format!("every {every} days"),
            (every, Repeat::Weekly) => format!("every {every} weeks"),
            (every, Repeat::Monthly) => format!("every {every} months"),
            (every, _) => format!("every {every} years"),
        };
        let days: String = match event.repeat {
            Repeat::Weekly => format!(", {}", routine::describe_days(event.days)),
            _ => String::new(),
        };
        text.push_str(&format!(" ({often}{days})"));
    }
    if let Some(until) = &event.until {
        text.push_str(&format!(" until {until}"));
    }
    if !event.skipped.is_empty() {
        text.push_str(&format!(", except {}", event.skipped.join(", ")));
    }
    text
}

/// Path without the verbatim prefix that canonicalization adds on Windows.
fn display_path(path: &Path) -> String {
    let text: String = path.display().to_string();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

/// Cuts long output at a character boundary and says so.
fn truncate(mut text: String) -> String {
    if text.len() > MAX_OUTPUT_BYTES {
        let end: usize = text.floor_char_boundary(MAX_OUTPUT_BYTES);
        text.truncate(end);
        text.push_str("\n[output truncated]");
    }
    text
}

/// Cuts the middle of the long output of a command and says so. The end is where errors and
/// summaries are, so it keeps more of it than of the beginning.
pub(crate) fn keep_ends(text: String) -> String {
    if text.len() <= MAX_OUTPUT_BYTES {
        return text;
    }
    let head_bytes: usize = MAX_OUTPUT_BYTES / 4;
    let head: usize = text.floor_char_boundary(head_bytes);
    let tail: usize = text.ceil_char_boundary(text.len() - (MAX_OUTPUT_BYTES - head_bytes));
    format!("{}\n[output cut here]\n{}", &text[..head], &text[tail..])
}

/// Measures a folder away from the threads that answer, as it can take a while.
async fn measure_disk(folder: PathBuf) -> Result<String, String> {
    tokio::task::spawn_blocking(move || disk::report(Path::new(&display_path(&folder))))
        .await
        .map_err(|error: tokio::task::JoinError| error.to_string())?
}

/// Gathers the report of the computer without blocking the replies, as Windows takes a
/// few seconds to answer.
async fn describe_computer() -> Result<String, String> {
    tokio::task::spawn_blocking(system_info::report)
        .await
        .map_err(|error: tokio::task::JoinError| error.to_string())?
}

/// The text of a web page, or what a YouTube video says if the address is that of one.
async fn read_page(url: &str) -> Result<String, String> {
    match media::video_id(url) {
        Some(id) => media::read_video(&id).await,
        None => web::read(url).await,
    }
}

/// The file of the workspace or else the web address that a passage is copied from.
fn passage_source(given: &str, environment: &Environment) -> Result<Source, String> {
    match resolve_in_workspace(&environment.workspace, given) {
        Ok(path) if path.is_file() => Ok(Source::File(path)),
        _ => Ok(Source::Address(web::public_address(given)?.to_string())),
    }
}

/// The file or address of a source, as the user reads it.
fn source_label(source: &Source) -> String {
    match source {
        Source::File(path) => display_path(path),
        Source::Address(url) => url.clone(),
    }
}

/// One page of the text of a source, followed by where it comes from.
async fn read_passage(source: &Source, start: Option<&str>, page: i64) -> Result<String, String> {
    let text: String = match source {
        Source::File(path) if documents::is_document(path) => documents::text_of(path)?,
        Source::File(path) => {
            fs::read_to_string(path).map_err(|error: std::io::Error| error.to_string())?
        }
        Source::Address(url) => web::read_book(url).await?,
    };
    let passage: String = passage_page(&paragraphs(&text), start, page)?;
    Ok(format!("{passage}\n\n{}", source_label(source)))
}

/// The paragraphs of a text, without the notices around a book of Project Gutenberg. Lines
/// wrapped to fit a width are joined and those of verse are kept.
fn paragraphs(text: &str) -> Vec<String> {
    let plain: String = text.replace("\r\n", "\n");
    let book: &str = plain
        .split_once("*** START OF")
        .and_then(|(_, after): (&str, &str)| after.split_once('\n'))
        .map_or(plain.as_str(), |(_, book): (&str, &str)| book);
    let book: &str = book.split("*** END OF").next().unwrap_or(book);
    let separator: &str = if book.contains("\n\n") { "\n\n" } else { "\n" };
    book.split(separator)
        .map(join_lines)
        .filter(|paragraph: &String| !paragraph.is_empty())
        .collect()
}

/// One paragraph with its lines joined if they were wrapped.
fn join_lines(paragraph: &str) -> String {
    let lines: Vec<&str> = paragraph
        .lines()
        .map(str::trim)
        .filter(|line: &&str| !line.is_empty())
        .collect();
    let wrapped: bool = lines
        .iter()
        .rev()
        .skip(1)
        .all(|line: &&str| line.chars().count() >= WRAPPED_LINE_CHARS);
    lines.join(if wrapped { " " } else { "\n" })
}

/// The page number `page`, counted from the words of `start` or, if negative, back from
/// the end, made of whole paragraphs.
fn passage_page(paragraphs: &[String], start: Option<&str>, page: i64) -> Result<String, String> {
    let text: String = paragraphs.join("\n\n");
    let from: usize = match start {
        Some(start) => passage_start(&text, start)
            .ok_or_else(|| format!("'{start}' is not in the text of this source"))?,
        None => 0,
    };
    let mut pages: Vec<String> = vec![String::new()];
    for paragraph in text[from..].split("\n\n") {
        if pages
            .last()
            .is_some_and(|last: &String| last.len() >= PASSAGE_PAGE_BYTES)
        {
            pages.push(String::new());
        }
        if let Some(last) = pages.last_mut() {
            if !last.is_empty() {
                last.push_str("\n\n");
            }
            last.push_str(paragraph);
        }
    }
    let steps: usize = usize::try_from(page.unsigned_abs()).unwrap_or(usize::MAX);
    let index: Option<usize> = if page < 0 {
        pages.len().checked_sub(steps)
    } else {
        steps.checked_sub(1)
    };
    index
        .and_then(|index: usize| pages.into_iter().nth(index))
        .filter(|found: &String| !found.is_empty())
        .ok_or_else(|| format!("the text has no page {page} from there"))
}

/// Where the passage that begins with the words of `start` is, preferring the occurrence
/// followed by prose over one in the contents.
fn passage_start(text: &str, start: &str) -> Option<usize> {
    let (folded, positions): (String, Vec<usize>) = folded(text);
    let needle: String = self::folded(start).0.trim().to_string();
    if needle.is_empty() {
        return None;
    }
    let found: Vec<usize> = folded
        .match_indices(&needle)
        .filter_map(|(byte, _): (usize, &str)| positions.get(byte).copied())
        .collect();
    found
        .iter()
        .copied()
        .find(|from: &usize| {
            text[*from..]
                .split("\n\n")
                .take(PARAGRAPHS_TO_PROSE)
                .any(|paragraph: &str| paragraph.len() >= PROSE_BYTES)
        })
        .or_else(|| found.first().copied())
}

/// The letters and digits of a text in lower case and without accents, with one space
/// wherever anything else was, and the position in the text of each of its bytes.
fn folded(text: &str) -> (String, Vec<usize>) {
    let mut folded: String = String::new();
    let mut positions: Vec<usize> = Vec::new();
    for (position, character) in text.char_indices() {
        let plain: char = if character.is_alphanumeric() {
            without_accent(character.to_lowercase().next().unwrap_or(character))
        } else {
            ' '
        };
        if plain != ' ' || !folded.ends_with(' ') {
            folded.push(plain);
            positions.resize(folded.len(), position);
        }
    }
    (folded, positions)
}

/// A lower case letter without the accents of Western European languages.
fn without_accent(letter: char) -> char {
    match letter {
        'á' | 'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        other => other,
    }
}

/// Lists the entries of a folder, marking subfolders with a slash.
fn list_directory(path: &Path) -> Result<String, String> {
    let entries: fs::ReadDir =
        fs::read_dir(path).map_err(|error: std::io::Error| error.to_string())?;
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry: fs::DirEntry| {
            let name: String = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() {
                format!("{name}/")
            } else {
                name
            }
        })
        .collect();
    names.sort();
    Ok(truncate(names.join("\n")))
}

/// Reads a text file or document from the line `first`, as far as fits in one result.
fn read_file(path: &Path, first: usize) -> Result<String, String> {
    if documents::is_document(path) {
        return lines_from(&documents::text_of(path)?, first);
    }
    let file: File = File::open(path).map_err(|error: std::io::Error| error.to_string())?;
    let mut bytes: Vec<u8> = Vec::new();
    file.take(MAX_READ_FILE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error: std::io::Error| error.to_string())?;
    lines_from(&String::from_utf8_lossy(&bytes), first)
}

/// Whole lines of the text from the line `first`, followed by where to go on if more remain.
fn lines_from(text: &str, first: usize) -> Result<String, String> {
    let mut part: String = String::new();
    for (index, line) in text.split_inclusive('\n').enumerate().skip(first - 1) {
        if !part.is_empty() && part.len() + line.len() > MAX_OUTPUT_BYTES {
            let next: usize = index + 1;
            return Ok(format!(
                "{}\n[the file goes on: read it again with line {next}]",
                truncate(part)
            ));
        }
        part.push_str(line);
    }
    if part.is_empty() && first > 1 {
        return Err(format!("the file has no line {first}"));
    }
    Ok(truncate(part))
}

/// Searches names and contents without following links or entering hidden folders.
fn search_files(workspace: &Path, query: &str) -> String {
    let needle: String = query.to_lowercase();
    let mut matches: Vec<String> = Vec::new();
    let mut folders: Vec<PathBuf> = vec![workspace.to_path_buf()];

    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            if matches.len() >= MAX_SEARCH_MATCHES {
                matches.push("[more matches: search for something more exact]".to_string());
                return truncate(matches.join("\n"));
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() && !is_hidden(&entry) && !is_generated(&entry) {
                folders.push(entry.path());
            } else if file_type.is_file() {
                search_file(&entry.path(), workspace, &needle, &mut matches);
            }
        }
    }

    if matches.is_empty() {
        "no matches".to_string()
    } else {
        truncate(matches.join("\n"))
    }
}

/// Whether the entry is hidden, as `AppData` is, or starts with a dot, as `.git` does.
pub(crate) fn is_hidden(entry: &fs::DirEntry) -> bool {
    entry.file_name().to_string_lossy().starts_with('.')
        || entry.metadata().is_ok_and(|metadata: fs::Metadata| {
            metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
        })
}

/// Whether the entry is a folder that a build or a package manager fills.
pub(crate) fn is_generated(entry: &fs::DirEntry) -> bool {
    GENERATED_FOLDERS
        .iter()
        .any(|folder: &&str| entry.file_name() == *folder)
}

/// Adds the name match and the matching lines of one file, up to the limit of matches.
fn search_file(path: &Path, workspace: &Path, needle: &str, matches: &mut Vec<String>) {
    let relative: String = path
        .strip_prefix(workspace)
        .unwrap_or(path)
        .display()
        .to_string();
    if relative.to_lowercase().contains(needle) {
        matches.push(relative.clone());
    }
    let is_small: bool = fs::metadata(path)
        .is_ok_and(|metadata: fs::Metadata| metadata.len() <= MAX_SEARCHED_FILE_BYTES);
    if !is_small {
        return;
    }
    let Ok(content) = fs::read_to_string(path) else {
        return;
    };
    let room: usize = MAX_SEARCH_MATCHES.saturating_sub(matches.len());
    let found: Vec<(usize, &str)> = content
        .lines()
        .enumerate()
        .filter(|(_, line): &(usize, &str)| line.to_lowercase().contains(needle))
        .take(room)
        .collect();
    for (index, line) in found {
        let shown: String = line.trim().chars().take(MAX_MATCH_CHARS).collect();
        matches.push(format!("{relative}:{}: {shown}", index + 1));
    }
}

/// Replaces the only occurrence of a text in a file, keeping a copy of the previous version.
/// Line breaks are matched to those of the file.
fn edit_file(
    path: &Path,
    old_text: &str,
    new_text: &str,
    environment: &Environment,
) -> Result<String, String> {
    let content: String =
        fs::read_to_string(path).map_err(|error: std::io::Error| error.to_string())?;
    let windows_breaks: bool = content.contains("\r\n");
    let adapted = |text: &str| -> String {
        let plain: String = text.replace("\r\n", "\n");
        if windows_breaks {
            plain.replace('\n', "\r\n")
        } else {
            plain
        }
    };
    let old: String = adapted(old_text);
    if old.is_empty() {
        return Err("old_text is empty".to_string());
    }
    match content.matches(&old).count() {
        1 => write_file(
            path,
            &content.replacen(&old, &adapted(new_text), 1),
            environment,
        ),
        0 => Err("old_text is not in the file: read it and copy it exactly".to_string()),
        found => Err(format!(
            "old_text appears {found} times: include more of the lines around it"
        )),
    }
}

/// Deletes a file after copying it to the backup folder.
fn delete_file(path: &Path, environment: &Environment) -> Result<String, String> {
    if !path.is_file() {
        return Err(format!("{} is not a file", display_path(path)));
    }
    let backup: PathBuf = undo::back_up(path, &environment.backups)
        .map_err(|error: std::io::Error| format!("backup failed, not deleted: {error}"))?;
    fs::remove_file(path).map_err(|error: std::io::Error| error.to_string())?;
    let change: Change = Change::FileDeleted {
        path: path.to_path_buf(),
        backup,
    };
    undo::record(&environment.store, &change)?;
    Ok(format!("Deleted {}", display_path(path)))
}

/// Where a file ends up when it is moved to `requested`, which is a folder to move it into or
/// its new path. The name keeps the case in which it is requested.
fn move_destination(workspace: &Path, from: &Path, requested: &str) -> Result<PathBuf, String> {
    let resolved: PathBuf = resolve_in_workspace(workspace, requested)?;
    if resolved.is_dir() || requested.ends_with(['/', '\\']) {
        let name: &OsStr = from.file_name().ok_or("the file has no name")?;
        return Ok(resolved.join(name));
    }
    let name: &OsStr = Path::new(requested)
        .file_name()
        .ok_or("the new path has no file name")?;
    Ok(resolved.with_file_name(name))
}

/// Moves or renames a file.
fn move_file(from: &Path, to: &Path, environment: &Environment) -> Result<String, String> {
    if !from.is_file() {
        return Err(format!("{} is not a file", display_path(from)));
    }
    undo::move_without_replacing(from, to)?;
    let change: Change = Change::FileMoved {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
    };
    let summary: String = format!("Moved {} to {}", display_path(from), display_path(to));
    Ok(journaled(&environment.store, &change, summary))
}

/// Writes a file, keeping a copy of the previous version when there is one.
fn write_file(path: &Path, content: &str, environment: &Environment) -> Result<String, String> {
    let backup: Option<PathBuf> = if path.is_file() {
        let copy: PathBuf = undo::back_up(path, &environment.backups)
            .map_err(|error: std::io::Error| format!("backup failed, not written: {error}"))?;
        Some(copy)
    } else {
        None
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error: std::io::Error| error.to_string())?;
    }
    fs::write(path, content).map_err(|error: std::io::Error| error.to_string())?;
    let change: Change = Change::FileWritten {
        path: path.to_path_buf(),
        backup,
        content: content.to_string(),
    };
    let summary: String = format!("written: {}", display_path(path));
    Ok(journaled(&environment.store, &change, summary))
}

/// Records a finished change, warning in the result if it cannot be undone later.
fn journaled(store: &Store, change: &Change, summary: String) -> String {
    match undo::record(store, change) {
        Ok(()) => summary,
        Err(error) => format!("{summary} (it cannot be undone: {error})"),
    }
}

/// Saves a fact that every conversation must know, unless it is already saved.
pub fn remember_once(store: &Store, content: &str) -> Result<(), String> {
    let saved: Vec<Memory> = store
        .all_memories()
        .map_err(|error: rusqlite::Error| error.to_string())?;
    if saved
        .iter()
        .any(|memory: &Memory| memory.content == content)
    {
        return Ok(());
    }
    remember(store, content, true).map(|_: String| ())
}

/// Saves a fact.
fn remember(store: &Store, content: &str, pinned: bool) -> Result<String, String> {
    let id: i64 = store
        .add_memory(content, pinned)
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let summary: String = format!("remembered with id {id}");
    Ok(journaled(store, &Change::MemoryAdded { id }, summary))
}

/// Lists the saved facts that match a query.
fn search_memory(store: &Store, query: &str) -> Result<String, String> {
    let memories: Vec<Memory> = store
        .search_memories(query)
        .map_err(|error: rusqlite::Error| error.to_string())?;
    if memories.is_empty() {
        return Ok("no matches".to_string());
    }
    let lines: Vec<String> = memories
        .iter()
        .map(|memory: &Memory| format!("{}: {}", memory.id, memory.content))
        .collect();
    Ok(truncate(lines.join("\n")))
}

/// Deletes a fact, keeping it in the journal.
fn forget(store: &Store, id: i64) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let memory: Memory = store
        .memory(id)
        .map_err(database)?
        .ok_or_else(|| format!("there is no memory with id {id}"))?;
    store.delete_memory(id).map_err(database)?;
    let change: Change = Change::MemoryRemoved {
        id,
        content: memory.content,
        pinned: memory.pinned,
    };
    Ok(journaled(store, &change, format!("forgotten: {id}")))
}

/// Schedules a reminder.
fn create_reminder(store: &Store, content: &str, due_at: &str) -> Result<String, String> {
    let id: i64 = store
        .add_reminder(content, due_at)
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let summary: String = format!("reminder {id} set for {due_at}");
    Ok(journaled(store, &Change::ReminderAdded { id }, summary))
}

/// Lists the pending reminders.
fn list_reminders(store: &Store) -> Result<String, String> {
    let reminders: Vec<Reminder> = store
        .pending_reminders()
        .map_err(|error: rusqlite::Error| error.to_string())?;
    if reminders.is_empty() {
        return Ok("no pending reminders".to_string());
    }
    let lines: Vec<String> = reminders
        .iter()
        .map(|reminder: &Reminder| {
            format!(
                "{}: {} - {}",
                reminder.id, reminder.due_at, reminder.content
            )
        })
        .collect();
    Ok(truncate(lines.join("\n")))
}

/// Cancels a pending reminder.
fn cancel_reminder(store: &Store, id: i64) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    store
        .pending_reminder(id)
        .map_err(database)?
        .ok_or_else(|| format!("there is no pending reminder with id {id}"))?;
    store
        .set_reminder_state(id, ReminderState::Cancelled)
        .map_err(database)?;
    let summary: String = format!("cancelled: {id}");
    Ok(journaled(store, &Change::ReminderCancelled { id }, summary))
}

/// Adds a task.
fn create_task(store: &Store, content: &str, due_at: Option<&str>) -> Result<String, String> {
    let id: i64 = store
        .add_task(content, due_at)
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let summary: String = format!("task {id} added");
    Ok(journaled(store, &Change::TaskAdded { id }, summary))
}

/// Lists the tasks.
fn list_tasks(store: &Store) -> Result<String, String> {
    let tasks: Vec<Task> = store
        .tasks()
        .map_err(|error: rusqlite::Error| error.to_string())?;
    if tasks.is_empty() {
        return Ok("no tasks".to_string());
    }
    let lines: Vec<String> = tasks
        .iter()
        .map(|task: &Task| {
            let state: &str = if task.done { " (completed)" } else { "" };
            let due: String = task
                .due_at
                .as_ref()
                .map(|due_at: &String| format!(" (due {due_at})"))
                .unwrap_or_default();
            format!("{}: {}{due}{state}", task.id, task.content)
        })
        .collect();
    Ok(truncate(lines.join("\n")))
}

/// Marks an open task as completed.
fn complete_task(store: &Store, id: i64) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    store
        .task(id)
        .map_err(database)?
        .filter(|task: &Task| !task.done)
        .ok_or_else(|| format!("there is no open task with id {id}"))?;
    store.set_task_done(id, true).map_err(database)?;
    let summary: String = format!("completed: {id}");
    Ok(journaled(store, &Change::TaskCompleted { id }, summary))
}

/// Deletes a task, keeping it in the journal.
fn delete_task(store: &Store, id: i64) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let task: Task = store
        .task(id)
        .map_err(database)?
        .ok_or_else(|| format!("there is no task with id {id}"))?;
    store.delete_task(id).map_err(database)?;
    let change: Change = Change::TaskRemoved { task };
    Ok(journaled(store, &change, format!("deleted: {id}")))
}

/// Adds an event.
fn create_event(store: &Store, event: &Event) -> Result<String, String> {
    let id: i64 = store
        .add_event(event)
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let summary: String = format!("event {id} added: {}", describe_event(event));
    Ok(journaled(store, &Change::EventAdded { id }, summary))
}

/// Lists the events, the next ones by date and then the past ones.
fn list_events(store: &Store) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let mut events: Vec<Event> = store.events().map_err(database)?;
    if events.is_empty() {
        return Ok("no events".to_string());
    }
    let now: String = store.time_after(0).map_err(database)?;
    let today: Day = Day::parse(&now).ok_or("the current date cannot be read")?;
    events.sort_by_cached_key(|event: &Event| {
        let next: Option<Day> = event.upcoming_from(today);
        (next.is_none(), next, event.starts.clone())
    });
    let lines: Vec<String> = events
        .iter()
        .map(|event: &Event| format!("{}: {}", event.id, describe_upcoming(event, today)))
        .collect();
    Ok(truncate(lines.join("\n")))
}

/// An event with the dates of its next occurrence, its weekday and how far it is from
/// `today`, so that the model does not have to work them out.
fn describe_upcoming(event: &Event, today: Day) -> String {
    let Some(day) = event.upcoming_from(today) else {
        return format!("past, {}", describe_event(event));
    };
    let mut next: Event = event.clone();
    next.starts.replace_range(..10, &day.text());
    next.ends
        .replace_range(..10, &Day(day.0 + event.length()).text());
    let distance: String = match day.0 - today.0 {
        ..0 => "going on".to_string(),
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        days => format!("in {days} days"),
    };
    let weekday: &str = WEEKDAYS[usize::from(day.weekday())];
    format!("{weekday}, {distance}, {}", describe_event(&next))
}

/// Deletes an event, or only the repetition of a date, keeping it in the journal.
fn delete_event(store: &Store, id: i64, date: Option<Day>) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let event: Event = store
        .event(id)
        .map_err(database)?
        .ok_or_else(|| format!("there is no event with id {id}"))?;
    if let Some(date) = date {
        let mut skipped: Event = event.clone();
        skipped.skip(date)?;
        store.update_event(&skipped).map_err(database)?;
        let summary: String = format!("skipped {} of event {id}", date.text());
        return Ok(journaled(store, &Change::EventSkipped { event }, summary));
    }
    store.delete_event(id).map_err(database)?;
    let change: Change = Change::EventRemoved { event };
    Ok(journaled(store, &change, format!("deleted: {id}")))
}

/// Schedules a routine.
fn create_routine(store: &Store, prompt: &str, time: &str, days: u8) -> Result<String, String> {
    let id: i64 = store
        .add_routine(prompt, time, days, false)
        .map_err(|error: rusqlite::Error| error.to_string())?;
    let summary: String = format!(
        "routine {id} set {}. It notifies while Koi is open.",
        routine::describe_schedule(time, days)
    );
    Ok(journaled(store, &Change::RoutineAdded { id }, summary))
}

/// Lists the routines.
fn list_routines(store: &Store) -> Result<String, String> {
    let routines: Vec<Routine> = store
        .routines()
        .map_err(|error: rusqlite::Error| error.to_string())?;
    if routines.is_empty() {
        return Ok("no routines".to_string());
    }
    let lines: Vec<String> = routines
        .iter()
        .map(|routine: &Routine| {
            let state: &str = if routine.enabled { "" } else { " (off)" };
            format!(
                "{}: {}{state} - {}",
                routine.id,
                routine::describe_schedule(&routine.time, routine.days),
                routine.prompt
            )
        })
        .collect();
    Ok(truncate(lines.join("\n")))
}

/// Deletes a routine, keeping it in the journal.
fn cancel_routine(store: &Store, id: i64) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let routine: Routine = store
        .routine(id)
        .map_err(database)?
        .ok_or_else(|| format!("there is no routine with id {id}"))?;
    store.delete_routine(id).map_err(database)?;
    let change: Change = Change::RoutineRemoved { routine };
    Ok(journaled(store, &change, format!("deleted: {id}")))
}

/// Runs a PowerShell command and returns its exit code and output.
pub async fn run_command(command: &str, workspace: &Path) -> Result<String, String> {
    let script: String = format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; {command}");
    let child: tokio::process::Child = tokio::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .current_dir(display_path(workspace))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error: std::io::Error| error.to_string())?;
    let mut guard: ProcessTreeGuard = ProcessTreeGuard {
        process_id: child.id(),
    };

    let output: Output = tokio::time::timeout(COMMAND_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_: tokio::time::error::Elapsed| "the command timed out".to_string())?
        .map_err(|error: std::io::Error| error.to_string())?;
    guard.process_id = None;

    Ok(keep_ends(format!(
        "{}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )))
}
