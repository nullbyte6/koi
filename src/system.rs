//! Facts about the computer, asked to Windows through PowerShell.

use std::os::windows::process::CommandExt;
use std::process::{Command, Output};

/// Windows process creation flag that prevents a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Script that prints one `name|value` line for each fact.
const QUERY: &str = "\
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$system = Get-CimInstance Win32_OperatingSystem
$processor = Get-CimInstance Win32_Processor | Select-Object -First 1
$computer = Get-CimInstance Win32_ComputerSystem
$graphics = (Get-CimInstance Win32_VideoController).Name -join ', '
\"Operating system|$($system.Caption) (build $($system.BuildNumber))\"
\"Processor|$($processor.Name.Trim())\"
\"Graphics|$graphics\"
\"Installed RAM|$([math]::Round($computer.TotalPhysicalMemory / 1GB)) GB\"
";

/// Names and values that describe the computer. Takes a few seconds.
pub fn describe() -> Result<Vec<(String, String)>, String> {
    let output: Output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", QUERY])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error: std::io::Error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line: &str| line.split_once('|'))
        .map(|(name, value): (&str, &str)| (name.to_string(), value.trim().to_string()))
        .collect())
}
