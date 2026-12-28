//! The optional LFM3-Omni model, served by llama.cpp on this computer, which writes down
//! what is said and speaks the replies of the chat model.

use std::fs::{self, File};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tokio::runtime::Handle;

use crate::audio::Clip;

/// Voices that the model speaks with, the first one being the default.
pub const VOICES: [&str; 2] = ["female", "male"];

/// Port where Koi serves the model on this computer.
const PORT: u16 = 18767;

/// Sample rate of the audio sent to be written down.
const HEARING_SAMPLE_RATE: u32 = 16_000;

/// Tokens of context given to the server, enough for the longest recording.
const CONTEXT_TOKENS: &str = "8192";

/// Request that makes the model write down what it hears, in any language.
const TRANSCRIBE_PROMPT: &str = "Transcribe the audio.";

/// File inside the log folder that receives what the server prints.
pub const LOG_FILE: &str = "lfm.log";

/// Time allowed to find out whether a server is already running.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);

/// Longest wait for the answer to one request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Windows process creation flag that prevents a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Files that the model needs inside the data folder.
struct Files {
    server: PathBuf,
    model: PathBuf,
    projector: PathBuf,
}

impl Files {
    /// Where each file is expected.
    fn inside(data: &Path) -> Self {
        let models: PathBuf = data.join("models");
        Self {
            server: data.join("llama").join("llama-server.exe"),
            model: models.join("LFM3-Omni-2B-Q4_K_M.gguf"),
            projector: models.join("mmproj-LFM3-Omni-2B-Q8_0.gguf"),
        }
    }

    /// Whether every file is there.
    fn exist(&self) -> bool {
        self.server.is_file() && self.model.is_file() && self.projector.is_file()
    }
}

/// Client of the model. Its calls block, so they belong in background threads.
pub struct Lfm {
    files: Files,
    log: PathBuf,
    runtime: Handle,
    client: reqwest::Client,
}

impl Lfm {
    /// Whether llama.cpp and the model are in the data folder.
    pub fn is_installed(data: &Path) -> bool {
        Files::inside(data).exist()
    }

    /// Creates the client if the model is installed, sending its requests on `runtime`.
    pub fn installed(data: &Path, runtime: Handle) -> Option<Self> {
        let files: Files = Files::inside(data);
        files.exist().then(|| Self {
            files,
            log: data.join("log"),
            runtime,
            client: reqwest::Client::new(),
        })
    }

    /// Launches the server unless it is already running. It loads in the background,
    /// stays up after Koi closes and writes what it prints to `LOG_FILE`.
    pub fn start(&self) -> Result<(), String> {
        if is_listening() {
            return Ok(());
        }
        fs::create_dir_all(&self.log).map_err(describe)?;
        let log: File = File::create(self.log.join(LOG_FILE)).map_err(describe)?;
        let errors: File = log.try_clone().map_err(describe)?;
        Command::new(&self.files.server)
            .arg("--model")
            .arg(&self.files.model)
            .arg("--mmproj")
            .arg(&self.files.projector)
            .args(["--reasoning", "off", "--temp", "0"])
            .args(["--ctx-size", CONTEXT_TOKENS])
            .args([
                "--no-ui",
                "--no-slots",
                "--cors-origins",
                "http://localhost",
            ])
            .args(["--host", "127.0.0.1", "--port", &PORT.to_string()])
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(errors)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(drop)
            .map_err(describe)
    }

    /// Returns what is said in `clip`.
    pub fn transcribe(&self, clip: &Clip) -> Result<String, String> {
        let heard: Clip = Clip {
            samples: clip.resampled(HEARING_SAMPLE_RATE),
            sample_rate: HEARING_SAMPLE_RATE,
        };
        let audio: Value = json!({"data": STANDARD.encode(heard.to_wav()), "format": "wav"});
        let request: Value = json!({"messages": [
            {"role": "system", "content": TRANSCRIBE_PROMPT},
            {"role": "user", "content": [{"type": "input_audio", "input_audio": audio}]},
        ]});
        let answer: Vec<u8> = self.post("v1/chat/completions", &request)?;
        let answer: Value = serde_json::from_slice(&answer)
            .map_err(|error: serde_json::Error| error.to_string())?;
        answer["choices"][0]["message"]["content"]
            .as_str()
            .map(|text: &str| text.trim().to_string())
            .ok_or_else(|| "the voice model sent no text".to_string())
    }

    /// Returns `text` spoken by `voice`, using the default one if it is not known.
    pub fn speak(&self, text: &str, voice: &str) -> Result<Clip, String> {
        let voice: &str = if VOICES.contains(&voice) {
            voice
        } else {
            VOICES[0]
        };
        let audio: Vec<u8> = self.post("tts", &json!({"input": text, "voice": voice}))?;
        Clip::from_wav(&audio).ok_or_else(|| "the voice model sent no audio".to_string())
    }

    /// Sends a request to the server and returns the body of its answer.
    fn post(&self, path: &str, request: &Value) -> Result<Vec<u8>, String> {
        let pending: reqwest::RequestBuilder = self
            .client
            .post(format!("http://127.0.0.1:{PORT}/{path}"))
            .header("Content-Type", "application/json")
            .timeout(REQUEST_TIMEOUT)
            .body(request.to_string());
        self.runtime
            .block_on(async {
                let answer: reqwest::Response = pending.send().await?.error_for_status()?;
                answer.bytes().await.map(Vec::from)
            })
            .map_err(|error: reqwest::Error| error.to_string())
    }
}

/// Whether a server already accepts connections.
fn is_listening() -> bool {
    let address: SocketAddr = SocketAddr::from(([127, 0, 0, 1], PORT));
    TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).is_ok()
}

/// Message shown when the server cannot be started.
fn describe(error: std::io::Error) -> String {
    format!("Could not start the voice model: {error}")
}
