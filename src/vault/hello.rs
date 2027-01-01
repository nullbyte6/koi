//! Unlocking with Windows Hello.
//!
//! Windows Hello holds a key pair that only signs after it recognises the user. The signature
//! of a random challenge, which is always the same for it, gives the key that encrypts the key
//! of the vault. The file next to the vault holds the mark `KURAH`, the format version, the
//! challenge and the encrypted key of the vault.

use std::fmt::{self, Display, Formatter};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};
use windows::Security::Credentials::{
    KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialRetrievalResult,
    KeyCredentialStatus,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::Streams::IBuffer;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};
use windows::core::{Array, HSTRING, w};
use zeroize::{Zeroize, Zeroizing};

use crate::vault::{Key, Vault, VaultError};

/// Name of the key pair in Windows Hello.
const CREDENTIAL: &str = "Kura";

const MARK: &[u8] = b"KURAH\x01";
const CHALLENGE_LENGTH: usize = 32;

/// Keeps the derived key apart from any other use of the same signature.
const CONTEXT: &[u8] = b"Kura Windows Hello key";

/// Pause between two looks for the window of Windows Hello.
const PROMPT_PAUSE: Duration = Duration::from_millis(100);

/// Looks for that window before giving up.
const PROMPT_LOOKS: u32 = 50;

/// Why Windows Hello could not be used.
#[derive(Debug)]
pub enum HelloError {
    Refused,
    Damaged,
    Windows(windows::core::Error),
    Disk(std::io::Error),
    Vault(VaultError),
}

impl Display for HelloError {
    /// The message for the user.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => write!(formatter, "Windows Hello did not confirm it is you."),
            Self::Damaged => write!(
                formatter,
                "Windows Hello no longer opens this vault. Use the master password."
            ),
            Self::Windows(error) => write!(formatter, "Windows Hello failed: {error}"),
            Self::Disk(error) => write!(formatter, "The Windows Hello file failed: {error}"),
            Self::Vault(error) => error.fmt(formatter),
        }
    }
}

impl From<windows::core::Error> for HelloError {
    /// Wraps a failure of Windows.
    fn from(error: windows::core::Error) -> Self {
        Self::Windows(error)
    }
}

impl From<std::io::Error> for HelloError {
    /// Wraps a failure of the disk.
    fn from(error: std::io::Error) -> Self {
        Self::Disk(error)
    }
}

impl From<VaultError> for HelloError {
    /// Wraps a failure of the vault.
    fn from(error: VaultError) -> Self {
        Self::Vault(error)
    }
}

/// A challenge and the key that signing it gave.
pub struct Enrollment {
    challenge: [u8; CHALLENGE_LENGTH],
    key: Key,
}

/// Whether this computer has Windows Hello. It waits for Windows, so call it away from the
/// interface.
pub fn is_supported() -> bool {
    KeyCredentialManager::IsSupportedAsync()
        .and_then(|operation| operation.join())
        .unwrap_or(false)
}

/// Whether Windows Hello was turned on for the vault at `vault_path`.
pub fn is_enabled(vault_path: &Path) -> bool {
    file_of(vault_path).exists()
}

/// Creates the key pair and asks the user to confirm. It waits for the user.
pub fn enroll() -> Result<Enrollment, HelloError> {
    bring_prompt_forward();
    let created: KeyCredentialRetrievalResult = KeyCredentialManager::RequestCreateAsync(
        &HSTRING::from(CREDENTIAL),
        KeyCredentialCreationOption::ReplaceExisting,
    )?
    .join()?;
    let mut challenge: [u8; CHALLENGE_LENGTH] = [0; CHALLENGE_LENGTH];
    getrandom::fill(&mut challenge).map_err(|_: getrandom::Error| HelloError::Refused)?;
    let key: Key = sign(&credential(created)?, &challenge)?;
    Ok(Enrollment { challenge, key })
}

/// Writes the file that lets Windows Hello open this vault.
pub fn save(vault_path: &Path, enrollment: &Enrollment, vault: &Vault) -> Result<(), HelloError> {
    let wrapped: Vec<u8> = vault.wrap_key(&enrollment.key)?;
    let file: Vec<u8> = [MARK, &enrollment.challenge, &wrapped].concat();
    fs::write(file_of(vault_path), file)?;
    Ok(())
}

/// Opens the vault after Windows Hello confirms it is the user. It waits for the user.
pub fn unlock(vault_path: PathBuf) -> Result<Vault, HelloError> {
    let file: Vec<u8> = fs::read(file_of(&vault_path))?;
    let (challenge, wrapped): (&[u8], &[u8]) = file
        .strip_prefix(MARK)
        .and_then(|rest: &[u8]| rest.split_at_checked(CHALLENGE_LENGTH))
        .ok_or(HelloError::Damaged)?;
    bring_prompt_forward();
    let opened: KeyCredentialRetrievalResult =
        KeyCredentialManager::OpenAsync(&HSTRING::from(CREDENTIAL))?.join()?;
    let key: Key = sign(&credential(opened)?, challenge)?;
    Vault::open_wrapped(vault_path, &key, wrapped).map_err(|_: VaultError| HelloError::Damaged)
}

/// Removes the file and the key pair. Does nothing if Windows Hello was not turned on.
pub fn disable(vault_path: &Path) -> Result<(), HelloError> {
    if !is_enabled(vault_path) {
        return Ok(());
    }
    fs::remove_file(file_of(vault_path))?;
    thread::spawn(|| {
        let _ = KeyCredentialManager::DeleteAsync(&HSTRING::from(CREDENTIAL))
            .and_then(|operation| operation.join());
    });
    Ok(())
}

/// Where the file of Windows Hello is.
fn file_of(vault_path: &Path) -> PathBuf {
    vault_path.with_file_name("hello.kura")
}

/// The key pair of a result, if the user allowed it.
fn credential(result: KeyCredentialRetrievalResult) -> Result<KeyCredential, HelloError> {
    if result.Status()? != KeyCredentialStatus::Success {
        return Err(HelloError::Refused);
    }
    Ok(result.Credential()?)
}

/// The key that the signature of the challenge gives.
fn sign(credential: &KeyCredential, challenge: &[u8]) -> Result<Key, HelloError> {
    let buffer: IBuffer = CryptographicBuffer::CreateFromByteArray(challenge)?;
    let signed = credential.RequestSignAsync(&buffer)?.join()?;
    if signed.Status()? != KeyCredentialStatus::Success {
        return Err(HelloError::Refused);
    }
    let mut signature: Array<u8> = Array::new();
    CryptographicBuffer::CopyToByteArray(&signed.Result()?, &mut signature)?;
    let mut key: Key = Zeroizing::new([0; 32]);
    let digest = Sha256::new()
        .chain_update(CONTEXT)
        .chain_update(&*signature)
        .finalize();
    key.copy_from_slice(&digest);
    signature.zeroize();
    Ok(key)
}

/// Windows can open the prompt of Windows Hello behind the window, so this brings it to the
/// front once it shows up.
fn bring_prompt_forward() {
    thread::spawn(|| {
        for _ in 0..PROMPT_LOOKS {
            thread::sleep(PROMPT_PAUSE);
            if let Ok(prompt) = unsafe { FindWindowW(w!("Credential Dialog Xaml Host"), None) } {
                let _ = unsafe { SetForegroundWindow(prompt) };
                return;
            }
        }
    });
}
