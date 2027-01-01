//! Oxide, the git dashboard that Koi works with when it is installed.

use std::path::PathBuf;
use std::process::{Output, Stdio};
use std::time::Duration;

use crate::tools::CREATE_NO_WINDOW;

/// Longest time Oxide may take to look for repositories.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Where Oxide is installed, if it is in the path of programs.
pub fn program() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder: PathBuf| folder.join("oxide.exe"))
        .find(|program: &PathBuf| program.is_file())
}

/// Says which of the repositories that Oxide finds on this computer have work that is not
/// committed, pushed or pulled.
pub async fn pending_repositories() -> Result<String, String> {
    let program: PathBuf = program().ok_or("Oxide is not installed")?;
    let child: tokio::process::Child = tokio::process::Command::new(program)
        .arg("--list")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .spawn()
        .map_err(|error: std::io::Error| error.to_string())?;
    let output: Output = tokio::time::timeout(TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_: tokio::time::error::Elapsed| "Oxide took too long".to_string())?
        .map_err(|error: std::io::Error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(summary(&String::from_utf8_lossy(&output.stdout)))
}

/// Sums up the table of `oxide --list`, naming only the repositories with pending work.
fn summary(table: &str) -> String {
    let total: usize = table.lines().count();
    let pending: Vec<String> = table.lines().filter_map(pending_work).collect();
    if pending.is_empty() {
        format!("None of the {total} repositories has pending work.")
    } else {
        format!(
            "{} of {total} repositories have pending work:\n{}",
            pending.len(),
            pending.join("\n")
        )
    }
}

/// What one row of the table has pending, if anything. A row reads
/// `owner state branch +staged ~modified ?untracked ↑ahead ↓behind  path`.
fn pending_work(row: &str) -> Option<String> {
    let (left, right): (&str, &str) = row.split_once('↑')?;
    let (ahead, right): (&str, &str) = right.split_once('↓')?;
    let (behind, path): (&str, &str) = right.split_once("  ")?;
    let mut words: Vec<&str> = left.split_whitespace().collect();
    let counts: Vec<&str> = words.split_off(words.len().checked_sub(3)?);
    let state: &str = words.get(1)?;
    let branch: String = words.get(2..)?.join(" ");

    let mut work: Vec<String> = Vec::new();
    if state == "error" {
        work.push("could not be read".to_string());
    }
    if state == "dirty" {
        work.push(format!("uncommitted changes ({})", counts.join(" ")));
    }
    if ahead.trim() != "0" {
        work.push(format!("{} commits to push", ahead.trim()));
    }
    if behind.trim() != "0" {
        work.push(format!("{} commits to pull", behind.trim()));
    }
    (!work.is_empty()).then(|| format!("{path} ({branch}): {}", work.join(", ")))
}
