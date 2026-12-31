//! Chooses the voice engine for the graphics card and installs what it needs: Python, its
//! environment with the requirements and the voice folder, which travels inside the
//! executable.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::LazyLock;

use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};
use windows::Win32::Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW};

use crate::server;

include!(concat!(env!("OUT_DIR"), "/voice_files.rs"));

/// AMD graphics card that the PyTorch build of the requirements is for.
const RADEON_CARD: &str = "9070 XT";

/// Lines of the requirements that install the PyTorch build for NVIDIA instead of AMD.
const NVIDIA_PYTORCH: &str = "--extra-index-url https://download.pytorch.org/whl/cu130
torch==2.12.0+cu130
torchaudio==2.11.0+cu130";

/// What makes Koi speak on this computer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// CosyVoice on the AMD graphics card it was set up on.
    Radeon,
    /// CosyVoice on an NVIDIA RTX graphics card.
    Nvidia,
    /// Kokoro on the processor, for any other computer.
    Kokoro,
}

impl Engine {
    /// Name of the speaking model.
    pub fn model_name(self) -> &'static str {
        match self {
            Self::Radeon | Self::Nvidia => "Fun-CosyVoice3-0.5B",
            Self::Kokoro => "Kokoro-82M",
        }
    }
}
/// File of the environment that lists the requirements that were installed in it.
const READY_MARK: &str = ".koi-ready";

/// Windows process creation flag that prevents a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The engine that suits the graphics cards of this computer, looked up once.
pub fn engine() -> Engine {
    static ENGINE: LazyLock<Engine> = LazyLock::new(|| engine_for(&graphics_cards()));
    *ENGINE
}

/// The engine for a computer with these graphics cards.
fn engine_for(cards: &[String]) -> Engine {
    if cards.iter().any(|card: &String| card.contains(RADEON_CARD)) {
        Engine::Radeon
    } else if cards
        .iter()
        .any(|card: &String| card.contains("NVIDIA") && card.contains("RTX"))
    {
        Engine::Nvidia
    } else {
        Engine::Kokoro
    }
}

/// Names of the graphics adapters.
fn graphics_cards() -> Vec<String> {
    let mut cards: Vec<String> = Vec::new();
    for index in 0.. {
        let mut device: DISPLAY_DEVICEW = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        if !unsafe { EnumDisplayDevicesW(None, index, &mut device, 0) }.as_bool() {
            break;
        }
        let name: String = String::from_utf16_lossy(&device.DeviceString);
        cards.push(name.trim_end_matches('\0').to_string());
    }
    cards
}

/// Whether the environment of the voice has the requirements of this version of Koi.
pub fn ready(data: &Path) -> bool {
    fs::read_to_string(data.join("venv").join(READY_MARK))
        .is_ok_and(|installed: String| installed == requirements(engine()))
}

/// Replaces the voice folder that an earlier version of Koi wrote. It does nothing if Koi
/// never installed the voice.
pub fn update(data: &Path) -> Result<(), String> {
    if !data.join("venv").join(READY_MARK).is_file() {
        return Ok(());
    }
    write_files(&data.join("voice"))
}

/// Requirements of the environment for the engine, from those that travel inside the
/// executable. Those for NVIDIA are the AMD ones with another build of PyTorch.
fn requirements(engine: Engine) -> String {
    let file: &str = match engine {
        Engine::Radeon | Engine::Nvidia => "requirements.txt",
        Engine::Kokoro => "requirements-kokoro.txt",
    };
    let content: &[u8] = VOICE_FILES
        .iter()
        .find(|(name, _): &&(&str, &[u8])| *name == file)
        .map_or(&[], |(_, content): &(&str, &[u8])| content);
    let text: String = String::from_utf8_lossy(content).into_owned();
    if engine != Engine::Nvidia {
        return text;
    }
    let others: Vec<&str> = text
        .lines()
        .filter(|line: &&str| {
            !["--extra-index-url", "torch[", "torchaudio=="]
                .iter()
                .any(|start: &&str| line.starts_with(start))
        })
        .collect();
    format!("{NVIDIA_PYTORCH}\n{}\n", others.join("\n"))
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
    if engine() != Engine::Kokoro {
        install_ffmpeg(&mut report).await?;
    }
    let wanted: String = requirements(engine());
    let list: PathBuf = environment.join("koi-requirements.txt");
    fs::write(&list, &wanted).map_err(describe)?;
    let temporary: PathBuf = environment.join("temporary");
    fs::create_dir_all(&temporary).map_err(describe)?;
    let mut command: Command = hidden(python);
    command
        .args(["-m", "pip", "install", "--no-cache-dir", "-r"])
        .arg(&list)
        .env("TEMP", &temporary)
        .env("TMP", &temporary);
    run(command, &mut report).await?;
    let _ = fs::remove_dir_all(&temporary);
    fs::write(environment.join(READY_MARK), wanted).map_err(describe)
}

/// Installs FFmpeg, which CosyVoice reads the voices with, unless it is already there.
async fn install_ffmpeg(report: &mut impl FnMut(&str)) -> Result<(), String> {
    let found: bool = hidden("ffmpeg")
        .arg("-version")
        .env("PATH", server::search_path())
        .output()
        .await
        .is_ok();
    if found {
        return Ok(());
    }
    run(winget_install("Gyan.FFmpeg"), report)
        .await
        .map_err(|error: String| format!("could not install FFmpeg: {error}"))
}

/// The command that installs a package with winget, accepting its terms.
fn winget_install(package: &str) -> Command {
    let mut command: Command = hidden("winget");
    command.args([
        "install",
        "--exact",
        "--id",
        package,
        "--source",
        "winget",
        "--silent",
        "--accept-source-agreements",
        "--accept-package-agreements",
    ]);
    command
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
    let mut command: Command = winget_install("Python.Python.3.12");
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
