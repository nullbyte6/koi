#!/usr/bin/env python3
"""Builds Koi in release mode and installs it into PATH."""

import os
import shutil
import subprocess
import sys
from pathlib import Path

REPOSITORY_ROOT: Path = Path(__file__).resolve().parent


def build_environment() -> dict[str, str]:
    """Returns the environment for Cargo, pointing it to the installed libclang if unset."""
    environment: dict[str, str] = dict(os.environ)
    llvm_bin: Path = Path(os.environ.get("ProgramFiles", r"C:\Program Files"), "LLVM", "bin")
    if not environment.get("LIBCLANG_PATH") and (llvm_bin / "libclang.dll").is_file():
        environment["LIBCLANG_PATH"] = str(llvm_bin)
    return environment


def install_koi(cargo: str) -> bool:
    """Installs Koi with the given Cargo executable and reports whether it succeeded."""
    print("Building Koi (release) and installing it into PATH", flush=True)
    result: subprocess.CompletedProcess[bytes] = subprocess.run(
        [cargo, "install", "--path", ".", "--locked"],
        cwd=REPOSITORY_ROOT,
        env=build_environment(),
    )
    return result.returncode == 0


def main() -> int:
    """Runs the installation and returns the exit code of the script."""
    cargo: str | None = shutil.which("cargo")
    if cargo is None:
        print("Cargo was not found. Install Rust from https://rustup.rs and open a new terminal.")
        return 1
    if not install_koi(cargo):
        print("Koi was not installed. If it is running, quit it from the tray and try again.")
        print('The other build requirements are listed under "Building from source" in README.md.')
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
