//! Reads the translations of the catalogs for the texts that the Rust code shows or
//! recognizes, so that the source only holds English.
//!
//! A text is found by its context and its English wording. One that lists several words or
//! phrases separates them with `|`.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Catalog of each translated language, by its code.
const CATALOGS: [(&str, &str); 4] = [
    ("es", include_str!("../translations/es/LC_MESSAGES/koi.po")),
    ("fr", include_str!("../translations/fr/LC_MESSAGES/koi.po")),
    ("ja", include_str!("../translations/ja/LC_MESSAGES/koi.po")),
    ("zh", include_str!("../translations/zh/LC_MESSAGES/koi.po")),
];

/// Translations of a catalog, by context and English text.
type Entries = HashMap<(String, String), String>;

/// Every catalog, read once.
static TRANSLATED: LazyLock<Vec<(&str, Entries)>> = LazyLock::new(|| {
    CATALOGS
        .iter()
        .map(|(language, catalog): &(&str, &str)| (*language, entries(catalog)))
        .collect()
});

/// The text in the language with that code, or in English if it has no translation.
pub fn translate(language: &str, context: &str, english: &'static str) -> &'static str {
    let key: (String, String) = (context.to_string(), english.to_string());
    TRANSLATED
        .iter()
        .find(|(code, _): &&(&str, Entries)| *code == language)
        .and_then(|(_, entries): &(&str, Entries)| entries.get(&key))
        .map_or(english, String::as_str)
}

/// The parts of a list in English and in every language that translates it, to recognize
/// what the user or the model writes in any of them.
pub fn variants(context: &str, english: &'static str) -> Vec<&'static str> {
    std::iter::once(english)
        .chain(
            TRANSLATED
                .iter()
                .map(|(code, _): &(&str, Entries)| translate(code, context, english)),
        )
        .flat_map(|list: &'static str| list.split('|'))
        .collect()
}

/// Whether the word is one of those keywords, in English or any translation.
pub fn is_keyword(english: &'static str, word: &str) -> bool {
    variants("Keyword", english).contains(&word)
}

/// The translations of a catalog that have a context.
fn entries(catalog: &str) -> Entries {
    let mut found: Entries = HashMap::new();
    let mut context: String = String::new();
    let mut english: String = String::new();
    let mut translated: String = String::new();
    let mut field: Option<&mut String> = None;
    for line in catalog.lines().map(str::trim).chain([""]) {
        if line.is_empty() {
            field = None;
            if !context.is_empty() && !translated.is_empty() {
                let key: (String, String) =
                    (std::mem::take(&mut context), std::mem::take(&mut english));
                found.insert(key, std::mem::take(&mut translated));
            }
            context.clear();
            english.clear();
            translated.clear();
            continue;
        }
        let text: &str = if let Some(text) = line.strip_prefix("msgctxt ") {
            field = Some(&mut context);
            text
        } else if let Some(text) = line.strip_prefix("msgid ") {
            field = Some(&mut english);
            text
        } else if let Some(text) = line.strip_prefix("msgstr ") {
            field = Some(&mut translated);
            text
        } else {
            line
        };
        if let Some(field) = field.as_mut() {
            field.push_str(&unquoted(text));
        }
    }
    found
}

/// The content of a quoted string of a catalog, without its escapes.
fn unquoted(text: &str) -> String {
    let Some(inner) = text
        .strip_prefix('"')
        .and_then(|rest: &str| rest.strip_suffix('"'))
    else {
        return String::new();
    };
    let mut plain: String = String::with_capacity(inner.len());
    let mut characters: std::str::Chars<'_> = inner.chars();
    while let Some(next) = characters.next() {
        if next != '\\' {
            plain.push(next);
            continue;
        }
        match characters.next() {
            Some('n') => plain.push('\n'),
            Some('t') => plain.push('\t'),
            Some(other) => plain.push(other),
            None => {}
        }
    }
    plain
}
