//! The files that Koi created, edited and deleted while answering.
//!
//! The text of a file is remembered before Koi touches it and compared with what it holds
//! when the reply ends. Binary files and large ones are left out.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::tools::is_hidden;

/// Folders that hold what is built or downloaded, which a command may fill.
const SKIPPED_FOLDERS: [&str; 2] = ["target", "node_modules"];

/// Most files of a folder that are remembered before a command.
const MAX_FILES: usize = 3_000;

/// Largest file that is compared, in bytes.
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// Most text of a folder that is remembered before a command, in bytes.
const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;

/// Unchanged lines shown around a changed one.
const CONTEXT_LINES: usize = 2;

/// Most lines shown of the changes of one file.
const SHOWN_LINES: usize = 80;

/// Longest part of a line that is shown, in characters.
const SHOWN_CHARS: usize = 200;

/// Largest comparison worked out line by line, as old lines times new lines.
const COMPARED_CELLS: usize = 4_000_000;

/// What stands for the lines that are not shown.
const GAP: &str = "…";

/// What happened to a file.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum FileStatus {
    Created,
    Edited,
    Deleted,
}

/// The changes of one file. Each line starts with `+`, `-` or a space, or is a gap.
#[derive(Clone, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub status: FileStatus,
    pub added: usize,
    pub removed: usize,
    pub lines: Vec<String>,
}

/// The files of a folder, without the text of those that are not compared.
type Scan = HashMap<PathBuf, Option<String>>;

/// What the files touched in the reply held before it, `None` for those that did not
/// exist, and the folder remembered while a command runs.
#[derive(Default)]
pub struct Journal {
    originals: BTreeMap<PathBuf, Option<String>>,
    before_command: Option<(PathBuf, Scan)>,
}

impl Journal {
    /// Remembers a file that is about to be written.
    pub fn watch_file(&mut self, path: &Path) {
        if let Some(content) = content_of(path) {
            self.originals.entry(path.to_path_buf()).or_insert(content);
        }
    }

    /// Remembers a folder where a command is about to change files. A folder too large
    /// to remember is not watched.
    pub fn watch_folder(&mut self, folder: &Path) {
        self.before_command = scan(folder).map(|files: Scan| (folder.to_path_buf(), files));
    }

    /// Notes what the command changed in the watched folder, if one was being watched.
    pub fn settle(&mut self) {
        let Some((folder, before)) = self.before_command.take() else {
            return;
        };
        let Some(after) = scan(&folder) else {
            return;
        };
        for path in after.keys() {
            if !before.contains_key(path) {
                self.originals.entry(path.clone()).or_insert(None);
            }
        }
        for (path, text) in before {
            if text.is_some() && after.get(&path) != Some(&text) {
                self.originals.entry(path).or_insert(text);
            }
        }
    }

    /// The changes of the files touched since the last call, named from `folder`.
    pub fn take(&mut self, folder: &Path) -> Vec<FileChange> {
        self.settle();
        std::mem::take(&mut self.originals)
            .into_iter()
            .filter_map(|(path, before): (PathBuf, Option<String>)| {
                let after: Option<String> = content_of(&path)?;
                let name: String = path
                    .strip_prefix(folder)
                    .unwrap_or(&path)
                    .display()
                    .to_string()
                    .replace('\\', "/");
                change(name, before, after)
            })
            .collect()
    }
}

/// What a file holds, `Some(None)` if it does not exist and `None` if it is not compared.
fn content_of(path: &Path) -> Option<Option<String>> {
    if !path.exists() {
        return Some(None);
    }
    let small: bool =
        fs::metadata(path).is_ok_and(|metadata: fs::Metadata| metadata.len() <= MAX_FILE_BYTES);
    if !small {
        return None;
    }
    fs::read_to_string(path).ok().map(Some)
}

/// Reads the files of a folder, or nothing if they are too many or hold too much text.
fn scan(folder: &Path) -> Option<Scan> {
    let mut files: Scan = Scan::new();
    let mut size: usize = 0;
    let mut folders: Vec<PathBuf> = vec![folder.to_path_buf()];
    while let Some(current) = folders.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let name: String = entry.file_name().to_string_lossy().into_owned();
            if file_type.is_dir() {
                if !is_hidden(&entry) && !SKIPPED_FOLDERS.contains(&name.as_str()) {
                    folders.push(entry.path());
                }
                continue;
            }
            let text: Option<String> = content_of(&entry.path()).flatten();
            size += text.as_ref().map_or(0, String::len);
            files.insert(entry.path(), text);
            if files.len() > MAX_FILES || size > MAX_TOTAL_BYTES {
                return None;
            }
        }
    }
    Some(files)
}

