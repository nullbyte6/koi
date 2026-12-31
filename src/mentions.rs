//! Files of the working folder that a message names with `@`: they are suggested while it
//! is typed and attached when it is sent.

use std::collections::VecDeque;
use std::fs;
use std::ops::Range;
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

/// Where what was just written ends, found by comparing the text before and after.
pub fn edit_end(old: &str, new: &str) -> usize {
    let prefix: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(before, after): &(char, char)| before == after)
        .map(|(_, after): (char, char)| after.len_utf8())
        .sum();
    let suffix: usize = old[prefix..]
        .chars()
        .rev()
        .zip(new[prefix..].chars().rev())
        .take_while(|(before, after): &(char, char)| before == after)
        .map(|(_, after): (char, char)| after.len_utf8())
        .sum();
    new.len() - suffix
}

/// What is typed after the `@` of a mention that ends the text, if there is one.
pub fn typed(text: &str) -> Option<&str> {
    let start: usize = text.rfind('@')?;
    let query: &str = &text[start + 1..];
    (opens_word(text, start) && !query.contains(char::is_whitespace)).then_some(query)
}

/// Whether a word can start at this position of the text.
fn opens_word(text: &str, position: usize) -> bool {
    text[..position]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace)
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

/// The text with the mention that ends at `cursor` replaced by the chosen file, and where
/// the cursor goes then.
pub fn complete(text: &str, cursor: usize, file: &str) -> (String, usize) {
    let (before, after): (&str, &str) = text.split_at(cursor);
    let start: usize = before.rfind('@').unwrap_or(before.len());
    let head: String = format!("{}@{file} ", &before[..start]);
    let end: usize = head.len();
    let rest: &str = after.strip_prefix(' ').unwrap_or(after);
    (head + rest, end)
}

/// Files that the message mentions.
pub fn mentioned(message: &str, workspace: &Path) -> Vec<PathBuf> {
    if !message.contains('@') {
        return Vec::new();
    }
    let files: Vec<String> = files(workspace);
    found(message, &files)
        .into_iter()
        .map(|(_, file): (Range<usize>, &String)| {
            file.split('/')
                .fold(workspace.to_path_buf(), |path: PathBuf, part: &str| {
                    path.join(part)
                })
        })
        .collect()
}

/// Markdown that shows only the mentions of a line, in the color, over the line itself.
pub fn marked(line: &str, files: &[String], color: &str) -> String {
    let mut ranges: Vec<Range<usize>> = found(line, files)
        .into_iter()
        .map(|(range, _): (Range<usize>, &String)| range)
        .collect();
    ranges.sort_by_key(|range: &Range<usize>| range.start);
    let mut markdown: String = String::new();
    let mut inside: Option<usize> = None;
    let mut leading: bool = true;
    for (position, sign) in line.char_indices() {
        if let Some(range) = ranges.iter().find(|range| range.start == position) {
            markdown.push_str(&format!("<font color=\"{color}\">"));
            inside = Some(range.end);
        }
        leading = leading && sign == ' ';
        if leading {
            markdown.push_str("&nbsp;");
        } else {
            if sign.is_ascii_punctuation() {
                markdown.push('\\');
            }
            markdown.push(sign);
        }
        if inside == Some(position + sign.len_utf8()) {
            markdown.push_str("</font>");
            inside = None;
        }
    }
    if markdown.is_empty() {
        markdown.push_str("&nbsp;");
    }
    markdown
}

/// Each file that the message mentions, by its path or by a name that no other file has,
/// with where its first mention is.
fn found<'a>(message: &str, files: &'a [String]) -> Vec<(Range<usize>, &'a String)> {
    let is_unique = |wanted: &str| -> bool {
        files
            .iter()
            .filter(|file: &&String| name(file) == wanted)
            .count()
            == 1
    };
    files
        .iter()
        .filter_map(|file: &String| {
            position(message, file)
                .or_else(|| position(message, name(file)).filter(|_| is_unique(name(file))))
                .map(|range: Range<usize>| (range, file))
        })
        .collect()
}

/// Last part of a relative path.
fn name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

/// Where the message has `@` followed by the target as a whole word.
fn position(message: &str, target: &str) -> Option<Range<usize>> {
    let mention: String = format!("@{target}");
    message
        .match_indices(&mention)
        .map(|(start, _)| start..start + mention.len())
        .find(|range: &Range<usize>| {
            let rest: &str =
                message[range.end..].trim_start_matches(|sign: char| TRAILING_SIGNS.contains(sign));
            opens_word(message, range.start) && rest.chars().next().is_none_or(char::is_whitespace)
        })
}
