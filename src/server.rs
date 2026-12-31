//! Installs Ollama and starts its local server when it is not already running.

use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use tokio::sync::{Mutex, MutexGuard};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::w;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

/// Address where Ollama listens by default.
const SERVER_ADDRESS: ([u8; 4], u16) = ([127, 0, 0, 1], 11_434);

/// Time allowed for one connection attempt.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);

/// Pause between checks while the server starts.
const RETRY_DELAY: Duration = Duration::from_millis(500);

/// Checks made before giving up on a server that was just started.
const START_ATTEMPTS: usize = 40;

/// Variable that tells Ollama where to keep its models.
const MODELS_VARIABLE: &str = "OLLAMA_MODELS";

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

        let mut command: Command = Command::new(executable());
        if std::env::var_os(MODELS_VARIABLE).is_none()
            && let Some(folder) = user_variable(MODELS_VARIABLE)
        {
            command.env(MODELS_VARIABLE, folder);
        }
        command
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
    is_listening() || executable().is_file()
}

/// Runs the downloaded installer without showing its windows and waits for it to end.
/// Ollama goes into `folder` and keeps its models in `models`, which is remembered in the
/// environment of the user.
pub async fn install(installer: &Path, folder: &Path, models: &Path) -> Result<(), String> {
    keep_models_in(models)?;
    let status: std::process::ExitStatus = tokio::process::Command::new(installer)
        .args(["/VERYSILENT", "/NORESTART", "/SUPPRESSMSGBOXES"])
        .raw_arg(format!("/DIR=\"{}\"", folder.display()))
        .env(MODELS_VARIABLE, models)
        .status()
        .await
        .map_err(|error: std::io::Error| format!("could not install Ollama: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("the Ollama installer failed: {status}"))
    }
}

/// `PATH` of this process followed by the one of the user, which also holds what was
/// installed while Koi runs.
pub fn search_path() -> std::ffi::OsString {
    let mut path: std::ffi::OsString = std::env::var_os("PATH").unwrap_or_default();
    path.push(";");
    path.push(user_variable("Path").unwrap_or_default());
    path
}

/// Path of the installed executable: in its usual place or in a folder of `PATH`, also
/// the one of the user, which an installation made while Koi runs has already changed.
fn executable() -> PathBuf {
    let usual: Option<PathBuf> =
        dirs::data_local_dir().map(|folder: PathBuf| folder.join(r"Programs\Ollama"));
    let path: std::ffi::OsString = std::env::var_os("PATH").unwrap_or_default();
    let user_path: String = user_variable("Path").unwrap_or_default();
    usual
        .into_iter()
        .chain(std::env::split_paths(&path))
        .chain(std::env::split_paths(&user_path))
        .map(|folder: PathBuf| folder.join("ollama.exe"))
        .find(|path: &PathBuf| path.is_file())
        .unwrap_or_else(|| PathBuf::from("ollama.exe"))
}

/// Value of a variable in the environment that Windows keeps for the user.
fn user_variable(name: &str) -> Option<String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Environment", KEY_READ)
        .and_then(|environment: RegKey| environment.get_value(name))
        .ok()
}

/// Sets the folder of the models in the environment of the user and tells the programs
/// that are open.
fn keep_models_in(folder: &Path) -> Result<(), String> {
    let describe =
        |error: std::io::Error| format!("could not remember the folder of the models: {error}");
    std::fs::create_dir_all(folder).map_err(describe)?;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Environment", KEY_SET_VALUE)
        .and_then(|environment: RegKey| environment.set_value(MODELS_VARIABLE, &folder.as_os_str()))
        .map_err(describe)?;
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Environment").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
    Ok(())
}
