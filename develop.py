#!/usr/bin/env python3
"""Prepares this computer to work on Koi from its sources, then builds and runs it.

It installs the missing tools with winget, clones the repository when the script is run
on its own, pulls the default Ollama models and prepares the Python environment of the
voice. Koi downloads the speech models itself on its first start.
"""

import argparse
import os
import shutil
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

REPOSITORY_URL: str = "https://github.com/nullbyte6/koi.git"
OLLAMA_MODELS: tuple[str, ...] = ("qwen3.5:4b", "qwen3.5:9b")
VOICE_GRAPHICS_CARD: str = "9070 XT"
PROGRAM_FILES: Path = Path(os.environ.get("ProgramFiles", r"C:\Program Files"))
PROGRAM_FILES_X86: Path = Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"))
LOCAL_PROGRAMS: Path = Path(os.environ.get("LOCALAPPDATA", ""), "Programs")
DATA_FOLDER: Path = Path.home() / ".koi"
TOOL_FOLDERS: tuple[Path, ...] = (
    PROGRAM_FILES / "Git" / "cmd",
    PROGRAM_FILES / "CMake" / "bin",
    Path.home() / ".cargo" / "bin",
    LOCAL_PROGRAMS / "Ollama",
)
BUILD_TOOLS_OPTIONS: str = (
    "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
)


def run(command: list[str], folder: Path | None = None, environment: dict[str, str] | None = None) -> None:
    """Runs a command, showing its output, and raises an error if it fails."""
    print("> " + subprocess.list2cmdline(command), flush=True)
    subprocess.run(command, cwd=folder, env=environment, check=True)


def output_of(command: list[str]) -> str:
    """Returns what a command prints, or an empty text if it cannot be run."""
    try:
        result: subprocess.CompletedProcess[str] = subprocess.run(command, capture_output=True, text=True)
    except OSError:
        return ""
    return result.stdout.strip() if result.returncode == 0 else ""


def add_tool_folders() -> None:
    """Adds to PATH the folders of the tools that this terminal may not know about yet."""
    folders: list[str] = [str(folder) for folder in TOOL_FOLDERS if folder.is_dir()]
    os.environ["PATH"] = os.pathsep.join([os.environ.get("PATH", ""), *folders])


def has_cpp_build_tools() -> bool:
    """Reports whether a Visual Studio installation with the C++ compiler exists."""
    vswhere: Path = PROGRAM_FILES_X86 / "Microsoft Visual Studio" / "Installer" / "vswhere.exe"
    component: str = "Microsoft.VisualStudio.Component.VC.Tools.x86.x64"
    command: list[str] = [str(vswhere), "-products", "*", "-requires", component, "-property", "installationPath"]
    return output_of(command) != ""


def has_libclang() -> bool:
    """Reports whether libclang is where the build looks for it."""
    folder: str = os.environ.get("LIBCLANG_PATH", "") or str(PROGRAM_FILES / "LLVM" / "bin")
    return Path(folder, "libclang.dll").is_file()


def has_cmake() -> bool:
    """Reports whether the build can find CMake, through its variable or in PATH."""
    return shutil.which(os.environ.get("CMAKE") or "cmake") is not None


def ensure_tool(name: str, package: str, is_present: Callable[[], bool], options: list[str]) -> None:
    """Installs a winget package unless the tool it provides is already there."""
    if is_present():
        print(f"{name} is already installed.")
        return
    if shutil.which("winget") is None:
        raise RuntimeError(f"{name} is missing and winget was not found. Install {name} and run this again.")
    print(f"Installing {name}")
    command: list[str] = ["winget", "install", "--exact", "--id", package, "--source", "winget", *options]
    result: subprocess.CompletedProcess[bytes] = subprocess.run(command)
    add_tool_folders()
    if not is_present():
        raise RuntimeError(
            f"{name} was not found after installing it (winget exit code {result.returncode}). "
            "Restart the computer or open a new terminal and run this again."
        )


def install_prerequisites() -> None:
    """Installs the tools that building and running Koi needs."""
    ensure_tool("Git", "Git.Git", lambda: shutil.which("git") is not None, [])
    ensure_tool("Ollama", "Ollama.Ollama", lambda: shutil.which("ollama") is not None, [])
    ensure_tool("Rust", "Rustlang.Rustup", lambda: shutil.which("cargo") is not None, [])
    ensure_tool(
        "Visual Studio C++ Build Tools",
        "Microsoft.VisualStudio.2022.BuildTools",
        has_cpp_build_tools,
        ["--override", BUILD_TOOLS_OPTIONS],
    )
    ensure_tool("CMake", "Kitware.CMake", has_cmake, [])
    ensure_tool("LLVM", "LLVM.LLVM", has_libclang, [])


