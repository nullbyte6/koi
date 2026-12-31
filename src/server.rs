//! Installs Ollama and starts its local server when it is not already running.

use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use tokio::sync::{Mutex, MutexGuard};

/// Address where Ollama listens by default.
const SERVER_ADDRESS: ([u8; 4], u16) = ([127, 0, 0, 1], 11_434);

/// Time allowed for one connection attempt.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);

/// Pause between checks while the server starts.
const RETRY_DELAY: Duration = Duration::from_millis(500);

/// Checks made before giving up on a server that was just started.
const START_ATTEMPTS: usize = 40;

/// Windows process creation flag that prevents a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Serializes start attempts so that only one server is launched.
#[derive(Default)]
pub struct OllamaServer {
    starting: Mutex<()>,
}

impl OllamaServer {
    /// Returns once the server accepts connections, launching it if needed.
    ///
    /// The server is left running when Koi closes.
    pub async fn ensure_running(&self) -> Result<(), String> {
        let _starting: MutexGuard<'_, ()> = self.starting.lock().await;
        if is_listening() {
            return Ok(());
        }

        Command::new(executable())
            .arg("serve")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|error: std::io::Error| format!("could not start Ollama: {error}"))?;

        for _ in 0..START_ATTEMPTS {
            tokio::time::sleep(RETRY_DELAY).await;
            if is_listening() {
                return Ok(());
            }
        }
        Err("Ollama started but is not responding".to_string())
    }
}

/// Whether something accepts connections on the server address.
fn is_listening() -> bool {
    let address: SocketAddr = SocketAddr::from(SERVER_ADDRESS);
    TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).is_ok()
}

/// Whether Ollama is on the computer: already serving, installed or in `PATH`.
pub fn available() -> bool {
    let in_path = || {
        std::env::var_os("PATH").is_some_and(|folders: std::ffi::OsString| {
            std::env::split_paths(&folders)
                .any(|folder: PathBuf| folder.join("ollama.exe").is_file())
        })
    };
    is_listening() || executable().is_file() || in_path()
}

/// Runs the downloaded installer without showing its windows and waits for it to end.
pub async fn install(installer: &Path) -> Result<(), String> {
    let status: std::process::ExitStatus = tokio::process::Command::new(installer)
        .args(["/VERYSILENT", "/NORESTART", "/SUPPRESSMSGBOXES"])
        .status()
        .await
        .map_err(|error: std::io::Error| format!("could not install Ollama: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("the Ollama installer failed: {status}"))
    }
}

/// Path of the installed executable, falling back to a search in `PATH`.
fn executable() -> PathBuf {
    dirs::data_local_dir()
        .map(|folder: PathBuf| folder.join(r"Programs\Ollama\ollama.exe"))
        .filter(|path: &PathBuf| path.is_file())
        .unwrap_or_else(|| PathBuf::from("ollama.exe"))
}
