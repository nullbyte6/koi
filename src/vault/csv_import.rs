//! Reads the passwords that a browser exports as CSV.

use csv::{ReaderBuilder, StringRecord};

use crate::vault::entry::Entry;

/// Why a file could not be imported.
#[derive(Debug)]
pub enum ImportError {
    NoPasswordColumn,
    Unreadable,
}

impl std::fmt::Display for ImportError {
    /// The message for the user.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPasswordColumn => write!(formatter, "The file has no password column."),
            Self::Unreadable => write!(formatter, "The file is not a readable CSV."),
        }
    }
}

/// The entries of the CSV of Chrome, Edge, Firefox and those with the same column names.
/// Rows without a password are left out.
pub fn parse(content: &[u8]) -> Result<Vec<Entry>, ImportError> {
    let mut reader = ReaderBuilder::new().flexible(true).from_reader(content);
    let headers: StringRecord = reader
        .headers()
        .map_err(|_: csv::Error| ImportError::Unreadable)?
        .clone();
    let column = |names: &[&str]| -> Option<usize> {
        headers.iter().position(|header: &str| {
            let header: &str = header.trim_start_matches('\u{feff}').trim();
            names
                .iter()
                .any(|name: &&str| header.eq_ignore_ascii_case(name))
        })
    };
    let password: usize =
        column(&["password", "login_password"]).ok_or(ImportError::NoPasswordColumn)?;
    let title: Option<usize> = column(&["name", "title"]);
    let username: Option<usize> = column(&["username", "login_username"]);
    let url: Option<usize> = column(&["url", "login_uri"]);
    let notes: Option<usize> = column(&["note", "notes"]);
    let mut entries: Vec<Entry> = Vec::new();
    for record in reader.records() {
        let record: StringRecord = record.map_err(|_: csv::Error| ImportError::Unreadable)?;
        let field = |index: Option<usize>| -> String {
            index
                .and_then(|index: usize| record.get(index))
                .unwrap_or_default()
                .to_string()
        };
        let mut entry: Entry = Entry::default();
        entry.password = field(Some(password));
        if entry.password.is_empty() {
            continue;
        }
        entry.title = field(title);
        entry.username = field(username);
        entry.url = field(url);
        entry.notes = field(notes);
        if entry.title.is_empty() {
            entry.title = host(&entry.url).to_string();
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// The name of the site of an address.
fn host(url: &str) -> &str {
    let rest: &str = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}
