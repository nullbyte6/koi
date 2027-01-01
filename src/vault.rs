//! Kura, the password vault: its file and encryption, and what works on its entries.
//!
//! A random key encrypts the entries, and a key that Argon2id derives from the master password
//! encrypts that random key. Both use XChaCha20-Poly1305. The file holds, in this order:
//!
//! 1. The mark `KURA` and the format version.
//! 2. The memory, iterations and lanes of Argon2id, as little-endian 32-bit numbers.
//! 3. The salt of Argon2id.
//! 4. The nonce and the encrypted random key, authenticated with everything above.
//! 5. The nonce and the encrypted entries as JSON, authenticated with everything above 5.

use std::fmt::{self, Display, Formatter};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

pub mod csv_import;
pub mod entry;
pub mod generator;
pub mod guard;
pub mod hello;
pub mod search;

use self::entry::Entry;

/// Fewest characters that a new master password may have.
pub const SHORTEST_PASSWORD: usize = 8;

const MARK: &[u8; 4] = b"KURA";
const FORMAT_VERSION: u8 = 1;

const MEMORY_KIB: u32 = 64 * 1024;
const ITERATIONS: u32 = 3;
const LANES: u32 = 1;

const MOST_MEMORY_KIB: u32 = 1024 * 1024;
const MOST_ITERATIONS: u32 = 10;
const MOST_LANES: u32 = 4;

const KEY_LENGTH: usize = 32;
const SALT_LENGTH: usize = 16;
const NONCE_LENGTH: usize = 24;
const TAG_LENGTH: usize = 16;

const PARAMETERS_END: usize = MARK.len() + 1 + 3 * 4;
const SALT_END: usize = PARAMETERS_END + SALT_LENGTH;
const HEADER_LENGTH: usize = SALT_END + NONCE_LENGTH + KEY_LENGTH + TAG_LENGTH;

/// A key, zeroed when dropped.
pub type Key = Zeroizing<[u8; KEY_LENGTH]>;

/// Why the vault could not be created, opened or saved.
#[derive(Debug)]
pub enum VaultError {
    AlreadyExists,
    ShortPassword,
    NotAVault,
    UnknownVersion,
    WrongPassword,
    Damaged,
    Encryption,
    Disk(io::Error),
}

impl Display for VaultError {
    /// The message for the user.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyExists => write!(formatter, "There is already a vault."),
            Self::ShortPassword => write!(
                formatter,
                "Use at least {SHORTEST_PASSWORD} characters for the master password."
            ),
            Self::NotAVault => write!(formatter, "The file is not a Kura vault."),
            Self::UnknownVersion => {
                write!(formatter, "The vault was saved by a newer version of Kura.")
            }
            Self::WrongPassword => write!(formatter, "Wrong password, or the vault is damaged."),
            Self::Damaged => write!(formatter, "The vault is damaged."),
            Self::Encryption => write!(formatter, "The vault could not be encrypted."),
            Self::Disk(error) => write!(formatter, "The vault file failed: {error}"),
        }
    }
}

impl From<io::Error> for VaultError {
    /// Wraps a failure of the disk.
    fn from(error: io::Error) -> Self {
        Self::Disk(error)
    }
}

/// An unlocked vault.
pub struct Vault {
    path: PathBuf,
    header: Vec<u8>,
    key: Key,
    pub entries: Vec<Entry>,
}

impl Vault {
    /// Creates an empty vault at `path`, which must not exist.
    pub fn create(path: PathBuf, password: &str) -> Result<Self, VaultError> {
        if path.exists() {
            return Err(VaultError::AlreadyExists);
        }
        if password.chars().count() < SHORTEST_PASSWORD {
            return Err(VaultError::ShortPassword);
        }
        let key: Key = Zeroizing::new(random()?);
        let header: Vec<u8> = new_header(password, &key)?;
        let vault: Self = Self {
            path,
            header,
            key,
            entries: Vec::new(),
        };
        vault.save()?;
        Ok(vault)
    }

    /// Reads and decrypts the vault at `path`.
    pub fn open(path: PathBuf, password: &str) -> Result<Self, VaultError> {
        let (header, body): (Vec<u8>, Vec<u8>) = read_file(&path)?;
        let key: Key = unwrap_key(&header, password)?;
        Self::from_key(path, header, &body, key)
    }

