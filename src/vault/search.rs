//! Which entries answer a search.

use crate::vault::entry::Entry;

/// Whether the title, user name or address of the entry holds the query, without regard to
/// case or accents.
pub fn matches(entry: &Entry, query: &str) -> bool {
    let query: String = fold(query.trim());
    [&entry.title, &entry.username, &entry.url]
        .iter()
        .any(|text: &&String| fold(text).contains(&query))
}

/// The text in lowercase and without the accents of the Latin alphabet.
pub fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|letter: char| match letter {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            other => other,
        })
        .collect()
}
