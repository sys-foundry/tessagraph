//! Random secrets, and the form in which they are kept.

use anyhow::{anyhow, Result};
use sha2::{Digest, Sha384};

/// 256 random bits from the system, in hexadecimal.
pub(crate) fn random() -> Result<String> {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|e| anyhow!("no secure entropy source: {e}"))?;
    Ok(hex(&raw))
}

/// Only this digest of a secret is stored: reading the file opens no session.
/// The secrets are random and long, so they need no slow hash.
pub(crate) fn digest(secret: &str) -> String {
    hex(&Sha384::digest(secret.as_bytes()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}
