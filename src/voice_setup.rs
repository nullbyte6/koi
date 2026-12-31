//! Installs what speaking needs: Python, its environment with the requirements and the
//! voice folder, which travels inside the executable.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};

include!(concat!(env!("OUT_DIR"), "/voice_files.rs"));

/// Graphics card that the PyTorch build of the requirements is for.
const GRAPHICS_CARD: &str = "9070 XT";

/// File of the environment that lists the requirements that were installed in it.
const READY_MARK: &str = ".koi-ready";

/// Windows process creation flag that prevents a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Whether the environment of the voice has the requirements of this version of Koi.
pub fn ready(data: &Path) -> bool {
    fs::read(data.join("venv").join(READY_MARK))
        .is_ok_and(|installed: Vec<u8>| installed == requirements())
}

/// Replaces the voice folder that an earlier version of Koi wrote. It does nothing if Koi
/// never installed the voice.
pub fn update(data: &Path) -> Result<(), String> {
    if !data.join("venv").join(READY_MARK).is_file() {
        return Ok(());
    }
    write_files(&data.join("voice"))
}

/// Requirements of the environment that travel inside the executable.
fn requirements() -> &'static [u8] {
    VOICE_FILES
        .iter()
        .find(|(name, _): &&(&str, &[u8])| *name == "requirements.txt")
        .map_or(&[], |(_, content): &(&str, &[u8])| content)
}

/// Whether this computer has the graphics card that the voice is built for.
pub async fn supported() -> bool {
    let answer: std::io::Result<std::process::Output> = hidden("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "(Get-CimInstance Win32_VideoController).Name",
        ])
        .output()
        .await;
    answer.is_ok_and(|output: std::process::Output| {
        String::from_utf8_lossy(&output.stdout).contains(GRAPHICS_CARD)
    })
}

/// Keeps the models and the environment of the voice in `folder`, leaving in the data
/// folder a junction to each. Those already in the data folder stay there.
pub fn keep_in(data: &Path, folder: &Path) -> Result<(), String> {
    for name in ["models", "venv"] {
        let link: PathBuf = data.join(name);
        if link.exists() {
            continue;
        }
        let _ = fs::remove_dir(&link);
        let target: PathBuf = folder.join(name);
        fs::create_dir_all(&target).map_err(describe)?;
        fs::create_dir_all(data).map_err(describe)?;
        let status: std::process::ExitStatus = std::process::Command::new("cmd")
            .raw_arg(format!(
                "/c mklink /J \"{}\" \"{}\"",
                link.display(),
                target.display()
            ))
            .stdout(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(describe)?;
        if !status.success() {
            return Err(format!("could not link {} to its folder", link.display()));
        }
    }
    Ok(())
}

/// Writes the voice folder and installs the environment with its requirements, and Python
/// first if it is missing, into `python_folder` if there is one. Every line that the
/// installation prints is reported.
pub async fn install(
    data: &Path,
    python_folder: Option<PathBuf>,
    mut report: impl FnMut(&str),
) -> Result<(), String> {
    let voice: PathBuf = data.join("voice");
    write_files(&voice)?;
    let environment: PathBuf = data.join("venv");
    let python: PathBuf = environment.join("Scripts").join("python.exe");
    if !python.is_file() {
        let base: PathBuf = find_python(python_folder, &mut report).await?;
        let mut command: Command = hidden(base);
        command.args(["-m", "venv"]).arg(&environment);
        run(command, &mut report).await?;
    }
    let temporary: PathBuf = environment.join("temporary");
    fs::create_dir_all(&temporary).map_err(describe)?;
    let mut command: Command = hidden(python);
    command
        .args(["-m", "pip", "install", "--no-cache-dir", "-r"])
        .arg(voice.join("requirements.txt"))
        .env("TEMP", &temporary)
        .env("TMP", &temporary);
    run(command, &mut report).await?;
    let _ = fs::remove_dir_all(&temporary);
    fs::write(environment.join(READY_MARK), requirements()).map_err(describe)
}

/// Writes the files of the voice that changed, replacing those of an earlier version and
/// keeping any other, such as voices added by the user.
fn write_files(folder: &Path) -> Result<(), String> {
    for (name, content) in VOICE_FILES {
        let path: PathBuf = folder.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(describe)?;
        }
        if fs::read(&path).is_ok_and(|current: Vec<u8>| current == *content) {
            continue;
        }
        fs::write(path, content).map_err(describe)?;
    }
    Ok(())
}

/// The Python 3.12 executable, installing it with winget if there is none.
async fn find_python(
    folder: Option<PathBuf>,
    report: &mut impl FnMut(&str),
) -> Result<PathBuf, String> {
    if let Some(python) = installed_python(folder.as_deref()).await {
        return Ok(python);
    }
    let mut command: Command = hidden("winget");
    command.args([
        "install",
        "--exact",
        "--id",
        "Python.Python.3.12",
        "--source",
        "winget",
        "--silent",
        "--accept-source-agreements",
        "--accept-package-agreements",
    ]);
    if let Some(folder) = &folder {
        command.arg("--location").arg(folder);
    }
    let outcome: Result<(), String> = run(command, report).await;
    installed_python(folder.as_deref())
        .await
        .ok_or_else(|| match outcome {
            Ok(()) => "Python 3.12 was not found after installing it".to_string(),
            Err(error) => format!("could not install Python 3.12: {error}"),
        })
}

/// An installed Python 3.12: in `folder`, in its usual place or known to the launcher.
async fn installed_python(folder: Option<&Path>) -> Option<PathBuf> {
    let usual: Option<PathBuf> =
        dirs::data_local_dir().map(|local: PathBuf| local.join(r"Programs\Python\Python312"));
    let found: Option<PathBuf> = folder
        .map(Path::to_path_buf)
        .into_iter()
        .chain(usual)
        .map(|folder: PathBuf| folder.join("python.exe"))
        .find(|python: &PathBuf| python.is_file());
    if found.is_some() {
        return found;
    }
    let output: std::process::Output = hidden("py")
        .args(["-3.12", "-c", "import sys; print(sys.executable)"])
        .output()
        .await
        .ok()?;
    output
        .status
        .success()
        .then(|| PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()))
}

/// A command that shows no console window.
fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command: Command = Command::new(program);
    command
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null());
    command
}

/// Runs a command, reporting what it prints, and fails with the last error it wrote.
async fn run(mut command: Command, report: &mut impl FnMut(&str)) -> Result<(), String> {
    let mut child: Child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(describe)?;
    let stderr: Option<tokio::process::ChildStderr> = child.stderr.take();
    let errors: tokio::task::JoinHandle<String> = tokio::spawn(async move {
        let mut last: String = String::new();
        if let Some(stderr) = stderr {
            let mut lines: Lines<BufReader<tokio::process::ChildStderr>> =
                BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if !line.trim().is_empty() {
                    last = line;
                }
            }
        }
        last
    });
    let stdout: Option<ChildStdout> = child.stdout.take();
    if let Some(stdout) = stdout {
        let mut lines: Lines<BufReader<ChildStdout>> = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            report(line.trim());
        }
    }
    let status: std::process::ExitStatus = child.wait().await.map_err(describe)?;
    let error: String = errors.await.unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(format!("{status}. {error}"))
    }
}

/// Message of a failure of the system.
fn describe(error: std::io::Error) -> String {
    format!("could not set up the voice: {error}")
}