    /// Reads the vault at `path` with its key, which `wrapped` holds encrypted by `wrapping`.
    pub fn open_wrapped(path: PathBuf, wrapping: &Key, wrapped: &[u8]) -> Result<Self, VaultError> {
        let (header, body): (Vec<u8>, Vec<u8>) = read_file(&path)?;
        let (nonce, encrypted): (&[u8], &[u8]) = wrapped
            .split_at_checked(NONCE_LENGTH)
            .ok_or(VaultError::Damaged)?;
        let bytes: Zeroizing<Vec<u8>> =
            decrypt(wrapping, nonce, encrypted, &header).ok_or(VaultError::Damaged)?;
        let key: Key = key_from(&bytes)?;
        Self::from_key(path, header, &body, key)
    }

    /// The key of the vault encrypted with another one, which only opens this vault.
    pub fn wrap_key(&self, wrapping: &Key) -> Result<Vec<u8>, VaultError> {
        let nonce: [u8; NONCE_LENGTH] = random()?;
        let encrypted: Vec<u8> = encrypt(wrapping, &nonce, self.key.as_slice(), &self.header)?;
        Ok([nonce.as_slice(), &encrypted].concat())
    }

    /// Decrypts the entries that follow the header.
    fn from_key(path: PathBuf, header: Vec<u8>, body: &[u8], key: Key) -> Result<Self, VaultError> {
        let (nonce, encrypted): (&[u8], &[u8]) = body
            .split_at_checked(NONCE_LENGTH)
            .ok_or(VaultError::Damaged)?;
        let content: Zeroizing<Vec<u8>> =
            decrypt(&key, nonce, encrypted, &header).ok_or(VaultError::Damaged)?;
        let entries: Vec<Entry> =
            serde_json::from_slice(&content).map_err(|_: serde_json::Error| VaultError::Damaged)?;
        Ok(Self {
            path,
            header,
            key,
            entries,
        })
    }

    /// Adds an entry and saves, leaving the vault as it was if saving fails.
    pub fn add(&mut self, entry: Entry) -> Result<(), VaultError> {
        self.entries.push(entry);
        self.save().inspect_err(|_: &VaultError| {
            self.entries.pop();
        })
    }

    /// Encrypts the key of the vault with a new master password and saves, leaving the vault
    /// as it was if the current one is wrong or saving fails.
    pub fn change_password(&mut self, current: &str, new: &str) -> Result<(), VaultError> {
        if new.chars().count() < SHORTEST_PASSWORD {
            return Err(VaultError::ShortPassword);
        }
        unwrap_key(&self.header, current)?;
        let header: Vec<u8> = new_header(new, &self.key)?;
        let previous: Vec<u8> = std::mem::replace(&mut self.header, header);
        self.save().inspect_err(|_: &VaultError| {
            self.header = previous;
        })
    }

    /// Removes every entry and saves, leaving the vault as it was if saving fails.
    pub fn delete_entries(&mut self) -> Result<(), VaultError> {
        let removed: Vec<Entry> = std::mem::take(&mut self.entries);
        if let Err(error) = self.save() {
            self.entries = removed;
            return Err(error);
        }
        Ok(())
    }

    /// Adds the entries whose title, user name, password and address no entry has, saves and
    /// returns how many they were.
    pub fn add_all(&mut self, entries: Vec<Entry>) -> Result<usize, VaultError> {
        let before: usize = self.entries.len();
        for entry in entries {
            let known: bool = self.entries.iter().any(|saved: &Entry| {
                saved.title == entry.title
                    && saved.username == entry.username
                    && saved.password == entry.password
                    && saved.url == entry.url
            });
            if !known {
                self.entries.push(entry);
            }
        }
        let added: usize = self.entries.len() - before;
        self.save().inspect_err(|_: &VaultError| {
            self.entries.truncate(before);
        })?;
        Ok(added)
    }

