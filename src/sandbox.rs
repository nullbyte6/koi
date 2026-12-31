//! Runs a PowerShell command inside the sandbox of Pangolin, without network and with access
//! to nothing but the working folder.

use std::io::{PipeReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pangolin::sandbox::{Command, Policy, Process, native};

use crate::tools::{COMMAND_TIMEOUT, keep_ends};

/// Time between checks of whether the command ended or must be killed.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Tells the model why a command may have been refused something.
const NOTE: &str = "The user ran it isolated: it has no network and cannot reach anything outside \
    the working folder, so a denied access is not a mistake in the command.";

/// Run before the command. PowerShell cannot walk to the folder it starts in, because its
/// parents are closed to the sandbox, and would start in the root of the drive instead. A drive
/// rooted at that folder avoids it.
const PREPARE: &str = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
    $ProgressPreference='SilentlyContinue'; \
    $null = New-PSDrive -Name Work -PSProvider FileSystem -Root ([Environment]::CurrentDirectory); \
    Set-Location Work:\\";

/// Kills the command when the reply that waits for it is stopped.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    /// Asks the thread of the command to kill it.
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The folder an isolated command can use, which is none if the workspace is a whole drive,
/// a network folder or contains the home of the user.
///
/// `workspace` must already be canonical.
pub fn shared_folder(workspace: &Path) -> Option<PathBuf> {
    let home: PathBuf = dirs::home_dir()?.canonicalize().ok()?;
    let is_network: bool = workspace.to_string_lossy().starts_with(r"\\?\UNC");
    let shareable: bool = workspace.parent().is_some() && !home.starts_with(workspace);
    (shareable && !is_network).then(|| workspace.to_path_buf())
}

/// Runs a command in the sandbox and returns its exit code and output.
pub async fn run_command(command: &str, workspace: &Path) -> Result<String, String> {
    let script: String = format!("{PREPARE}; {command}");
    let folder: Option<PathBuf> = shared_folder(workspace);
    let stop: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
    let _guard: StopOnDrop = StopOnDrop(stop.clone());
    tokio::task::spawn_blocking(move || run(script, folder, &stop))
        .await
        .map_err(|error: tokio::task::JoinError| error.to_string())?
}

/// Starts PowerShell in a new sandbox and waits for it, blocking the thread.
fn run(script: String, folder: Option<PathBuf>, stop: &AtomicBool) -> Result<String, String> {
    let command: Command = Command {
        program: "powershell.exe".into(),
        args: ["-NoProfile", "-NonInteractive", "-Command", &script]
            .into_iter()
            .map(Into::into)
            .collect(),
    };
    let policy: Policy = Policy {
        workspace: folder,
        ..Policy::default()
    };
    let failed = |error: std::io::Error| -> String { error.to_string() };
    let mut process: Box<dyn Process> = native()
        .map_err(failed)?
        .spawn(&command, &policy, None)
        .map_err(failed)?;
    let mut pipe: PipeReader = process.take_output().ok_or("the command has no output")?;
    let reader: JoinHandle<Vec<u8>> = std::thread::spawn(move || {
        let mut bytes: Vec<u8> = Vec::new();
        let _: std::io::Result<usize> = pipe.read_to_end(&mut bytes);
        bytes
    });
    let code: u32 = wait(process.as_mut(), stop)?;
    let bytes: Vec<u8> = reader.join().map_err(|_| "the output could not be read")?;

    Ok(keep_ends(format!(
        "exit code: {code}\n{NOTE}\n{}",
        String::from_utf8_lossy(&bytes)
    )))
}

/// Waits for the command to end, and kills it if it takes too long or the reply is stopped.
fn wait(process: &mut dyn Process, stop: &AtomicBool) -> Result<u32, String> {
    let started: Instant = Instant::now();
    loop {
        let code: Option<u32> = process
            .poll(POLL_INTERVAL)
            .map_err(|error: std::io::Error| error.to_string())?;
        let timed_out: bool = started.elapsed() > COMMAND_TIMEOUT;
        match code {
            Some(_) if timed_out => return Err("the command timed out".to_string()),
            Some(code) => return Ok(code),
            None if timed_out || stop.load(Ordering::Relaxed) => process
                .kill()
                .map_err(|error: std::io::Error| error.to_string())?,
            None => {}
        }
    }
}
