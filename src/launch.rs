//! Finds programs, folders and files anywhere on the PC and opens them, as well as web
//! pages.

use std::collections::BTreeMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use reqwest::Url;
use serde::{Deserialize, Serialize};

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

/// Installed program, as the Start menu knows it.
#[derive(Serialize, Deserialize)]
struct Program {
    name: String,
    id: String,
}

/// What earlier searches found, stored as JSON so that they are not repeated.
///
/// `paths` maps a requested name, in lowercase, to the folder or file it led to.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Cache {
    programs: Vec<Program>,
    paths: BTreeMap<String, PathBuf>,
}

impl Cache {
    /// Reads the file, starting empty if it is missing or unreadable.
    fn load(file: &Path) -> Self {
        fs::read_to_string(file)
            .ok()
            .and_then(|text: String| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Writes the file, creating its folder if needed.
    fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(file, serde_json::to_string_pretty(self)?)
    }
}

/// Something that can be opened.
pub enum Target {
    Program { name: String, id: String },
    Folder(PathBuf),
    File(PathBuf),
    Page(String),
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
            Self::Page(address) => address.clone(),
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

/// Resolves a name, a full path or a web address into the single thing it refers to.
///
/// The cache file answers first; the PC is only asked for what it does not know. Installed
/// programs come before folders and files. When the name fits several things, the error
/// lists them so that one can be asked for by its full path.
pub fn resolve(requested: &str, cache_file: &Path) -> Result<Target, String> {
    let requested: &str = requested.trim().trim_matches('"');
    if requested.is_empty() {
        return Err("give the name of what to open".to_string());
    }
    if requested.starts_with(r"\\") || requested.starts_with("//") {
        return Err("network paths cannot be opened".to_string());
    }
    if let Some(address) = web_address(requested) {
        return Ok(Target::Page(address));
    }
    let path: &Path = Path::new(requested);
    if path.is_absolute() && path.exists() {
        return Ok(Target::at(path.to_path_buf()));
    }

    let wanted: String = requested.to_lowercase();
    let mut cache: Cache = Cache::load(cache_file);
    let mut matches: Matches = match_programs(&wanted, &cache.programs);
    if matches.exact.is_empty() {
        if let Some(known) = cache
            .paths
            .get(&wanted)
            .filter(|known: &&PathBuf| known.exists())
        {
            return Ok(Target::at(known.clone()));
        }
        cache.programs = installed_programs()?;
        matches = match_programs(&wanted, &cache.programs);
    }
    if matches.exact.is_empty() {
        match_paths(&wanted, &mut matches);
    }
    let target: Result<Target, String> = choose(requested, matches);
    if let Ok(Target::Folder(found) | Target::File(found)) = &target {
        cache.paths.insert(wanted, found.clone());
    }
    let _: std::io::Result<()> = cache.save(cache_file);
    target
}

/// The address of a web page, if that is what was asked for: one that starts with `http://`,
/// `https://` or `www.`.
fn web_address(requested: &str) -> Option<String> {
    let lowercase: String = requested.to_ascii_lowercase();
    let complete: String = if lowercase.starts_with("www.") {
        format!("https://{requested}")
    } else if lowercase.starts_with("http://") || lowercase.starts_with("https://") {
        requested.to_string()
    } else {
        return None;
    };
    Url::parse(&complete).ok().map(String::from)
}

/// Brings the cached list of installed programs up to date.
pub fn refresh_programs(cache_file: &Path) -> Result<(), String> {
    let programs: Vec<Program> = installed_programs()?;
    let mut cache: Cache = Cache::load(cache_file);
    cache.programs = programs;
    cache
        .save(cache_file)
        .map_err(|error: std::io::Error| error.to_string())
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

/// Asks Windows for the programs of the Start menu, including those from the Microsoft Store.
fn installed_programs() -> Result<Vec<Program>, String> {
    let script: &str = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
        Get-StartApps | ForEach-Object { $_.Name + [char]9 + $_.AppID }";
    let output: Output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error: std::io::Error| error.to_string())?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line: &str| line.split_once('\t'))
        .map(|(name, id): (&str, &str)| Program {
            name: name.to_string(),
            id: id.to_string(),
        })
        .collect())
}

/// Matches the programs whose name fits `wanted`, which is in lowercase.
fn match_programs(wanted: &str, programs: &[Program]) -> Matches {
    let mut matches: Matches = Matches::default();
    for program in programs {
        matches.offer(wanted, &[&program.name], || Target::Program {
            name: program.name.clone(),
            id: program.id.clone(),
        });
    }
    matches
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
    match target {
        Target::Program { id, .. } => open_address(&format!(r"shell:AppsFolder\{id}"))?,
        Target::Folder(path) | Target::File(path) => open_address(&path.display().to_string())?,
        Target::Page(address) => {
            open_web_page(address)?;
            return Ok(format!(
                "Done: {address} is now open in the user's browser."
            ));
        }
    }
    Ok(format!("opened: {}", target.label()))
}

/// Opens a web address in the default browser, keeping its query as it is.
pub fn open_web_page(address: &str) -> Result<(), String> {
    Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", address])
        .spawn()
        .map_err(|error: std::io::Error| error.to_string())?;
    Ok(())
}

/// Hands a path or an address to Windows, which opens it with the program in charge.
pub(crate) fn open_address(address: &str) -> Result<(), String> {
    Command::new("explorer.exe")
        .raw_arg(format!("\"{address}\""))
        .spawn()
        .map_err(|error: std::io::Error| error.to_string())?;
    Ok(())
}
