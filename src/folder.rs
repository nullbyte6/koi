//! The folder Koi works in, chosen when it starts, and the git branch checked out there.

use std::fs;
use std::path::{Path, PathBuf};

/// Folder named on the command line, or the user's home when none was named.
///
/// A relative argument such as `.` is taken from the folder of the terminal.
pub fn opened(argument: Option<PathBuf>, home: &Path) -> Result<PathBuf, String> {
    let Some(requested) = argument else {
        return Ok(home.to_path_buf());
    };
    let folder: PathBuf = std::path::absolute(&requested)
        .map_err(|error: std::io::Error| format!("{}: {error}", requested.display()))?;
    if folder.is_dir() {
        Ok(folder)
    } else {
        Err(format!("{} is not a folder", requested.display()))
    }
}

/// Last part of the path, or the whole path for the root of a drive.
pub fn name(folder: &Path) -> String {
    match folder.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => folder.display().to_string(),
    }
}

/// Branch of the git repository that holds the folder, or the short hash of the commit
/// when no branch is checked out.
pub fn branch(folder: &Path) -> Option<String> {
    let git: PathBuf = folder.ancestors().find_map(git_folder)?;
    let head: String = fs::read_to_string(git.join("HEAD")).ok()?;
    let head: &str = head.trim();
    match head.strip_prefix("ref: refs/heads/") {
        Some(branch) => Some(branch.to_string()),
        None => head.get(..7).map(str::to_string),
    }
}

/// Folder with the git data of a repository rooted at `root`. In worktrees and submodules
/// `.git` is a file that points to it.
fn git_folder(root: &Path) -> Option<PathBuf> {
    let dot_git: PathBuf = root.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let pointer: String = fs::read_to_string(dot_git).ok()?;
    let target: &str = pointer.trim().strip_prefix("gitdir: ")?;
    Some(root.join(target))
}
