//! Files that the user adds to a message: text goes inside the prompt and pictures travel
//! next to it.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use image::DynamicImage;
use ollama_rs::generation::images::Image;

use crate::capture;
use crate::documents;

/// Most files in one message.
pub const MAX_ATTACHMENTS: usize = 8;

/// Longest part of a text file that is sent, in bytes, so that it fits in the context.
const MAX_TEXT_BYTES: usize = 24 * 1024;

/// Extensions of the pictures that the model can look at.
const PICTURE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

/// How the line that introduces an attached text file starts.
const FILE_HEADING: &str = "Attached file ";

/// How the line that names an attached picture starts.
const PICTURE_HEADING: &str = "Attached picture ";

/// What an attached file holds.
pub enum Content {
    Text(String),
    Picture(Image),
}

/// A file as it was when the user added it.
pub struct Attachment {
    pub name: String,
    pub path: String,
    pub content: Content,
}

impl Attachment {
    /// Reads a text file, a PDF or Word document or a picture.
    pub fn load(path: &Path) -> Result<Self, String> {
        let name: String = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let extension: String = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if path.is_dir() {
            return Err(format!("{name}: folders cannot be attached"));
        }
        let content: Result<Content, String> = if PICTURE_EXTENSIONS.contains(&extension.as_str()) {
            load_picture(path)
        } else if documents::is_document(path) {
            documents::text_of(path).map(beginning)
        } else {
            load_text(path)
        };
        Ok(Self {
            content: content.map_err(|error: String| format!("{name}: {error}"))?,
            path: path.display().to_string(),
            name,
        })
    }
}

/// The prompt followed by the attached files, and the pictures that go with it.
pub fn compose(prompt: &str, attachments: Vec<Attachment>) -> (String, Vec<Image>) {
    let mut text: String = prompt.to_string();
    let mut pictures: Vec<Image> = Vec::new();
    for attachment in attachments {
        match attachment.content {
            Content::Text(content) => text.push_str(&format!(
                "\n\n{FILE_HEADING}{}:\n```\n{content}\n```",
                attachment.path
            )),
            Content::Picture(picture) => {
                text.push_str(&format!("\n\n{PICTURE_HEADING}{}", attachment.path));
                pictures.push(picture);
            }
        }
    }
    (text, pictures)
}

/// Splits a composed message back into the prompt and its attachments, so that it can be
/// edited. `pictures` are those that travelled with it, in the same order.
pub fn decompose(message: &str, pictures: Vec<Image>) -> (String, Vec<Attachment>) {
    let file_start: String = format!("\n\n{FILE_HEADING}");
    let picture_start: String = format!("\n\n{PICTURE_HEADING}");
    let next_start = |text: &str| -> Option<usize> {
        [text.find(&file_start), text.find(&picture_start)]
            .into_iter()
            .flatten()
            .min()
    };
    let Some(first) = next_start(message) else {
        return (message.to_string(), Vec::new());
    };

    let mut pictures: std::vec::IntoIter<Image> = pictures.into_iter();
    let mut attachments: Vec<Attachment> = Vec::new();
    let mut rest: &str = &message[first..];
    while !rest.is_empty() {
        let end: usize = next_start(&rest[2..]).map_or(rest.len(), |end: usize| end + 2);
        let block: &str = &rest[2..end];
        rest = &rest[end..];
        if let Some(path) = block.strip_prefix(PICTURE_HEADING) {
            if let Some(picture) = pictures.next() {
                attachments.push(restored(path, Content::Picture(picture)));
            }
        } else if let Some((path, fenced)) = block
            .strip_prefix(FILE_HEADING)
            .and_then(|file: &str| file.split_once(":\n```\n"))
        {
            let content: &str = fenced.strip_suffix("\n```").unwrap_or(fenced);
            attachments.push(restored(path, Content::Text(content.to_string())));
        }
    }
    (message[..first].to_string(), attachments)
}

/// An attachment rebuilt from what a message kept of it.
fn restored(path: &str, content: Content) -> Attachment {
    let name: String = Path::new(path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    Attachment {
        name,
        path: path.to_string(),
        content,
    }
}

/// A composed message with the names of its files in place of what they hold.
pub fn without_contents(message: &str) -> String {
    let Some((prompt, files)) = message.split_once(&format!("\n\n{FILE_HEADING}")) else {
        return message.to_string();
    };
    let names: Vec<&str> = files
        .lines()
        .filter(|line: &&str| line.starts_with(FILE_HEADING) || line.starts_with(PICTURE_HEADING))
        .collect();
    let first: &str = files.lines().next().unwrap_or_default();
    format!("{prompt}\n\n{FILE_HEADING}{first}\n{}", names.join("\n"))
}

/// Decodes a picture and prepares it for the model.
fn load_picture(path: &Path) -> Result<Content, String> {
    let picture: DynamicImage =
        image::open(path).map_err(|error: image::ImageError| error.to_string())?;
    capture::encode(picture).map(Content::Picture)
}

/// The part of the text of a document that goes in the message.
fn beginning(mut text: String) -> Content {
    if text.len() > MAX_TEXT_BYTES {
        text.truncate(text.floor_char_boundary(MAX_TEXT_BYTES));
        text.push_str("\n[file truncated: read_file gives the rest]");
    }
    Content::Text(text)
}

/// Reads the beginning of a text file and rejects binary ones.
fn load_text(path: &Path) -> Result<Content, String> {
    let file: File = File::open(path).map_err(|error: std::io::Error| error.to_string())?;
    let mut bytes: Vec<u8> = Vec::new();
    file.take(MAX_TEXT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error: std::io::Error| error.to_string())?;
    if bytes.contains(&0) {
        return Err("only text files and pictures can be attached".to_string());
    }
    let truncated: bool = bytes.len() > MAX_TEXT_BYTES;
    bytes.truncate(MAX_TEXT_BYTES);
    let mut text: String = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        text.push_str("\n[file truncated]");
    }
    Ok(Content::Text(text))
}
