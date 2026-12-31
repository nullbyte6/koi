//! Downloads the Ollama installer and the speech models that the voice needs.

use std::path::{Path, PathBuf};

use reqwest::header::{CONTENT_LENGTH, RANGE};
use reqwest::{Client, Response, StatusCode};
use tokio::fs::{self, File, OpenOptions};
use tokio::io::AsyncWriteExt;

use crate::voice_server;

/// Longest wait for the server to answer or to send the next part of a file.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

/// Address of the latest Ollama installer for Windows.
const OLLAMA_INSTALLER: &str = "https://ollama.com/download/OllamaSetup.exe";

/// Revision of the Whisper repository that the listening model is taken from.
const WHISPER_SOURCE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1";

/// Revision of the CosyVoice repository that the speaking model is taken from.
const SPEECH_SOURCE: &str = "https://huggingface.co/FunAudioLLM/Fun-CosyVoice3-0.5B-2512/resolve/29e01c4e8d000f4bcd70751be16fa94bf3d85a18";

/// File of the Whisper model, inside the models folder.
const WHISPER_FILE: &str = "ggml-small.bin";

/// Size of the Whisper model, in bytes.
const WHISPER_SIZE: u64 = 487_601_967;

/// Files that the voice server loads, with their sizes in bytes.
const SPEECH_FILES: [(&str, u64); 12] = [
    ("cosyvoice3.yaml", 6_934),
    ("campplus.onnx", 28_303_423),
    ("flow.pt", 1_329_116_148),
    ("hift.pt", 83_202_622),
    ("llm.pt", 2_024_669_519),
    ("speech_tokenizer_v3.onnx", 969_451_503),
    ("CosyVoice-BlankEN/config.json", 659),
    ("CosyVoice-BlankEN/generation_config.json", 242),
    ("CosyVoice-BlankEN/merges.txt", 1_402_109),
    ("CosyVoice-BlankEN/model.safetensors", 988_097_824),
    ("CosyVoice-BlankEN/tokenizer_config.json", 1_287),
    ("CosyVoice-BlankEN/vocab.json", 2_776_833),
];

/// One file that is not on the computer yet.
pub struct ModelFile {
    url: String,
    path: PathBuf,
    size: u64,
}

impl ModelFile {
    /// Where the file goes once it is complete.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The installer of Ollama. Its size is asked to the server and is part of its name, so
/// that a half done download is only continued with the same installer.
pub async fn ollama_installer(data: &Path) -> Result<ModelFile, String> {
    let response: Response = client()?
        .head(OLLAMA_INSTALLER)
        .send()
        .await
        .and_then(Response::error_for_status)
        .map_err(|error: reqwest::Error| error.to_string())?;
    let size: u64 = response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value: &reqwest::header::HeaderValue| value.to_str().ok()?.parse().ok())
        .ok_or("the size of the Ollama installer is unknown")?;
    Ok(ModelFile {
        url: OLLAMA_INSTALLER.to_string(),
        path: data
            .join("downloads")
            .join(format!("OllamaSetup-{size}.exe")),
        size,
    })
}

/// A client that gives up on a server that stops answering.
fn client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(PATIENCE)
        .read_timeout(PATIENCE)
        .build()
        .map_err(|error: reqwest::Error| error.to_string())
}

/// How far the download has got.
pub struct Progress<'a> {
    pub file: &'a str,
    pub downloaded: u64,
    pub total: u64,
}

/// The model files that are not in the data folder. The speaking model is left out when
/// the user keeps it somewhere else.
pub fn missing(data: &Path) -> Vec<ModelFile> {
    let models: PathBuf = data.join("models");
    let whisper: ModelFile = ModelFile {
        url: format!("{WHISPER_SOURCE}/{WHISPER_FILE}"),
        path: models.join(WHISPER_FILE),
        size: WHISPER_SIZE,
    };
    let mut files: Vec<ModelFile> = vec![whisper];
    if std::env::var_os(voice_server::MODEL_VARIABLE).is_none() {
        let folder: PathBuf = models.join(voice_server::MODEL_FOLDER);
        files.extend(
            SPEECH_FILES
                .iter()
                .map(|(name, size): &(&str, u64)| ModelFile {
                    url: format!("{SPEECH_SOURCE}/{name}"),
                    path: folder.join(name),
                    size: *size,
                }),
        );
    }
    files.retain(|file: &ModelFile| !file.path.is_file());
    files
}

/// Downloads `files` one after another, continuing those left half done, and reports
/// every part that arrives.
pub async fn download(
    files: &[ModelFile],
    mut report: impl FnMut(Progress<'_>),
) -> Result<(), String> {
    let client: Client = client()?;
    let total: u64 = files.iter().map(|file: &ModelFile| file.size).sum();
    let mut finished: u64 = 0;
    for file in files {
        let name: String = file
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        download_file(&client, file, |received: u64| {
            report(Progress {
                file: &name,
                downloaded: finished + received,
                total,
            });
        })
        .await
        .map_err(|error: String| format!("{name}: {error}"))?;
        finished += file.size;
    }
    Ok(())
}

/// Downloads one file next to its place and moves it there once it is complete, so that
/// a file in its place is always whole.
async fn download_file(
    client: &Client,
    file: &ModelFile,
    mut report: impl FnMut(u64),
) -> Result<(), String> {
    if let Some(folder) = file.path.parent() {
        fs::create_dir_all(folder)
            .await
            .map_err(|error: std::io::Error| format!("{}: {error}", folder.display()))?;
    }
    let mut partial: PathBuf = file.path.clone().into_os_string().into();
    partial.as_mut_os_string().push(".part");
    let mut received: u64 = fs::metadata(&partial)
        .await
        .map_or(0, |data: std::fs::Metadata| data.len());
    if received > file.size {
        received = 0;
    }
    if received < file.size {
        received = append(client, &file.url, &partial, received, &mut report).await?;
    }
    if received != file.size {
        return Err(format!("received {received} of {} bytes", file.size));
    }
    fs::rename(&partial, &file.path)
        .await
        .map_err(|error: std::io::Error| error.to_string())
}

/// Writes what is left of `url` after the first `received` bytes of `partial`, and returns
/// how many bytes it holds. It starts over if the server cannot continue.
async fn append(
    client: &Client,
    url: &str,
    partial: &Path,
    mut received: u64,
    report: &mut impl FnMut(u64),
) -> Result<u64, String> {
    let mut response: Response = client
        .get(url)
        .header(RANGE, format!("bytes={received}-"))
        .send()
        .await
        .and_then(Response::error_for_status)
        .map_err(|error: reqwest::Error| error.to_string())?;
    if response.status() != StatusCode::PARTIAL_CONTENT {
        received = 0;
    }
    let mut target: File = OpenOptions::new()
        .create(true)
        .write(true)
        .append(received > 0)
        .truncate(received == 0)
        .open(partial)
        .await
        .map_err(|error: std::io::Error| error.to_string())?;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error: reqwest::Error| error.to_string())?
    {
        target
            .write_all(&chunk)
            .await
            .map_err(|error: std::io::Error| error.to_string())?;
        received += chunk.len() as u64;
        report(received);
    }
    target
        .flush()
        .await
        .map_err(|error: std::io::Error| error.to_string())?;
    Ok(received)
}
