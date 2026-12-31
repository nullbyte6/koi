//! Free space of a disk and what takes it up, so that freeing space does not depend on the
//! model writing the right PowerShell commands.

use std::fs::{self, DirEntry, Metadata};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread::{self, ScopedJoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::core::HSTRING;

/// Longest time spent measuring a folder.
const TIME_BUDGET: Duration = Duration::from_secs(45);

/// Most entries of a folder that are listed.
const LISTED_ENTRIES: usize = 20;

/// Attributes of files kept in the cloud, which take no space on the disk.
const CLOUD_ONLY: u32 = 0x0000_1000 | 0x0040_0000;

/// Bytes in a gibibyte, which Windows calls GB.
const GIGABYTE: f64 = 1_073_741_824.0;

/// Size of a file or folder, which is a lower bound when it could not be measured whole.
struct Measured {
    name: String,
    bytes: u64,
    partial: bool,
}

/// The free space of the disk that holds `folder` and the largest entries inside it.
pub fn report(folder: &Path) -> Result<String, String> {
    let entries: Vec<DirEntry> = fs::read_dir(folder)
        .map_err(|error: std::io::Error| error.to_string())?
        .flatten()
        .collect();
    let deadline: Instant = Instant::now() + TIME_BUDGET;
    let mut measured: Vec<Measured> = thread::scope(|scope: &thread::Scope<'_, '_>| {
        let workers: Vec<ScopedJoinHandle<'_, Measured>> = entries
            .iter()
            .map(|entry: &DirEntry| scope.spawn(move || measure(entry, deadline)))
            .collect();
        workers
            .into_iter()
            .filter_map(|worker: ScopedJoinHandle<'_, Measured>| worker.join().ok())
            .collect()
    });
    measured.sort_by_key(|entry: &Measured| std::cmp::Reverse(entry.bytes));
    let mut lines: Vec<String> = vec![free_space(folder)?, "Largest inside it:".to_string()];
    lines.extend(
        measured
            .iter()
            .take(LISTED_ENTRIES)
            .map(|entry: &Measured| {
                let bound: &str = if entry.partial { "at least " } else { "" };
                format!("{bound}{} {}", size(entry.bytes), entry.name)
            }),
    );
    Ok(lines.join("\n"))
}

/// The free and total bytes of the disk that holds the folder.
pub fn space(folder: &Path) -> Result<(u64, u64), String> {
    let mut free: u64 = 0;
    let mut total: u64 = 0;
    let path: HSTRING = HSTRING::from(folder.as_os_str());
    unsafe { GetDiskFreeSpaceExW(&path, Some(&raw mut free), Some(&raw mut total), None) }
        .map_err(|error: windows::core::Error| error.to_string())?;
    Ok((free, total))
}

/// The free and total space of the disk that holds the folder.
pub(crate) fn free_space(folder: &Path) -> Result<String, String> {
    let (free, total): (u64, u64) = space(folder)?;
    Ok(format!(
        "Disk of {}: {} free of {}.",
        folder.display(),
        size(free),
        size(total)
    ))
}

/// Adds up the files of an entry, without following links, until the deadline.
fn measure(entry: &DirEntry, deadline: Instant) -> Measured {
    let folder: bool = entry
        .file_type()
        .is_ok_and(|kind: fs::FileType| kind.is_dir());
    let mut measured: Measured = Measured {
        name: format!(
            "{}{}",
            entry.file_name().to_string_lossy(),
            if folder { "\\" } else { "" }
        ),
        bytes: 0,
        partial: false,
    };
    if !folder {
        measured.bytes = entry.metadata().map_or(0, |data: Metadata| taken(&data));
        return measured;
    }
    let mut pending: Vec<PathBuf> = vec![entry.path()];
    while let Some(next) = pending.pop() {
        if Instant::now() >= deadline {
            measured.partial = true;
            break;
        }
        let Ok(children) = fs::read_dir(next) else {
            measured.partial = true;
            continue;
        };
        for child in children.flatten() {
            if child
                .file_type()
                .is_ok_and(|kind: fs::FileType| kind.is_dir())
            {
                pending.push(child.path());
            } else if let Ok(data) = child.metadata() {
                measured.bytes += taken(&data);
            }
        }
    }
    measured
}

/// Bytes a file takes on this disk.
fn taken(data: &Metadata) -> u64 {
    if data.file_attributes() & CLOUD_ONLY == 0 {
        data.len()
    } else {
        0
    }
}

/// A number of bytes in gigabytes, or in megabytes below one.
pub(crate) fn size(bytes: u64) -> String {
    let gigabytes: f64 = bytes as f64 / GIGABYTE;
    if gigabytes >= 1.0 {
        format!("{gigabytes:.1} GB")
    } else {
        format!("{:.0} MB", gigabytes * 1024.0)
    }
}