def is_koi_repository(folder: Path) -> bool:
    """Reports whether the folder holds the sources of Koi."""
    manifest: Path = folder / "Cargo.toml"
    return manifest.is_file() and 'name = "koi"' in manifest.read_text(encoding="utf-8")


def repository_root() -> Path:
    """Returns the sources next to this script, or clones them into the current folder."""
    beside_script: Path = Path(__file__).resolve().parent
    if is_koi_repository(beside_script):
        return beside_script
    clone: Path = Path.cwd() / "koi"
    if not is_koi_repository(clone):
        run(["git", "clone", REPOSITORY_URL, str(clone)])
    return clone


def pull_models() -> None:
    """Downloads the default Ollama models."""
    for model in OLLAMA_MODELS:
        run(["ollama", "pull", model])


def has_voice_graphics_card() -> bool:
    """Reports whether this computer has the graphics card that the voice is built for."""
    query: str = "(Get-CimInstance Win32_VideoController).Name"
    return VOICE_GRAPHICS_CARD in output_of(["powershell", "-NoProfile", "-Command", query])


def find_python_312() -> str:
    """Returns the Python 3.12 executable, installing it if there is none."""
    if sys.version_info[:2] == (3, 12):
        return sys.executable
    installed: Path = LOCAL_PROGRAMS / "Python" / "Python312" / "python.exe"

    def locate() -> str:
        """Returns the path of an installed Python 3.12, or an empty text."""
        found: str = output_of(["py", "-3.12", "-c", "import sys; print(sys.executable)"])
        return found or (str(installed) if installed.is_file() else "")

    ensure_tool("Python 3.12", "Python.Python.3.12", lambda: locate() != "", [])
    return locate()


def prepare_voice(repository: Path) -> None:
    """Creates the Python environment of the voice and installs its requirements."""
    environment_folder: Path = DATA_FOLDER / "venv"
    python: Path = environment_folder / "Scripts" / "python.exe"
    if not python.is_file():
        run([find_python_312(), "-m", "venv", str(environment_folder)])
    requirements: Path = repository / "voice" / "requirements.txt"
    run([str(python), "-m", "pip", "install", "-r", str(requirements)])


def install_koi(repository: Path) -> None:
    """Installs Koi into PATH and copies the voice where the installed program finds it."""
    run([sys.executable, str(repository / "release.py")])
    shutil.copytree(
        repository / "voice",
        DATA_FOLDER / "voice",
        dirs_exist_ok=True,
        ignore=shutil.ignore_patterns("__pycache__"),
    )


def cargo_environment(repository: Path) -> dict[str, str]:
    """Returns the environment for Cargo, as the release script of the repository builds it."""
    sys.path.insert(0, str(repository))
    sys.dont_write_bytecode = True
    from release import build_environment

    return build_environment()


def parse_arguments() -> argparse.Namespace:
    """Reads the options of the command line."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(
        description="Prepare this computer to work on Koi, then build and run it."
    )
    voice: argparse._MutuallyExclusiveGroup = parser.add_mutually_exclusive_group()
    voice.add_argument("--voice", action="store_true", help="prepare the voice on any graphics card")
    voice.add_argument("--skip-voice", action="store_true", help="do not prepare the voice")
    parser.add_argument("--install", action="store_true", help="also install Koi into PATH")
    parser.add_argument("--no-run", action="store_true", help="build Koi without opening it")
    return parser.parse_args()


def prepare_and_start(arguments: argparse.Namespace) -> None:
    """Runs every step, from installing the tools to opening Koi."""
    add_tool_folders()
    install_prerequisites()
    repository: Path = repository_root()
    pull_models()
    if arguments.voice or (not arguments.skip_voice and has_voice_graphics_card()):
        prepare_voice(repository)
    elif not arguments.skip_voice:
        print(f"Skipping the voice: its PyTorch build targets the RX {VOICE_GRAPHICS_CARD}. Use --voice to force it.")
    if arguments.install:
        install_koi(repository)
    action: str = "build" if arguments.no_run else "run"
    run(["cargo", action, "--release"], repository, cargo_environment(repository))


def main() -> int:
    """Runs the setup and returns the exit code of the script."""
    if sys.platform != "win32":
        print("Koi only runs on Windows.")
        return 1
    arguments: argparse.Namespace = parse_arguments()
    try:
        prepare_and_start(arguments)
    except (RuntimeError, OSError, subprocess.CalledProcessError) as error:
        print(f"The setup stopped: {error}")
        return 1
    except KeyboardInterrupt:
        return 130
    return 0


if __name__ == "__main__":
    sys.exit(main())
