//! Local passwords.
//!
//! PBKDF2-HMAC-SHA-512 rather than Argon2id: it rests on SHA-512 alone, as the
//! CNSA 2.0 suite wants, at the price of a weaker resistance to graphics cards.
//! The number of iterations is stored with each hash, so it can grow later.

use anyhow::{anyhow, Context, Result};
use sha2::Sha512;
use subtle::ConstantTimeEq as _;

use crate::secret::{hex, unhex};
use crate::Refused;

/// OWASP minimum for PBKDF2-HMAC-SHA-512.
#[cfg(not(test))]
const ITERATIONS: u32 = 220_000;
#[cfg(test)]
const ITERATIONS: u32 = 1_000;

const SCHEME: &str = "pbkdf2-sha512";
const MIN_CHARS: usize = 12;
const MAX_BYTES: usize = 1024;

/// Length is the only rule: composition rules push people to weaker choices.
pub(crate) fn check(password: &str) -> Result<(), Refused> {
    if password.chars().count() < MIN_CHARS {
        return Err(Refused("the password needs at least 12 characters"));
    }
    if password.len() > MAX_BYTES {
        return Err(Refused("the password is too long"));
    }
    Ok(())
}

pub(crate) fn hash(password: &str) -> Result<String> {
    let mut salt = [0u8; 32];
    getrandom::fill(&mut salt).map_err(|e| anyhow!("no secure entropy source: {e}"))?;
    let key = derive(password, &salt, ITERATIONS);
    Ok(format!("{SCHEME}${ITERATIONS}${}${}", hex(&salt), hex(&key)))
}

pub(crate) fn verify(password: &str, stored: &str) -> Result<bool> {
    let mut parts = stored.split('$');
    let (Some(SCHEME), Some(rounds), Some(salt), Some(key), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return Err(anyhow!("unknown password format in the accounts file"));
    };
    let rounds = rounds.parse().context("damaged password entry")?;
    let salt = unhex(salt).context("damaged password entry")?;
    let key = unhex(key).context("damaged password entry")?;
    if password.len() > MAX_BYTES {
        return Ok(false);
    }
    Ok(derive(password, &salt, rounds).as_slice().ct_eq(&key).into())
}

/// Spend the time of a verification when there is no password to compare with:
/// the delay must not tell which accounts exist.
pub(crate) fn waste(password: &str) {
    if password.len() <= MAX_BYTES {
        let _ = std::hint::black_box(derive(password, &[0u8; 32], ITERATIONS));
    }
}

fn derive(password: &str, salt: &[u8], rounds: u32) -> [u8; 64] {
    pbkdf2::pbkdf2_hmac_array::<Sha512, 64>(password.as_bytes(), salt, rounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_recognised_and_another_is_not() {
        let stored = hash("correct horse battery").unwrap();
        assert!(stored.starts_with("pbkdf2-sha512$"));
        assert!(!stored.contains("correct"));
        assert!(verify("correct horse battery", &stored).unwrap());
        assert!(!verify("correct horse batterz", &stored).unwrap());
        assert_ne!(stored, hash("correct horse battery").unwrap(), "salted");
    }

    /// Published vector for PBKDF2-HMAC-SHA-512 (password, salt, 1 round).
    #[test]
    fn the_derivation_matches_a_known_vector() {
        assert_eq!(
            hex(&derive("password", b"salt", 1)),
            "867f70cf1ade02cff3752599a3a53dc4af34c7a669815ae5d513554e1c8cf252\
             c02d470a285a0501bad999bfe943c08f050235d7d68b1da55e63f73b60a57fce"
        );
    }

    #[test]
    fn a_damaged_entry_is_an_error_and_never_a_success() {
        for bad in [
            "",
            "x",
            "pbkdf2-sha512$1$zz$00",
            "bcrypt$1$00$00",
            "pbkdf2-sha512$1$00$00$00",
        ] {
            assert!(verify("whatever it is", bad).is_err(), "{bad}");
        }
        assert!(!verify("whatever it is", "pbkdf2-sha512$1$00$").unwrap());
    }

    #[test]
    fn short_and_huge_passwords_are_refused() {
        assert!(check("elevenchars").is_err());
        assert!(check("twelve chars").is_ok());
        assert!(check("éééééééééééé").is_ok(), "characters, not bytes");
        assert!(check(&"x".repeat(2000)).is_err());
    }
}
