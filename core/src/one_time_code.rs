//! Codes that the Core issues only on the Pi and that a person types into the Superapp.

use std::fmt;
use std::time::Duration;

use rand::seq::IndexedRandom;

use crate::secret::{self, SecretHash};

pub const VALIDITY: Duration = Duration::from_secs(15 * 60);

/// Crockford Base32: no I, L, O and U, because they are easy to confuse.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 60 bits, not guessable within the validity.
const LENGTH: usize = 12;
const GROUP_LENGTH: usize = 4;

/// Holds the characters without separators.
pub struct OneTimeCode(String);

impl OneTimeCode {
    pub fn generate() -> Self {
        let mut random = rand::rng();
        Self(
            std::iter::repeat_with(|| ALPHABET.choose(&mut random))
                .take(LENGTH)
                .flatten()
                .copied()
                .map(char::from)
                .collect(),
        )
    }

    /// Ignores separators and case, and reads the letters that Crockford Base32 leaves out as the digits they resemble.
    pub fn from_typed(typed: &str) -> Self {
        Self(
            typed
                .chars()
                .filter(|character| *character != '-' && !character.is_whitespace())
                .map(|character| match character.to_ascii_uppercase() {
                    'O' => '0',
                    'I' | 'L' => '1',
                    character => character,
                })
                .collect(),
        )
    }

    pub fn hash(&self) -> SecretHash {
        secret::hash(&self.0)
    }
}

/// Groups for reading aloud and typing: `XXXX-XXXX-XXXX`.
impl fmt::Display for OneTimeCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, character) in self.0.chars().enumerate() {
            if index > 0 && index % GROUP_LENGTH == 0 {
                formatter.write_str("-")?;
            }
            write!(formatter, "{character}")?;
        }
        Ok(())
    }
}
