//! Moves the changed files between what is saved of a chat and what the window shows.

use koi::changes::{FileChange as Change, FileStatus as Status};
use slint::{Model, ModelRc, VecModel};

use crate::{DiffLine, FileChange, FileStatus};

/// The changes as the card shows them.
pub fn shown(changes: &[Change]) -> ModelRc<FileChange> {
    let files: Vec<FileChange> = changes
        .iter()
        .map(|change: &Change| FileChange {
            path: change.path.as_str().into(),
            status: match change.status {
                Status::Created => FileStatus::Created,
                Status::Edited => FileStatus::Edited,
                Status::Deleted => FileStatus::Deleted,
            },
            added: i32::try_from(change.added).unwrap_or(i32::MAX),
            removed: i32::try_from(change.removed).unwrap_or(i32::MAX),
            lines: ModelRc::new(VecModel::from(
                change
                    .lines
                    .iter()
                    .map(|line: &String| DiffLine {
                        sign: match line.chars().next() {
                            Some('+') => 1,
                            Some('-') => -1,
                            _ => 0,
                        },
                        text: line.as_str().into(),
                    })
                    .collect::<Vec<DiffLine>>(),
            )),
        })
        .collect();
    ModelRc::new(VecModel::from(files))
}

/// The changes of a card as they are saved.
pub fn saved(files: &ModelRc<FileChange>) -> Vec<Change> {
    files
        .iter()
        .map(|file: FileChange| Change {
            path: file.path.into(),
            status: match file.status {
                FileStatus::Created => Status::Created,
                FileStatus::Edited => Status::Edited,
                FileStatus::Deleted => Status::Deleted,
            },
            added: usize::try_from(file.added).unwrap_or_default(),
            removed: usize::try_from(file.removed).unwrap_or_default(),
            lines: file
                .lines
                .iter()
                .map(|line: DiffLine| line.text.into())
                .collect(),
        })
        .collect()
}
