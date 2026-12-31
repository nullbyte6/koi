//! Report about this computer for the model, so that it does not depend on the model writing
//! the right PowerShell commands.

use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::core::HSTRING;

use crate::{disk, system};

/// Type that Windows gives to the drives that cannot be removed.
const FIXED_DRIVE: u32 = 3;

/// The version of Windows, the hardware, the free memory and the space of every fixed disk.
pub fn report() -> Result<String, String> {
    let mut lines: Vec<String> = system::describe()?
        .into_iter()
        .map(|(name, value): (String, String)| format!("{name}: {value}"))
        .collect();
    lines.push(free_memory()?);
    lines.extend(
        ('C'..='Z')
            .map(|letter: char| PathBuf::from(format!(r"{letter}:\")))
            .filter(|drive: &PathBuf| is_fixed(drive))
            .filter_map(|drive: PathBuf| disk::free_space(&drive).ok()),
    );
    Ok(lines.join("\n"))
}

/// The memory that is free now and the memory that Windows can use.
fn free_memory() -> Result<String, String> {
    let mut status: MEMORYSTATUSEX = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut status) }
        .map_err(|error: windows::core::Error| error.to_string())?;
    Ok(format!(
        "Free RAM: {} of {} usable.",
        disk::size(status.ullAvailPhys),
        disk::size(status.ullTotalPhys)
    ))
}

/// Whether there is a fixed drive at that root.
fn is_fixed(drive: &Path) -> bool {
    let root: HSTRING = HSTRING::from(drive.as_os_str());
    unsafe { GetDriveTypeW(&root) == FIXED_DRIVE }
}