    /// Replaces the entry at `index` and saves, leaving the vault as it was if saving fails.
    pub fn replace(&mut self, index: usize, entry: Entry) -> Result<(), VaultError> {
        let slot: &mut Entry = self.entries.get_mut(index).ok_or(VaultError::Damaged)?;
        let previous: Entry = std::mem::replace(slot, entry);
        self.save().inspect_err(|_: &VaultError| {
            self.entries[index] = previous;
        })
    }

    /// Removes the entry at `index` and saves, leaving the vault as it was if saving fails.
    pub fn remove(&mut self, index: usize) -> Result<(), VaultError> {
        if index >= self.entries.len() {
            return Err(VaultError::Damaged);
        }
        let removed: Entry = self.entries.remove(index);
        self.save().inspect_err(|_: &VaultError| {
            self.entries.insert(index, removed);
        })
    }

    /// Encrypts the entries and replaces the file.
    pub fn save(&self) -> Result<(), VaultError> {
        let content: Zeroizing<Vec<u8>> = Zeroizing::new(
            serde_json::to_vec(&self.entries)
                .map_err(|_: serde_json::Error| VaultError::Encryption)?,
        );
        let nonce: [u8; NONCE_LENGTH] = random()?;
        let encrypted: Vec<u8> = encrypt(&self.key, &nonce, &content, &self.header)?;
        let file: Vec<u8> = [self.header.as_slice(), &nonce, &encrypted].concat();
        replace_file(&self.path, &file)?;
        Ok(())
    }
}

/// The header of the vault at `path` and what follows it.
fn read_file(path: &Path) -> Result<(Vec<u8>, Vec<u8>), VaultError> {
    let mut header: Vec<u8> = fs::read(path)?;
    check_format(&header)?;
    let body: Vec<u8> = header.split_off(HEADER_LENGTH);
    Ok((header, body))
}

/// A key out of decrypted bytes.
fn key_from(bytes: &[u8]) -> Result<Key, VaultError> {
    if bytes.len() != KEY_LENGTH {
        return Err(VaultError::Damaged);
    }
    let mut key: Key = Zeroizing::new([0; KEY_LENGTH]);
    key.copy_from_slice(bytes);
    Ok(key)
}

/// Removes the vault at `path`, with its temporary file.
pub fn delete(path: &Path) -> Result<(), VaultError> {
    for file in [path.with_extension("tmp"), path.to_path_buf()] {
        remove_if_there(&file)?;
    }
    Ok(())
}

/// Removes a file, which may not exist.
fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Where the vault of the current user is, with the databases of Koi.
pub fn default_path() -> Option<PathBuf> {
    dirs::home_dir().map(|home: PathBuf| home.join(".koi").join("db").join("vault.kura"))
}

