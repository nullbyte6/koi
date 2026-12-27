//! Tools offered to the model: their definitions, validation and execution.

use std::fs::{self, File};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ollama_rs::generation::tools::{ToolFunctionInfo, ToolInfo, ToolType};
use schemars::{Schema, json_schema};
use serde_json::{Map, Value};

use crate::permissions::{Risk, resolve_in_workspace};

/// Longest text returned to the model by a single tool call, in bytes.
const MAX_OUTPUT_BYTES: usize = 16_000;

/// Largest file whose content is searched, in bytes.
const MAX_SEARCHED_FILE_BYTES: u64 = 1_000_000;

/// Most matches returned by a search.
const MAX_SEARCH_MATCHES: usize = 50;

/// Longest time a command may run.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

/// Windows process creation flag that prevents a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Folders the tools work with.
pub struct Environment {
    pub workspace: PathBuf,
    pub backups: PathBuf,
}

/// A validated tool call, with its paths already resolved inside the workspace.
pub enum Action {
    ListDirectory { path: PathBuf },
    ReadFile { path: PathBuf },
    SearchFiles { query: String },
    WriteFile { path: PathBuf, content: String },
    RunCommand { command: String },
}

impl Action {
    /// Validates the name and arguments received from the model.
    pub fn parse(name: &str, arguments: &Value, workspace: &Path) -> Result<Self, String> {
        let path = |key: &str| -> Result<PathBuf, String> {
            resolve_in_workspace(workspace, &text_argument(arguments, key)?)
        };
        match name {
            "list_directory" => Ok(Self::ListDirectory {
                path: path("path")?,
            }),
            "read_file" => Ok(Self::ReadFile {
                path: path("path")?,
            }),
            "search_files" => Ok(Self::SearchFiles {
                query: text_argument(arguments, "query")?,
            }),
            "write_file" => Ok(Self::WriteFile {
                path: path("path")?,
                content: text_argument(arguments, "content")?,
            }),
            "run_command" => Ok(Self::RunCommand {
                command: text_argument(arguments, "command")?,
            }),
            _ => Err(format!("unknown tool: {name}")),
        }
    }

    /// Risk level used by the permission rules.
    pub fn risk(&self) -> Risk {
        match self {
            Self::ListDirectory { .. } | Self::ReadFile { .. } | Self::SearchFiles { .. } => {
                Risk::Read
            }
            Self::WriteFile { .. } => Risk::Write,
            Self::RunCommand { .. } => Risk::Execute,
        }
    }

    /// Exact description of the effect, shown to the user.
    pub fn describe(&self) -> String {
        match self {
            Self::ListDirectory { path } => format!("Listar {}", display_path(path)),
            Self::ReadFile { path } => format!("Leer {}", display_path(path)),
            Self::SearchFiles { query } => format!("Buscar «{query}»"),
            Self::WriteFile { path, content } => {
                format!("Escribir {}\n\n{content}", display_path(path))
            }
            Self::RunCommand { command } => format!("Ejecutar en PowerShell\n\n{command}"),
        }
    }

    /// Runs the call. Permission must have been granted beforehand.
    pub async fn execute(&self, environment: &Environment) -> Result<String, String> {
        match self {
            Self::ListDirectory { path } => list_directory(path),
            Self::ReadFile { path } => read_file(path),
            Self::SearchFiles { query } => Ok(search_files(&environment.workspace, query)),
            Self::WriteFile { path, content } => write_file(path, content, &environment.backups),
            Self::RunCommand { command } => run_command(command, &environment.workspace).await,
        }
    }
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
    let path: Schema = json_schema!({
        "type": "object",
        "properties": { "path": { "type": "string" } },
        "required": ["path"]
    });
    let query: Schema = json_schema!({
        "type": "object",
        "properties": { "query": { "type": "string" } },
        "required": ["query"]
    });
    let path_and_content: Schema = json_schema!({
        "type": "object",
        "properties": { "path": { "type": "string" }, "content": { "type": "string" } },
        "required": ["path", "content"]
    });
    let command: Schema = json_schema!({
        "type": "object",
        "properties": { "command": { "type": "string" } },
        "required": ["command"]
    });
    vec![
        definition(
            "list_directory",
            "List a folder of the workspace. Use '.' for its root.",
            path.clone(),
        ),
        definition("read_file", "Read a text file of the workspace.", path),
        definition(
            "search_files",
            "Find text in file names and file contents of the workspace.",
            query,
        ),
        definition(
            "write_file",
            "Create or replace a text file of the workspace with the full content.",
            path_and_content,
        ),
        definition(
            "run_command",
            "Run a PowerShell command in the workspace. The user must approve it.",
            command,
        ),
    ]
}

