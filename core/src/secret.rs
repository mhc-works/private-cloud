//! Random secrets and the hash under which the database knows them.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// 256 bits cannot be guessed, so a fast hash is enough for storage.
const TOKEN_LENGTH_BYTES: usize = 32;

pub type SecretHash = [u8; 32];

pub fn random_token() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; TOKEN_LENGTH_BYTES]>())
}

pub fn hash(secret: &str) -> SecretHash {
    Sha256::digest(secret).into()
}
