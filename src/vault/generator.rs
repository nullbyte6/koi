//! Random passwords.

use zeroize::Zeroizing;

/// Fewest characters of a generated password.
pub const SHORTEST: usize = 8;

/// Most characters of a generated password.
pub const LONGEST: usize = 64;

const LETTERS: [&str; 2] = ["abcdefghijklmnopqrstuvwxyz", "ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!#$%&*+-=?@^_";

/// A password of `length` characters with lowercase and uppercase letters, plus digits and
/// symbols if asked, and at least one of each of those kinds.
pub fn generate(
    length: usize,
    digits: bool,
    symbols: bool,
) -> Result<Zeroizing<String>, getrandom::Error> {
    let mut kinds: Vec<&str> = LETTERS.to_vec();
    if digits {
        kinds.push(DIGITS);
    }
    if symbols {
        kinds.push(SYMBOLS);
    }
    let alphabet: Vec<char> = kinds.concat().chars().collect();
    let length: usize = length.clamp(SHORTEST, LONGEST);
    loop {
        let mut password: Zeroizing<String> = Zeroizing::new(String::with_capacity(length));
        for _ in 0..length {
            password.push(alphabet[random_below(alphabet.len())?]);
        }
        let complete: bool = kinds
            .iter()
            .all(|kind: &&str| password.chars().any(|each: char| kind.contains(each)));
        if complete {
            return Ok(password);
        }
    }
}

/// A random number under `limit`, all of them equally likely.
fn random_below(limit: usize) -> Result<usize, getrandom::Error> {
    let limit: u32 = limit as u32;
    let fair: u32 = u32::MAX - u32::MAX % limit;
    loop {
        let number: u32 = getrandom::u32()?;
        if number < fair {
            return Ok((number % limit) as usize);
        }
    }
}
