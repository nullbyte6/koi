//! Changes to Windows that the model can make: the volume, the dark mode, the programs that
//! are open and the clipboard.

use std::os::windows::process::CommandExt;
use std::process::{Command, Output};

use arboard::Clipboard;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::w;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

use crate::tools::CREATE_NO_WINDOW;

/// Registry key with the light or dark mode of Windows and of the applications.
const THEME_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Page of the settings of Windows where Do Not Disturb is turned on and off.
const NOTIFICATIONS_PAGE: &str = "ms-settings:notifications";

/// Programs that are never closed: Koi itself and the parts of Windows that hold the
/// session.
const PROTECTED_PROGRAMS: [&str; 8] = [
    "koi", "explorer", "csrss", "wininit", "winlogon", "services", "lsass", "dwm",
];

/// PowerShell that lists the programs that take the most memory.
pub const LIST_PROGRAMS: &str = "Get-Process | Group-Object ProcessName | ForEach-Object { \
    [pscustomobject]@{ Name = $_.Name; MB = [math]::Round(($_.Group | \
    Measure-Object WorkingSet64 -Sum).Sum / 1MB) } } | Sort-Object MB -Descending | \
    Select-Object -First 20 | ForEach-Object { \"$($_.Name): $($_.MB) MB\" }";

/// Sets the volume of the main output in percent, mutes or unmutes it, or both, and tells
/// how it was left.
pub fn set_volume(level: Option<u8>, mute: Option<bool>) -> Result<String, String> {
    let describe = |error: windows::core::Error| format!("could not change the volume: {error}");
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(describe)?;
        let device: IMMDevice = devices
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(describe)?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).map_err(describe)?;
        if let Some(level) = level {
            volume
                .SetMasterVolumeLevelScalar(f32::from(level.min(100)) / 100.0, std::ptr::null())
                .map_err(describe)?;
        }
        if let Some(mute) = mute {
            volume.SetMute(mute, std::ptr::null()).map_err(describe)?;
        }
        let now: f32 = volume.GetMasterVolumeLevelScalar().map_err(describe)?;
        let muted: bool = volume.GetMute().map_err(describe)?.as_bool();
        let state: &str = if muted { ", muted" } else { "" };
        Ok(format!("volume at {:.0}%{state}", now * 100.0))
    }
}

/// Turns the dark mode of Windows and of its applications on or off.
pub fn set_dark_mode(dark: bool) -> Result<String, String> {
    let describe = |error: std::io::Error| format!("could not change the mode: {error}");
    let theme: RegKey = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(THEME_KEY, KEY_SET_VALUE)
        .map_err(describe)?;
    let light: u32 = u32::from(!dark);
    for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
        theme.set_value(name, &light).map_err(describe)?;
    }
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
    let mode: &str = if dark { "dark" } else { "light" };
    Ok(format!("Windows is now in {mode} mode"))
}

/// Opens the page of Do Not Disturb, as Windows lets no program turn it on by itself.
pub fn open_do_not_disturb() -> Result<String, String> {
    Command::new("explorer")
        .arg(NOTIFICATIONS_PAGE)
        .spawn()
        .map_err(|error: std::io::Error| format!("could not open the settings: {error}"))?;
    Ok(
        "Windows lets no program turn Do Not Disturb on or off. Its settings page is now open: \
        tell the user to press the switch there."
            .to_string(),
    )
}

/// Name of a program without its `.exe`, if it is one that may be closed.
pub fn closable_program(given: &str) -> Result<String, String> {
    let name: String = given.trim().to_lowercase();
    let name: &str = name.strip_suffix(".exe").unwrap_or(&name);
    let plain: bool = !name.is_empty()
        && name
            .chars()
            .all(|letter: char| letter.is_alphanumeric() || " -_.+".contains(letter));
    if !plain {
        return Err(format!("'{given}' is not the name of a program"));
    }
    if PROTECTED_PROGRAMS.contains(&name) {
        return Err(format!("{name} cannot be closed"));
    }
    Ok(name.to_string())
}

/// Asks the windows of a program to close, as their close button does, so that it can offer
/// to save unsaved work.
pub fn close_program(name: &str) -> Result<String, String> {
    let output: Output = Command::new("taskkill.exe")
        .args(["/IM", &format!("{name}.exe")])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error: std::io::Error| error.to_string())?;
    if output.status.success() {
        Ok(format!(
            "{name} was asked to close. It may stay open to ask about unsaved work."
        ))
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// The text in the clipboard.
pub fn read_clipboard() -> Result<String, String> {
    Clipboard::new()
        .and_then(|mut clipboard: Clipboard| clipboard.get_text())
        .map_err(|error: arboard::Error| format!("the clipboard holds no text: {error}"))
}

/// Puts a text in the clipboard.
pub fn write_clipboard(text: &str) -> Result<String, String> {
    Clipboard::new()
        .and_then(|mut clipboard: Clipboard| clipboard.set_text(text))
        .map_err(|error: arboard::Error| format!("could not copy: {error}"))?;
    Ok("copied to the clipboard".to_string())
}
