//! The git commands behind the offers to commit and push.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::{Duration, SystemTime};

use crate::tools::CREATE_NO_WINDOW;

/// Longest time a git command may run, which includes hooks and signing in to push.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Time without changes after which the work counts as settled.
const QUIET: Duration = Duration::from_secs(10 * 60);

/// Longest part of the diff that is given to the model, in bytes.
const MAX_DIFF_BYTES: usize = 8_000;

/// What a repository has that is not committed or pushed yet.
pub struct State {
    pub root: PathBuf,
    pub branch: String,
    pub changes: Vec<String>,
    pub staged: bool,
    pub ahead: usize,
    pub upstream: bool,
}

impl State {
    /// Whether no changed file was written for a while.
    pub fn is_quiet(&self) -> bool {
        self.last_write().is_none_or(|written: SystemTime| {
            written.elapsed().is_ok_and(|age: Duration| age >= QUIET)
        })
    }

    /// Text that changes whenever the work does, to tell an offer that was turned down
    /// from a new one.
    pub fn fingerprint(&self) -> String {
        format!(
            "{} {} {} {:?} {:?}",
            self.root.display(),
            self.branch,
            self.ahead,
            self.changes,
            self.last_write()
        )
    }

    /// When the newest of the changed files was written.
    fn last_write(&self) -> Option<SystemTime> {
        self.changes
            .iter()
            .filter_map(|change: &String| {
                let path: &str = change.get(3..)?;
                let path: &str = path.rsplit(" -> ").next()?.trim_matches('"');
                fs::metadata(self.root.join(path)).ok()?.modified().ok()
            })
            .max()
    }
}

/// Reads the state of the repository that holds the folder. A merge with conflicts is an
/// error, as there is nothing to offer until they are solved.
pub async fn state(folder: &Path) -> Result<State, String> {
    let root: PathBuf = PathBuf::from(run(folder, &["rev-parse", "--show-toplevel"]).await?.trim());
    let status: String = run(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "--branch",
            "--untracked-files=all",
        ],
    )
    .await?;
    let mut lines: std::str::Lines<'_> = status.lines();
    let header: &str = lines.next().unwrap_or_default().trim_start_matches("## ");
    let changes: Vec<String> = lines.map(str::to_string).collect();
    if changes.iter().any(|change: &String| {
        ["DD", "AU", "UD", "UA", "DU", "AA", "UU"]
            .iter()
            .any(|conflict: &&str| change.starts_with(conflict))
    }) {
        return Err("solve the merge conflicts first".to_string());
    }
    let ahead: usize = header
        .split_once("[ahead ")
        .and_then(|(_, rest): (&str, &str)| rest.split([',', ']']).next()?.parse().ok())
        .unwrap_or(0);
    Ok(State {
        branch: header
            .trim_start_matches("No commits yet on ")
            .split("...")
            .next()
            .unwrap_or_default()
            .to_string(),
        staged: changes
            .iter()
            .any(|change: &String| !change.starts_with([' ', '?'])),
        upstream: header.contains("...") && !header.contains("[gone]"),
        ahead,
        changes,
        root,
    })
}

/// What a commit would hold, shortened for the model.
pub async fn diff(state: &State) -> Result<String, String> {
    let arguments: &[&str] = if state.staged {
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--cached",
            "--stat",
            "--patch",
        ]
    } else {
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--stat",
            "--patch",
        ]
    };
    let mut text: String = run(&state.root, arguments).await?;
    text.truncate(text.floor_char_boundary(MAX_DIFF_BYTES));
    Ok(text)
}

/// The subjects of the latest commits, which show how messages are written there.
pub async fn subjects(root: &Path) -> String {
    run(root, &["log", "-8", "--format=%s"])
        .await
        .unwrap_or_default()
}

/// Commits what is staged, or every change when nothing is, and describes the commit.
pub async fn commit(root: &Path, message: &str, staged: bool) -> Result<String, String> {
    if !staged {
        run(root, &["add", "--all"]).await?;
    }
    run(root, &["commit", "--message", message]).await?;
    run(root, &["log", "-1", "--format=%h %s"])
        .await
        .map(|line: String| line.trim().to_string())
}

/// Pushes the branch to the one it follows.
pub async fn push(root: &Path) -> Result<(), String> {
    run(root, &["push"]).await.map(|_: String| ())
}

/// Runs git in the folder and returns what it prints, or what went wrong. The folder may
/// come from anyone, so reading it does not run the monitor or the signature program that its
/// settings can name, nor write its index, which would run a hook.
async fn run(folder: &Path, arguments: &[&str]) -> Result<String, String> {
    let command: std::io::Result<Output> = tokio::time::timeout(
        TIMEOUT,
        tokio::process::Command::new("git")
            .args(["--no-optional-locks", "-c", "core.quotepath=false"])
            .args([
                "-c",
                "core.fsmonitor=false",
                "-c",
                "log.showSignature=false",
            ])
            .args(arguments)
            .current_dir(folder)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_: tokio::time::error::Elapsed| "git took too long".to_string())?;
    let output: Output = command.map_err(|error: std::io::Error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let said: String = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        Err(said.trim().to_string())
    }
}