/// Builds one function definition.
fn definition(name: &str, description: &str, parameters: Schema) -> ToolInfo {
    ToolInfo {
        tool_type: ToolType::Function,
        function: ToolFunctionInfo {
            name: name.to_string(),
            description: description.to_string(),
            parameters,
        },
    }
}

/// Extracts a required string argument.
fn text_argument(arguments: &Value, key: &str) -> Result<String, String> {
    let object: &Map<String, Value> = arguments
        .as_object()
        .ok_or_else(|| "arguments must be an object".to_string())?;
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("missing string argument: {key}"))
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

/// Reads the beginning of a file as text.
fn read_file(path: &Path) -> Result<String, String> {
    let file: File = File::open(path).map_err(|error: std::io::Error| error.to_string())?;
    let mut bytes: Vec<u8> = Vec::new();
    file.take(MAX_OUTPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error: std::io::Error| error.to_string())?;
    Ok(truncate(String::from_utf8_lossy(&bytes).into_owned()))
}

/// Searches names and contents without following links.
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
                return truncate(matches.join("\n"));
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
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

/// Adds the name match or the first matching line of one file.
fn search_file(path: &Path, workspace: &Path, needle: &str, matches: &mut Vec<String>) {
    let relative: String = path
        .strip_prefix(workspace)
        .unwrap_or(path)
        .display()
        .to_string();
    if relative.to_lowercase().contains(needle) {
        matches.push(relative);
        return;
    }
    let is_small: bool = fs::metadata(path)
        .is_ok_and(|metadata: fs::Metadata| metadata.len() <= MAX_SEARCHED_FILE_BYTES);
    if !is_small {
        return;
    }
    let Ok(content) = fs::read_to_string(path) else {
        return;
    };
    let found: Option<(usize, &str)> = content
        .lines()
        .enumerate()
        .find(|(_, line): &(usize, &str)| line.to_lowercase().contains(needle));
    if let Some((index, line)) = found {
        matches.push(format!("{relative}:{}: {}", index + 1, line.trim()));
    }
}

/// Writes a file, keeping a copy of the previous version when there is one.
fn write_file(path: &Path, content: &str, backups: &Path) -> Result<String, String> {
    if path.is_file() {
        back_up(path, backups)
            .map_err(|error: std::io::Error| format!("backup failed, not written: {error}"))?;
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error: std::io::Error| error.to_string())?;
    }
    fs::write(path, content).map_err(|error: std::io::Error| error.to_string())?;
    Ok(format!("written: {}", display_path(path)))
}

/// Copies a file into the backup folder under a timestamped name.
fn back_up(path: &Path, backups: &Path) -> std::io::Result<()> {
    let timestamp: u128 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let name: String = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    fs::create_dir_all(backups)?;
    fs::copy(path, backups.join(format!("{timestamp}-{name}")))?;
    Ok(())
}

/// Runs a PowerShell command and returns its exit code and output.
async fn run_command(command: &str, workspace: &Path) -> Result<String, String> {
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

    Ok(truncate(format!(
        "{}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )))
}
