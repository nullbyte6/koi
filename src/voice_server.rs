//! Starts the local voice server with the application and leaves it running, without a console.

use std::fs::{self, File};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::server;
use crate::speech::PORT;
use crate::voice_setup::{self, Engine};

/// Windows process creation flag that prevents a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Time allowed to find out whether a server is already running.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);

/// Variable that tells the server where the speech model is.
pub const MODEL_VARIABLE: &str = "KOI_VOICE_MODEL";

/// Folder of the speech model inside the models folder.
pub const MODEL_FOLDER: &str = "Fun-CosyVoice3-0.5B";

/// Folder of the Kokoro model inside the models folder.
pub const KOKORO_FOLDER: &str = "Kokoro";

/// Launches the server unless it is already running. It loads in the background and
/// stays up after Koi closes, so that the next start can speak at once.
///
/// Speech is optional: nothing happens if its Python environment or script is not
/// installed. Everything the server prints goes to `voice.log` inside the data folder.
pub fn start(data: &Path) -> Result<(), String> {
    let python: PathBuf = data.join("venv").join("Scripts").join("python.exe");
    let Some(script) = server_script(data) else {
        return Ok(());
    };
    if !python.is_file() || is_listening() {
        return Ok(());
    }

    let log: File = open_log(&data.join("log"))?;
    let errors: File = log.try_clone().map_err(describe)?;
    let mut command: Command = Command::new(python);
    command
        .args(["-B", "-u"])
        .arg(script)
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(errors)
        .creation_flags(CREATE_NO_WINDOW);
    command.env("PATH", server::search_path());
    if voice_setup::engine() == Engine::Kokoro && voice_setup::ready(data) {
        command.env("KOI_VOICE_ENGINE", "kokoro");
        command.env(MODEL_VARIABLE, data.join("models").join(KOKORO_FOLDER));
    } else if std::env::var_os(MODEL_VARIABLE).is_none() {
        command.env(MODEL_VARIABLE, data.join("models").join(MODEL_FOLDER));
    }
    command.spawn().map(drop).map_err(describe)
}

/// File names of the voices that the installed server can use, in order.
pub fn voices(data: &Path) -> Vec<String> {
    let folder: Option<PathBuf> =
        server_script(data).and_then(|script: PathBuf| Some(script.parent()?.join("voices")));
    let Some(entries) = folder.and_then(|folder: PathBuf| fs::read_dir(folder).ok()) else {
        return Vec::new();
    };
    let mut voices: Vec<String> = entries
        .filter_map(|entry: std::io::Result<fs::DirEntry>| {
            entry.ok()?.file_name().into_string().ok()
        })
        .filter(|name: &String| name.ends_with(".wav"))
        .collect();
    voices.sort();
    voices
}

/// Whether a server already accepts connections.
fn is_listening() -> bool {
    let address: SocketAddr = SocketAddr::from(([127, 0, 0, 1], PORT));
    TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).is_ok()
}

/// Creates the log of the server, replacing the one of the previous run.
fn open_log(folder: &Path) -> Result<File, String> {
    fs::create_dir_all(folder).map_err(describe)?;
    File::create(folder.join("voice.log")).map_err(describe)
}

/// Finds `voice/server.py` next to the executable or in one of the folders above it, as
/// in the sources, and otherwise in the data folder, where an installed Koi keeps it.
fn server_script(data: &Path) -> Option<PathBuf> {
    let executable: PathBuf = std::env::current_exe().ok()?;
    executable
        .ancestors()
        .chain([data])
        .map(|folder: &Path| folder.join("voice").join("server.py"))
        .find(|script: &PathBuf| script.is_file())
}

/// Message shown when the server cannot be started.
fn describe(error: std::io::Error) -> String {
    format!("Could not start the voice: {error}")
}
