//! Takes the text out of PDF and Word documents.

use std::fs::{self, File};
use std::io::Read;
use std::panic;
use std::path::Path;

use zip::ZipArchive;
use zip::result::ZipError;

/// Largest document that is read, in bytes.
const MAX_DOCUMENT_BYTES: u64 = 64_000_000;

/// Most bytes of the unpacked body of a Word document that are read.
const MAX_BODY_BYTES: u64 = 32_000_000;

/// File inside a Word document that holds its text.
const WORD_BODY: &str = "word/document.xml";

/// Whether the file is a document whose text is read with [`text_of`].
pub fn is_document(path: &Path) -> bool {
    matches!(extension(path).as_str(), "pdf" | "docx")
}

/// The text of a PDF or Word document.
pub fn text_of(path: &Path) -> Result<String, String> {
    let size: u64 = fs::metadata(path)
        .map_err(|error: std::io::Error| error.to_string())?
        .len();
    if size > MAX_DOCUMENT_BYTES {
        return Err("the document is too large to read".to_string());
    }
    let text: String = if extension(path) == "pdf" {
        pdf_text(path)?
    } else {
        word_text(path)?
    };
    if text.trim().is_empty() {
        return Err("the document has no text, it may be made of scanned pictures".to_string());
    }
    Ok(text)
}

/// The extension of a path, in lower case.
fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

/// The text of a PDF. The library panics on some damaged files, which is reported as any
/// other failure.
fn pdf_text(path: &Path) -> Result<String, String> {
    let bytes: Vec<u8> = fs::read(path).map_err(|error: std::io::Error| error.to_string())?;
    panic::catch_unwind(|| pdf_extract::extract_text_from_mem(&bytes))
        .map_err(|_: Box<dyn std::any::Any + Send>| "the PDF is damaged".to_string())?
        .map_err(|error: pdf_extract::OutputError| format!("cannot read the PDF: {error}"))
}

/// The text of a Word document, one line for each paragraph.
fn word_text(path: &Path) -> Result<String, String> {
    let describe = |error: ZipError| format!("cannot read the Word document: {error}");
    let file: File = File::open(path).map_err(|error: std::io::Error| error.to_string())?;
    let mut archive: ZipArchive<File> = ZipArchive::new(file).map_err(describe)?;
    let mut body: String = String::new();
    archive
        .by_name(WORD_BODY)
        .map_err(describe)?
        .take(MAX_BODY_BYTES)
        .read_to_string(&mut body)
        .map_err(|error: std::io::Error| error.to_string())?;
    Ok(plain_text(&body))
}

/// The text inside the runs of the XML of a Word document, with its tabs and line breaks.
fn plain_text(xml: &str) -> String {
    let mut text: String = String::new();
    let mut in_run: bool = false;
    for piece in xml.split('<') {
        let Some((tag, after)) = piece.split_once('>') else {
            continue;
        };
        let name: &str = tag
            .split([' ', '/'])
            .find(|part: &&str| !part.is_empty())
            .unwrap_or_default();
        match name {
            "w:t" => in_run = !tag.starts_with('/') && !tag.ends_with('/'),
            "w:tab" => text.push('\t'),
            "w:br" => text.push('\n'),
            "w:p" if tag.starts_with('/') => text.push('\n'),
            _ => {}
        }
        if in_run {
            text.push_str(&unescape(after));
        }
    }
    text
}

/// Text of XML with its five predefined entities and its numbered ones resolved.
fn unescape(text: &str) -> String {
    let mut plain: String = String::new();
    let mut rest: &str = text;
    while let Some((before, after)) = rest.split_once('&') {
        plain.push_str(before);
        let Some((entity, following)) = after.split_once(';') else {
            plain.push('&');
            rest = after;
            continue;
        };
        match entity {
            "amp" => plain.push('&'),
            "lt" => plain.push('<'),
            "gt" => plain.push('>'),
            "quot" => plain.push('"'),
            "apos" => plain.push('\''),
            _ => {
                let number: Option<u32> = match entity.strip_prefix("#x") {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => entity
                        .strip_prefix('#')
                        .and_then(|decimal: &str| decimal.parse().ok()),
                };
                plain.extend(number.and_then(char::from_u32));
            }
        }
        rest = following;
    }
    plain.push_str(rest);
    plain
}
