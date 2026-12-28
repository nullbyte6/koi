//! Windows notifications, shown under the name and the icon of Koi.

use std::fs;
use std::path::Path;

use tauri_winrt_notification::Toast;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

/// Identity under which Windows groups the notifications of Koi.
const APP_ID: &str = "Nullbyte.Koi";

/// Longest text of a notification, in characters.
const TEXT_LENGTH: usize = 200;

/// Tells Windows the name and the icon of the notifications, which an application
/// without an installer has to do itself. The icon is written into the data folder.
pub fn register(data: &Path) -> std::io::Result<()> {
    let icon: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.ico"));
    let icon_path: std::path::PathBuf = data.join("icon.ico");
    fs::write(&icon_path, icon)?;
    let (key, _): (RegKey, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))?;
    key.set_value("DisplayName", &"Koi")?;
    key.set_value("IconUri", &icon_path.as_os_str())
}

/// Shows a notification. A failure is returned so that the window can report it.
pub fn show(title: &str, text: &str) -> Result<(), String> {
    let shortened: String = text.chars().take(TEXT_LENGTH).collect();
    Toast::new(APP_ID)
        .title(title)
        .text1(&shortened)
        .show()
        .map_err(|error: tauri_winrt_notification::Error| {
            format!("Could not show the notification: {error}")
        })
}
