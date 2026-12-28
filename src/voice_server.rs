//! Starts the local voice server together with the application, without a console window.

use std::fs::{self, File};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};

/// Windows process creation flag that prevents a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Variable that tells the server which process it must not outlive.
const PARENT_VARIABLE: &str = "KOI_VOICE_PARENT";

/// Variable that tells the server where the speech model is.
const MODEL_VARIABLE: &str = "KOI_VOICE_MODEL";

/// Launches the server, which keeps loading in the background and exits when Koi does.
///
/// Speech is optional: nothing happens if its Python environment or script is not
/// installed. Everything the server prints goes to `voice.log` inside the data folder.
pub fn start(data: &Path) -> Result<(), String> {
    let python: PathBuf = data.join("venv").join("Scripts").join("python.exe");
    let Some(script) = server_script() else {
        return Ok(());
    };
    if !python.is_file() {
        return Ok(());
    }

    let log: File = open_log(&data.join("log"))?;
    let errors: File = log.try_clone().map_err(describe)?;
    let mut command: Command = Command::new(python);
    command
        .args(["-B", "-u"])
        .arg(script)
        .env(PARENT_VARIABLE, process::id().to_string())
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(errors)
        .creation_flags(CREATE_NO_WINDOW);
    if std::env::var_os(MODEL_VARIABLE).is_none() {
        command.env(
            MODEL_VARIABLE,
            data.join("models").join("Fun-CosyVoice3-0.5B"),
        );
    }
    command.spawn().map(drop).map_err(describe)
}

/// Creates the log of the server, replacing the one of the previous run.
fn open_log(folder: &Path) -> Result<File, String> {
    fs::create_dir_all(folder).map_err(describe)?;
    File::create(folder.join("voice.log")).map_err(describe)
}

/// Finds `voice/server.py` next to the executable or in one of the folders above it.
fn server_script() -> Option<PathBuf> {
    let executable: PathBuf = std::env::current_exe().ok()?;
    executable
        .ancestors()
        .map(|folder: &Path| folder.join("voice").join("server.py"))
        .find(|script: &PathBuf| script.is_file())
}

/// Message shown when the server cannot be started.
fn describe(error: std::io::Error) -> String {
    format!("Could not start the voice: {error}")
}
