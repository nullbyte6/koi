//! Finds programs, folders and files anywhere on the PC and opens them.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

/// Windows process creation flag that prevents a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Longest time spent looking through the folders of the PC.
const SEARCH_TIME: Duration = Duration::from_secs(5);

/// Most candidates offered when a name is not enough to choose.
const MAX_CANDIDATES: usize = 10;

/// Folders that are not searched, because they only hold files of programs.
const SKIPPED_FOLDERS: [&str; 5] = [
    "appdata",
    "node_modules",
    "programdata",
    "target",
    "windows",
];

/// Something that can be opened.
pub enum Target {
    Program { name: String, id: String },
    Folder(PathBuf),
    File(PathBuf),
}

impl Target {
    /// Target at an existing path.
    fn at(path: PathBuf) -> Self {
        if path.is_dir() {
            Self::Folder(path)
        } else {
            Self::File(path)
        }
    }

    /// Text that identifies the target to the user and the model.
    pub fn label(&self) -> String {
        match self {
            Self::Program { name, .. } => name.clone(),
            Self::Folder(path) | Self::File(path) => path.display().to_string(),
        }
    }
}

/// Matches of a name, keeping the exact ones apart from those that only contain it.
#[derive(Default)]
struct Matches {
    exact: Vec<Target>,
    partial: Vec<Target>,
}

impl Matches {
    /// Keeps the target if any of its names matches `wanted`, which is in lowercase.
    fn offer(&mut self, wanted: &str, names: &[&str], target: impl FnOnce() -> Target) {
        let names: Vec<String> = names
            .iter()
            .map(|name: &&str| name.to_lowercase())
            .collect();
        if names.iter().any(|name: &String| name == wanted) {
            self.exact.push(target());
        } else if self.partial.len() < MAX_CANDIDATES
            && names.iter().any(|name: &String| name.contains(wanted))
        {
            self.partial.push(target());
        }
    }
}

/// Resolves a name or a full path into the single thing it refers to.
///
/// Installed programs are looked up before folders and files. When the name fits several
/// things, the error lists them so that one can be asked for by its full path.
pub fn resolve(requested: &str) -> Result<Target, String> {
    let requested: &str = requested.trim().trim_matches('"');
    if requested.is_empty() {
        return Err("give the name of what to open".to_string());
    }
    if requested.starts_with(r"\\") || requested.starts_with("//") {
        return Err("network paths cannot be opened".to_string());
    }
    let path: &Path = Path::new(requested);
    if path.is_absolute() && path.exists() {
        return Ok(Target::at(path.to_path_buf()));
    }

    let wanted: String = requested.to_lowercase();
    let mut matches: Matches = Matches::default();
    match_programs(&wanted, &mut matches)?;
    if matches.exact.is_empty() {
        match_paths(&wanted, &mut matches);
    }
    choose(requested, matches)
}

/// Picks the only match, or explains why there is not exactly one.
fn choose(requested: &str, matches: Matches) -> Result<Target, String> {
    let mut candidates: Vec<Target> = if matches.exact.is_empty() {
        matches.partial
    } else {
        matches.exact
    };
    match candidates.len() {
        0 => Err(format!("nothing called '{requested}' was found")),
        1 => Ok(candidates.remove(0)),
        _ => {
            let labels: Vec<String> = candidates
                .iter()
                .take(MAX_CANDIDATES)
                .map(|target: &Target| target.label())
                .collect();
            Err(format!(
                "several things match '{requested}'; ask the user which one:\n{}",
                labels.join("\n")
            ))
        }
    }
}

/// Matches the programs of the Start menu, including those from the Microsoft Store.
fn match_programs(wanted: &str, matches: &mut Matches) -> Result<(), String> {
    let script: &str = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
        Get-StartApps | ForEach-Object { $_.Name + [char]9 + $_.AppID }";
    let output: Output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error: std::io::Error| error.to_string())?;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some((name, id)) = line.split_once('\t') {
            matches.offer(wanted, &[name], || Target::Program {
                name: name.to_string(),
                id: id.to_string(),
            });
        }
    }
    Ok(())
}

/// Matches folders and files level by level, from the home folder and every drive.
///
/// It stops after the first level with an exact match, or when its time is over.
fn match_paths(wanted: &str, matches: &mut Matches) {
    let deadline: Instant = Instant::now() + SEARCH_TIME;
    let home: Option<PathBuf> = dirs::home_dir();
    let mut level: Vec<PathBuf> = home.clone().into_iter().collect();
    level.extend(
        ('C'..='Z')
            .map(|letter: char| PathBuf::from(format!(r"{letter}:\")))
            .filter(|drive: &PathBuf| drive.is_dir()),
    );

    while !level.is_empty() && matches.exact.is_empty() {
        let mut next: Vec<PathBuf> = Vec::new();
        for folder in level {
            if Instant::now() >= deadline {
                return;
            }
            match_folder(&folder, home.as_deref(), wanted, matches, &mut next);
        }
        level = next;
    }
}

/// Matches the entries of one folder and collects the subfolders still to be searched.
fn match_folder(
    folder: &Path,
    home: Option<&Path>,
    wanted: &str,
    matches: &mut Matches,
    subfolders: &mut Vec<PathBuf>,
) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path: PathBuf = entry.path();
        let name: String = entry.file_name().to_string_lossy().into_owned();
        let is_hidden: bool = name.starts_with('.') || name.starts_with('$');
        if is_hidden || SKIPPED_FOLDERS.contains(&name.to_lowercase().as_str()) {
            continue;
        }
        let stem: String = path
            .file_stem()
            .map(|stem: &std::ffi::OsStr| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        matches.offer(wanted, &[&name, &stem], || Target::at(path.clone()));
        if file_type.is_dir() && home != Some(path.as_path()) {
            subfolders.push(path);
        }
    }
}

/// Opens the target as if the user had double-clicked it.
pub fn open(target: &Target) -> Result<String, String> {
    let argument: String = match target {
        Target::Program { id, .. } => format!(r"shell:AppsFolder\{id}"),
        Target::Folder(path) | Target::File(path) => path.display().to_string(),
    };
    Command::new("explorer.exe")
        .raw_arg(format!("\"{argument}\""))
        .spawn()
        .map_err(|error: std::io::Error| error.to_string())?;
    Ok(format!("opened: {}", target.label()))
}
