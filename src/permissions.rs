//! Rules that decide what a tool call may do, independently from the model.

use std::fs;
use std::path::{Component, Path, PathBuf, Prefix};

/// How much harm a tool call can cause.
#[derive(Clone, Copy)]
pub enum Risk {
    Read,
    Write,
    Execute,
    Network,
    Screen,
}

/// What must happen before a tool call runs.
pub enum Verdict {
    Allow,
    Ask,
}

/// What the user answers to a request for approval.
#[derive(Clone, Copy)]
pub enum Approval {
    Deny,
    Allow,
    Isolate,
}

/// Decides whether a call runs directly or needs the user's approval.
///
/// Reading never asks and looking at the screen always does. With `automatic` permissions
/// everything else runs too, until the session is `tainted`, which is when it has read content
/// that could carry instructions: from then on writing, running and using the network ask.
pub fn evaluate(risk: Risk, tainted: bool, automatic: bool) -> Verdict {
    match risk {
        Risk::Read => Verdict::Allow,
        Risk::Screen => Verdict::Ask,
        Risk::Write | Risk::Execute | Risk::Network if automatic && !tainted => Verdict::Allow,
        Risk::Write | Risk::Execute | Risk::Network => Verdict::Ask,
    }
}

/// Whether a path names a share of another computer or a device. Merely looking at a share
/// makes Windows contact its computer and offer it the credentials of the user.
pub fn is_network_path(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    )
}

/// Resolves a path requested by the model and rejects it if it leaves the workspace.
///
/// `workspace` must already be canonical. Links are followed before the check.
pub fn resolve_in_workspace(workspace: &Path, requested: &str) -> Result<PathBuf, String> {
    let asked: &Path = Path::new(requested);
    if is_network_path(asked) && !asked.starts_with(workspace) {
        return Err("network paths are not allowed".to_string());
    }
    let joined: PathBuf = workspace.join(requested);
    let has_parent_reference: bool = joined
        .components()
        .any(|component: Component<'_>| component == Component::ParentDir);
    if has_parent_reference {
        return Err("paths containing '..' are not allowed".to_string());
    }

    let existing: &Path = joined
        .ancestors()
        .find(|ancestor: &&Path| fs::symlink_metadata(ancestor).is_ok())
        .ok_or_else(|| format!("path not found: {requested}"))?;
    let mut resolved: PathBuf = fs::canonicalize(existing)
        .map_err(|error: std::io::Error| format!("cannot resolve {requested}: {error}"))?;
    let missing: &Path = joined
        .strip_prefix(existing)
        .map_err(|error: std::path::StripPrefixError| error.to_string())?;
    if missing.to_string_lossy().contains(':') {
        return Err("file names cannot contain ':'".to_string());
    }
    if !missing.as_os_str().is_empty() {
        resolved.push(missing);
    }

    if resolved.starts_with(workspace) {
        Ok(resolved)
    } else {
        Err(format!("{requested} is outside the allowed folder"))
    }
}
