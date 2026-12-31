//! Files of the working folder that a message names with `@`: they are suggested while it
//! is typed and attached when it is sent.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use crate::tools::{is_generated, is_hidden};

/// Most files of the folder that can be suggested or mentioned.
const MAX_FILES: usize = 5_000;

/// Most suggestions shown at once.
const MAX_SUGGESTIONS: usize = 6;

/// Signs that may follow a mention without being part of the file name.
const TRAILING_SIGNS: &str = ",.;:!?)]\"'";

/// Paths of the files under the folder, relative to it and separated by `/`, with the less
/// deeply nested ones first.
pub fn files(workspace: &Path) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut folders: VecDeque<PathBuf> = VecDeque::from([workspace.to_path_buf()]);
    while let Some(folder) = folders.pop_front() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            if found.len() >= MAX_FILES {
                return found;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if is_hidden(&entry) {
                continue;
            }
            let path: PathBuf = entry.path();
            if file_type.is_dir() && !is_generated(&entry) {
                folders.push_back(path);
            } else if file_type.is_file()
                && let Ok(relative) = path.strip_prefix(workspace)
            {
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found
}

/// What is typed after the `@` of a mention that ends the text, if there is one.
pub fn typed(text: &str) -> Option<&str> {
    let start: usize = text.rfind('@')?;
    let opens_word: bool = text[..start]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    let query: &str = &text[start + 1..];
    (opens_word && !query.contains(char::is_whitespace)).then_some(query)
}

/// Files that match what is typed, those whose name starts with it first. There are none
/// once it is already the whole path of the only match.
pub fn suggestions(files: &[String], query: &str) -> Vec<String> {
    let needle: String = query.to_lowercase();
    let mut matches: Vec<&String> = files
        .iter()
        .filter(|file: &&String| file.to_lowercase().contains(&needle))
        .collect();
    matches.sort_by_key(|file: &&String| !name(file).to_lowercase().starts_with(&needle));
    if matches.len() == 1 && matches[0] == query {
        return Vec::new();
    }
    matches.into_iter().take(MAX_SUGGESTIONS).cloned().collect()
}

/// The text with the mention that ends it replaced by the chosen file.
pub fn complete(text: &str, file: &str) -> String {
    let start: usize = text.rfind('@').unwrap_or(text.len());
    format!("{}@{file} ", &text[..start])
}

/// Files that the message mentions, by their path or by a name that no other file has.
pub fn mentioned(message: &str, workspace: &Path) -> Vec<PathBuf> {
    if !message.contains('@') {
        return Vec::new();
    }
    let files: Vec<String> = files(workspace);
    let is_unique = |wanted: &str| -> bool {
        files
            .iter()
            .filter(|file: &&String| name(file) == wanted)
            .count()
            == 1
    };
    files
        .iter()
        .filter(|file: &&String| {
            mentions(message, file) || is_unique(name(file)) && mentions(message, name(file))
        })
        .map(|file: &String| {
            file.split('/')
                .fold(workspace.to_path_buf(), |path: PathBuf, part: &str| {
                    path.join(part)
                })
        })
        .collect()
}

/// Last part of a relative path.
fn name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

/// Whether the message has `@` followed by the target as a whole word.
fn mentions(message: &str, target: &str) -> bool {
    let mention: String = format!("@{target}");
    message.match_indices(&mention).any(|(start, _)| {
        let rest: &str = message[start + mention.len()..]
            .trim_start_matches(|sign: char| TRAILING_SIGNS.contains(sign));
        rest.chars().next().is_none_or(char::is_whitespace)
    })
}