/// How a file differs, or nothing if it holds the same.
fn change(path: String, before: Option<String>, after: Option<String>) -> Option<FileChange> {
    let status: FileStatus = match (&before, &after) {
        (None, Some(_)) => FileStatus::Created,
        (Some(_), None) => FileStatus::Deleted,
        (Some(old), Some(new)) if old != new => FileStatus::Edited,
        _ => return None,
    };
    let compared: Vec<String> = compare(
        &before.unwrap_or_default().lines().collect::<Vec<&str>>(),
        &after.unwrap_or_default().lines().collect::<Vec<&str>>(),
    );
    let count = |sign: char| -> usize {
        compared
            .iter()
            .filter(|line: &&String| line.starts_with(sign))
            .count()
    };
    Some(FileChange {
        path,
        status,
        added: count('+'),
        removed: count('-'),
        lines: excerpt(&compared),
    })
}

/// Every line of both versions, marked as kept, removed or added.
fn compare(old: &[&str], new: &[&str]) -> Vec<String> {
    let start: usize = old
        .iter()
        .zip(new)
        .take_while(|(left, right): &(&&str, &&str)| left == right)
        .count();
    let end: usize = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(left, right): &(&&str, &&str)| left == right)
        .count();
    let kept = |line: &&str| format!(" {line}");
    let mut lines: Vec<String> = old[..start].iter().map(kept).collect();
    lines.extend(compare_middle(
        &old[start..old.len() - end],
        &new[start..new.len() - end],
    ));
    lines.extend(old[old.len() - end..].iter().map(kept));
    lines
}

/// Marks the lines of two texts that differ at both ends, keeping the longest run of
/// lines that both have in the same order.
fn compare_middle(old: &[&str], new: &[&str]) -> Vec<String> {
    let removed = |line: &&str| format!("-{line}");
    let added = |line: &&str| format!("+{line}");
    if old.len().saturating_mul(new.len()) > COMPARED_CELLS {
        return old
            .iter()
            .map(removed)
            .chain(new.iter().map(added))
            .collect();
    }
    let width: usize = new.len() + 1;
    let mut common: Vec<u32> = vec![0; (old.len() + 1) * width];
    for row in (0..old.len()).rev() {
        for column in (0..new.len()).rev() {
            common[row * width + column] = if old[row] == new[column] {
                common[(row + 1) * width + column + 1] + 1
            } else {
                common[(row + 1) * width + column].max(common[row * width + column + 1])
            };
        }
    }
    let mut lines: Vec<String> = Vec::new();
    let (mut row, mut column): (usize, usize) = (0, 0);
    while row < old.len() && column < new.len() {
        if old[row] == new[column] {
            lines.push(format!(" {}", old[row]));
            (row, column) = (row + 1, column + 1);
        } else if common[(row + 1) * width + column] >= common[row * width + column + 1] {
            lines.push(removed(&old[row]));
            row += 1;
        } else {
            lines.push(added(&new[column]));
            column += 1;
        }
    }
    lines.extend(old[row..].iter().map(removed));
    lines.extend(new[column..].iter().map(added));
    lines
}

/// The changed lines with a few around them, with gaps in place of the rest.
fn excerpt(lines: &[String]) -> Vec<String> {
    let changed = |line: &String| line.starts_with(['+', '-']);
    let mut shown: Vec<String> = Vec::new();
    let mut skipped: bool = false;
    for (index, line) in lines.iter().enumerate() {
        let from: usize = index.saturating_sub(CONTEXT_LINES);
        let to: usize = (index + CONTEXT_LINES + 1).min(lines.len());
        if !lines[from..to].iter().any(changed) {
            skipped = true;
            continue;
        }
        if skipped && !shown.is_empty() {
            shown.push(GAP.to_string());
        }
        skipped = false;
        if shown.len() >= SHOWN_LINES {
            shown.push(GAP.to_string());
            break;
        }
        shown.push(line.chars().take(SHOWN_CHARS).collect());
    }
    shown
}
