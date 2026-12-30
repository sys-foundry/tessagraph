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

/// Writes a sensitive file readable only by its owner.
/// ANSSI: a strong key is useless if it is readable by every
/// account on the machine — 0600 on Unix, unchanged behavior elsewhere.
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
        // v0.1.2 (ANSSI): zipped iterators instead of slices — the zip
        // stops at the shorter side (32 hashed bytes, 64-byte array).
        for (slot, b) in k.iter_mut().zip(h.finalize()) {
            *slot = b;
        }
    } else {
        // key shorter than the block: the array starts at zero, the zip
        // copies only `key.len()` bytes (zero padding preserved).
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

    // -- added coverage: long/short key branches, persistence, seal, fingerprint --

    #[test]
    fn hex_encode_les_octets() {
        assert_eq!(hex(&[0x00, 0xff, 0x0a]), "00ff0a");
        assert_eq!(hex(&[]), "");
    }

    #[test]
    fn hmac_cle_longue_passe_par_le_hachage_de_cle() {
        // key > 64 bytes: condensed before use, so different from its
        // 64-byte truncation — yet perfectly deterministic.
        let longue = vec![0xaau8; 100];
        let a = hex(&hmac_sha256(&longue, b"message"));
        assert_eq!(a, hex(&hmac_sha256(&longue, b"message")));
        assert_ne!(a, hex(&hmac_sha256(&longue[..64], b"message")));
    }

    #[test]
    fn cle_persiste_avec_les_bons_droits_et_se_recharge() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("tsg-seale-{nanos}"));
        std::fs::create_dir_all(&root).unwrap();
        let cle = load_or_create_key(&root).unwrap();
        assert_eq!(cle.len(), 32);
        // reloaded as-is, without regeneration
        assert_eq!(load_or_create_key(&root).unwrap(), cle);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(key_path(&root)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "the key is readable only by its owner");
        }
        // seal roundtrip: verify = re-seal and compare
        let scelle = seal(&cle, "digest-gele");
        assert_eq!(scelle, seal(&cle, "digest-gele"));
        assert_ne!(
            scelle,
            seal(&cle, "digest-modifie"),
            "tampered digest → verification fails"
        );
        assert_ne!(
            scelle,
            seal(&[0u8; 32], "digest-gele"),
            "other key → verification fails"
        );
        // empreinte publique : stable, distincte, courte
        assert_eq!(fingerprint(&cle), fingerprint(&cle));
        assert_ne!(fingerprint(&cle), fingerprint(&[0u8; 32]));
        assert_eq!(fingerprint(&cle).len(), 16);
    }

    #[test]
    fn cle_hex_invalide_est_rejetee_et_cle_courte_est_regenereree() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("tsg-sealx-{nanos}"));
        std::fs::create_dir_all(key_path(&root).parent().unwrap()).unwrap();
        // 64 non-hex characters: explicit error
        std::fs::write(key_path(&root), "z".repeat(64)).unwrap();
        assert!(load_or_create_key(&root).is_err());
        // key too short: regenerated cleanly
        std::fs::write(key_path(&root), "abcd\n").unwrap();
        let cle = load_or_create_key(&root).unwrap();
        assert_eq!(cle.len(), 32);
    }
}
