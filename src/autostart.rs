//! Start of Koi together with Windows, straight into the notification area.

use std::io;

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

/// Command line argument that starts Koi without opening its window.
pub const BACKGROUND_ARGUMENT: &str = "--background";

/// Key with the programs that Windows starts when the user signs in.
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Name of the entry of Koi in that key.
const RUN_VALUE: &str = "Koi";

/// Whether Windows has an entry to start Koi.
pub fn is_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key: RegKey| key.get_value::<String, _>(RUN_VALUE))
        .is_ok()
}

/// Adds or removes the entry that starts this executable when the user signs in.
pub fn set_enabled(enabled: bool) -> io::Result<()> {
    let user: RegKey = RegKey::predef(HKEY_CURRENT_USER);
    if enabled {
        let executable: String = std::env::current_exe()?.display().to_string();
        let command: String = format!("\"{executable}\" {BACKGROUND_ARGUMENT}");
        let (key, _): (RegKey, _) = user.create_subkey(RUN_KEY)?;
        key.set_value(RUN_VALUE, &command)
    } else if is_enabled() {
        user.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)?
            .delete_value(RUN_VALUE)
    } else {
        Ok(())
    }
}
