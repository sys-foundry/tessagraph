//! Content digests: SHA-384, as the CNSA 2.0 suite wants.
//!
//! Tessagraph 0.1 wrote SHA-256 digests in the baselines. They are still
//! recognised, by their length, and never written again.

use sha2::{Digest, Sha256, Sha384};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-384 of `text`, as 96 hexadecimal characters.
pub fn sha384(text: &str) -> String {
    hex(&Sha384::digest(text.as_bytes()))
}

/// Does `text` still have the digest `recorded` by this version, or by 0.1?
pub fn matches(text: &str, recorded: &str) -> bool {
    match recorded.len() {
        96 => sha384(text) == recorded,
        64 => hex(&Sha256::digest(text.as_bytes())) == recorded,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Published examples of FIPS 180-4 for the message "abc".
    const ABC_384: &str = "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed\
                           8086072ba1e7cc2358baeca134c825a7";
    const ABC_256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn new_digests_are_sha384() {
        assert_eq!(sha384("abc"), ABC_384);
        assert!(matches("abc", ABC_384));
        assert!(!matches("abd", ABC_384));
    }

    #[test]
    fn digests_of_the_first_version_are_still_recognised() {
        assert!(matches("abc", ABC_256));
        assert!(!matches("abd", ABC_256));
    }

    #[test]
    fn a_shortened_digest_never_matches() {
        assert!(!matches("abc", ""));
        assert!(!matches("abc", &ABC_384[..64]));
        assert!(!matches("abc", &ABC_256[..12]));
    }
}
