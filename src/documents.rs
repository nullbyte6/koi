//! Takes the text out of PDF and Word documents, spreadsheets and CSV files.

use std::fs::{self, File};
use std::io::Read;
use std::panic;
use std::path::Path;

use calamine::{Data, ExcelDateTime, Reader, Sheets};
use zip::ZipArchive;
use zip::result::ZipError;

/// Largest document that is read, in bytes.
const MAX_DOCUMENT_BYTES: u64 = 64_000_000;

/// Most bytes of the text of a Word document, a spreadsheet or a CSV file that are read.
const MAX_BODY_BYTES: u64 = 32_000_000;

/// File inside a Word document that holds its text.
const WORD_BODY: &str = "word/document.xml";

/// Extensions of the spreadsheets of Excel and of OpenDocument.
const SPREADSHEET_EXTENSIONS: [&str; 5] = ["xlsx", "xlsm", "xlsb", "xls", "ods"];

/// Characters of Windows-1252 from byte 0x80 to 0x9F, where it differs from Unicode. The
/// bytes that it leaves unused stay as they are.
const WINDOWS_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Whether the file is a document whose text is read with [`text_of`].
pub fn is_document(path: &Path) -> bool {
    let extension: String = extension(path);
    matches!(extension.as_str(), "pdf" | "docx" | "csv")
        || SPREADSHEET_EXTENSIONS.contains(&extension.as_str())
}

/// The text of a PDF or Word document, a spreadsheet or a CSV file. Of a large CSV file only
/// the beginning is read.
pub fn text_of(path: &Path) -> Result<String, String> {
    let extension: String = extension(path);
    if extension == "csv" {
        return csv_text(path);
    }
    let size: u64 = fs::metadata(path)
        .map_err(|error: std::io::Error| error.to_string())?
        .len();
    if size > MAX_DOCUMENT_BYTES {
        return Err("the document is too large to read".to_string());
    }
    let text: String = match extension.as_str() {
        "pdf" => pdf_text(path)?,
        "docx" => word_text(path)?,
        _ => spreadsheet_text(path)?,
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

/// The text of a CSV file, which Excel may save in UTF-8, UTF-16 or Windows-1252.
fn csv_text(path: &Path) -> Result<String, String> {
    let file: File = File::open(path).map_err(|error: std::io::Error| error.to_string())?;
    let mut bytes: Vec<u8> = Vec::new();
    file.take(MAX_BODY_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error: std::io::Error| error.to_string())?;
    Ok(decoded(bytes))
}

/// Text in the encoding that its bytes show: UTF-16 with its mark, UTF-8 or else
/// Windows-1252.
fn decoded(bytes: Vec<u8>) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (pairs, _): (&[[u8; 2]], &[u8]) = rest.as_chunks::<2>();
        let units: Vec<u16> = pairs
            .iter()
            .map(|pair: &[u8; 2]| u16::from_le_bytes(*pair))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    match String::from_utf8(bytes) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_string(),
        Err(error) => error
            .as_bytes()
            .iter()
            .map(|byte: &u8| match byte {
                0x80..=0x9F => WINDOWS_1252[usize::from(byte - 0x80)],
                _ => char::from(*byte),
            })
            .collect(),
    }
}

/// Every sheet of a spreadsheet as CSV under its name. The library may panic on damaged
/// files, which is reported as any other failure.
fn spreadsheet_text(path: &Path) -> Result<String, String> {
    panic::catch_unwind(|| sheets_text(path))
        .map_err(|_: Box<dyn std::any::Any + Send>| "the spreadsheet is damaged".to_string())?
}

/// Reads the sheets until their text is long enough.
fn sheets_text(path: &Path) -> Result<String, String> {
    let describe = |error: calamine::Error| format!("cannot read the spreadsheet: {error}");
    let mut workbook: Sheets<_> = calamine::open_workbook_auto(path).map_err(describe)?;
    let mut text: String = String::new();
    for name in workbook.sheet_names() {
        let sheet: calamine::Range<Data> = workbook.worksheet_range(&name).map_err(describe)?;
        if sheet.is_empty() {
            continue;
        }
        text.push_str(&format!("Sheet: {name}\n"));
        for row in sheet.rows() {
            if text.len() as u64 > MAX_BODY_BYTES {
                return Ok(text);
            }
            let cells: Vec<String> = row.iter().map(cell_text).collect();
            text.push_str(&cells.join(","));
            text.push('\n');
        }
        text.push('\n');
    }
    Ok(text)
}

/// The value of a cell as a CSV field.
fn cell_text(cell: &Data) -> String {
    let value: String = match cell {
        Data::DateTime(time) => date_text(time),
        other => other.to_string(),
    };
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// A date, a time of day or a duration, which spreadsheets keep as a number of days.
fn date_text(time: &ExcelDateTime) -> String {
    if time.is_duration() {
        let seconds: u64 = (time.as_f64() * 86_400.0).round() as u64;
        return format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        );
    }
    let (year, month, day, hour, minute, second, _) = time.to_ymd_hms_milli();
    if time.as_f64() < 1.0 {
        format!("{hour:02}:{minute:02}:{second:02}")
    } else if (hour, minute, second) == (0, 0, 0) {
        format!("{year}-{month:02}-{day:02}")
    } else {
        format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
    }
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