/// Moves the vault of the Kura application, with its Windows Hello file, to `path`, unless
/// there is already a vault there.
pub fn move_from_kura_app(path: &Path) -> io::Result<()> {
    let Some(old) = dirs::data_local_dir().map(|folder: PathBuf| folder.join("Kura")) else {
        return Ok(());
    };
    if path.exists() || !old.join("vault.kura").exists() {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::rename(old.join("vault.kura"), path)?;
    if old.join("hello.kura").exists() {
        fs::rename(old.join("hello.kura"), path.with_file_name("hello.kura"))?;
    }
    Ok(())
}

/// Random bytes from the system.
fn random<const LENGTH: usize>() -> Result<[u8; LENGTH], VaultError> {
    let mut bytes: [u8; LENGTH] = [0; LENGTH];
    getrandom::fill(&mut bytes).map_err(|_: getrandom::Error| VaultError::Encryption)?;
    Ok(bytes)
}

/// The start of a new file: the parameters, a salt and the key encrypted with the password.
fn new_header(password: &str, key: &Key) -> Result<Vec<u8>, VaultError> {
    let salt: [u8; SALT_LENGTH] = random()?;
    let mut header: Vec<u8> = Vec::with_capacity(HEADER_LENGTH);
    header.extend_from_slice(MARK);
    header.push(FORMAT_VERSION);
    for parameter in [MEMORY_KIB, ITERATIONS, LANES] {
        header.extend_from_slice(&parameter.to_le_bytes());
    }
    header.extend_from_slice(&salt);
    let wrapping_key: Key = derive_key(password, &salt, [MEMORY_KIB, ITERATIONS, LANES])?;
    let nonce: [u8; NONCE_LENGTH] = random()?;
    let wrapped: Vec<u8> = encrypt(&wrapping_key, &nonce, key.as_slice(), &header)?;
    header.extend_from_slice(&nonce);
    header.extend_from_slice(&wrapped);
    Ok(header)
}

/// Rejects files that are not vaults of the known format.
fn check_format(file: &[u8]) -> Result<(), VaultError> {
    if !file.starts_with(MARK) {
        return Err(VaultError::NotAVault);
    }
    if file.get(MARK.len()) != Some(&FORMAT_VERSION) {
        return Err(VaultError::UnknownVersion);
    }
    if file.len() < HEADER_LENGTH {
        return Err(VaultError::Damaged);
    }
    Ok(())
}

/// Decrypts the random key of a header that `check_format` accepted.
fn unwrap_key(header: &[u8], password: &str) -> Result<Key, VaultError> {
    let parameter = |index: usize| -> u32 {
        let start: usize = MARK.len() + 1 + 4 * index;
        let mut bytes: [u8; 4] = [0; 4];
        bytes.copy_from_slice(&header[start..start + 4]);
        u32::from_le_bytes(bytes)
    };
    let parameters: [u32; 3] = [parameter(0), parameter(1), parameter(2)];
    let [memory, iterations, lanes]: [u32; 3] = parameters;
    if memory > MOST_MEMORY_KIB || iterations > MOST_ITERATIONS || lanes > MOST_LANES {
        return Err(VaultError::Damaged);
    }
    let salt: &[u8] = &header[PARAMETERS_END..SALT_END];
    let wrapping_key: Key = derive_key(password, salt, parameters)?;
    let (nonce, wrapped): (&[u8], &[u8]) = header[SALT_END..].split_at(NONCE_LENGTH);
    let bytes: Zeroizing<Vec<u8>> = decrypt(&wrapping_key, nonce, wrapped, &header[..SALT_END])
        .ok_or(VaultError::WrongPassword)?;
    key_from(&bytes)
}

/// The key that Argon2id makes from the password, with its memory, iterations and lanes.
fn derive_key(password: &str, salt: &[u8], parameters: [u32; 3]) -> Result<Key, VaultError> {
    let [memory, iterations, lanes]: [u32; 3] = parameters;
    let parameters: Params = Params::new(memory, iterations, lanes, Some(KEY_LENGTH))
        .map_err(|_: argon2::Error| VaultError::Damaged)?;
    let mut key: Key = Zeroizing::new([0; KEY_LENGTH]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, parameters)
        .hash_password_into(password.as_bytes(), salt, key.as_mut_slice())
        .map_err(|_: argon2::Error| VaultError::Encryption)?;
    Ok(key)
}

/// Encrypts and authenticates `content`, together with the `context` that stays readable.
fn encrypt(key: &Key, nonce: &[u8], content: &[u8], context: &[u8]) -> Result<Vec<u8>, VaultError> {
    let cipher: XChaCha20Poly1305 =
        XChaCha20Poly1305::new_from_slice(key.as_slice()).map_err(|_| VaultError::Encryption)?;
    let nonce: &XNonce = nonce.try_into().map_err(|_| VaultError::Encryption)?;
    let payload: Payload<'_, '_> = Payload {
        msg: content,
        aad: context,
    };
    cipher
        .encrypt(nonce, payload)
        .map_err(|_: chacha20poly1305::aead::Error| VaultError::Encryption)
}

/// Decrypts what `encrypt` made, or `None` if the key, the data or the context differ.
fn decrypt(key: &Key, nonce: &[u8], data: &[u8], context: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let cipher: XChaCha20Poly1305 = XChaCha20Poly1305::new_from_slice(key.as_slice()).ok()?;
    let nonce: &XNonce = nonce.try_into().ok()?;
    let payload: Payload<'_, '_> = Payload {
        msg: data,
        aad: context,
    };
    cipher.decrypt(nonce, payload).ok().map(Zeroizing::new)
}

/// Writes a temporary file and renames it over the old one, so that only one file is kept.
fn replace_file(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary: PathBuf = path.with_extension("tmp");
    let mut file: File = File::create(&temporary)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)
}
