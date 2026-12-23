//! Keyed seal for review dossiers: HMAC-SHA256 over the frozen content digest.
//!
//! This is a *symmetric* seal, not a public-key signature: whoever holds the
//! project key can produce a seal, and whoever holds it can also forge one.
//! What it buys is that a dossier cannot be altered — or a new one fabricated —
//! without the key, and that an auditor holding the key can check a printed
//! digest against a repository without trusting the tool that produced it.

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

/// Écrit un fichier sensible en le rendant lisible par son seul propriétaire.
/// ANSSI : la solidité d'une clé ne sert à rien si elle est lisible par tous
/// les comptes de la machine — 0600 sur Unix, comportement inchangé ailleurs.
fn write_private(path: &Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    std::fs::write(path, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

const BLOCK: usize = 64;

/// HMAC-SHA256 (RFC 2104) over `msg`. Straight implementation: no dependency,
/// no ambiguity about which variant is used.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; BLOCK];
    if key.len() > BLOCK {
        let mut h = Sha256::new();
        h.update(key);
        // v0.1.2 (ANSSI) : itérateurs zippés au lieu de tranches — le zip
        // s'arrête à la plus courte (32 octets de haché, tableau de 64).
        for (slot, b) in k.iter_mut().zip(h.finalize()) {
            *slot = b;
        }
    } else {
        // clé plus courte que le bloc : le tableau démarre à zéro, le zip
        // ne recopie que `key.len()` octets (bourrage zéro préservé).
        for (slot, b) in k.iter_mut().zip(key) {
            *slot = *b;
        }
    }
    let mut inner = Vec::with_capacity(BLOCK + msg.len());
    inner.extend(k.iter().map(|b| b ^ 0x36));
    inner.extend_from_slice(msg);
    let mut h = Sha256::new();
    h.update(&inner);
    let inner_hash = h.finalize();

    let mut outer = Vec::with_capacity(BLOCK + 32);
    outer.extend(k.iter().map(|b| b ^ 0x5c));
    outer.extend_from_slice(&inner_hash);
    let mut h2 = Sha256::new();
    h2.update(&outer);
    h2.finalize().into()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Where the project key lives: outside version control, one per repository.
pub fn key_path(root: &Path) -> std::path::PathBuf {
    crate::store::config_dir(root).join("signing.key")
}

/// Load the project key, creating one on first use (64 hex chars = 32 bytes).
pub fn load_or_create_key(root: &Path) -> Result<Vec<u8>> {
    let path = key_path(root);
    if let Ok(text) = fs::read_to_string(&path) {
        let text = text.trim();
        if text.len() == 64 {
            let mut out = Vec::with_capacity(32);
            for i in (0..64).step_by(2) {
                out.push(u8::from_str_radix(&text[i..i + 2], 16).context("bad key hex")?);
            }
            return Ok(out);
        }
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut raw = [0u8; 32];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        use std::io::Read;
        f.read_exact(&mut raw).context("no entropy source")?;
    } else {
        // Fallback: hash of time + pid is weaker but still non-constant.
        let mut h = Sha256::new();
        h.update(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
                .to_le_bytes(),
        );
        h.update(std::process::id().to_le_bytes());
        raw.copy_from_slice(&h.finalize());
    }
    write_private(&path, format!("{}\n", hex(&raw)))?;
    Ok(raw.to_vec())
}

/// Short public fingerprint of a key (first 16 hex chars of its hash).
pub fn fingerprint(key: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b"tessagraph-signing-key:");
    h.update(key);
    let d = hex(&h.finalize());
    d[..16].to_string()
}

pub fn seal(key: &[u8], digest: &str) -> String {
    hex(&hmac_sha256(key, digest.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_rfc4231_case_2() {
        // RFC 4231 test case 2: key "Jefe", data "what do ya want for nothing?"
        let got = hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?"));
        assert_eq!(
            got,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }
}
