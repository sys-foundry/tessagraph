//! Keyed seal for review dossiers: HMAC-SHA-384 over the frozen content digest.
//! Dossiers of version 0.1.0 were sealed with HMAC-SHA256: they can still be
//! verified, no new one is made.
//!
//! This is a *symmetric* seal, not a public-key signature: whoever holds the
//! project key can produce a seal, and whoever holds it can also forge one.
//! What it buys is that a dossier cannot be altered — or a new one fabricated —
//! without the key, and that an auditor holding the key can check a printed
//! digest against a repository without trusting the tool that produced it.

use anyhow::{Context, Result};
use sha2::{Digest, Sha256, Sha384};
use std::fs;
use std::path::Path;

/// Creates a sensitive file readable only by its owner, from its first byte.
/// ANSSI: a strong key is useless if it is readable by every
/// account on the machine — 0600 on Unix, unchanged behavior elsewhere.
/// A key that was just created is never replaced: seals that nobody can verify
/// would be left.
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    crate::store::publish_new(path, data, true, crate::store::place_new)
}

/// HMAC (RFC 2104) over `msg`, with a hash that works on blocks of `BLOCK` bytes.
fn hmac<D: Digest, const BLOCK: usize>(key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut k = [0u8; BLOCK];
    let copy = |k: &mut [u8; BLOCK], from: &[u8]| k.iter_mut().zip(from).for_each(|(slot, b)| *slot = *b);
    if key.len() > BLOCK {
        copy(&mut k, &D::digest(key));
    } else {
        // Shorter than the block: the rest stays at zero.
        copy(&mut k, key);
    }
    let pad = |byte: u8| k.iter().map(|b| b ^ byte).collect::<Vec<u8>>();
    let inner = D::new().chain_update(pad(0x36)).chain_update(msg).finalize();
    let outer = D::new().chain_update(pad(0x5c)).chain_update(inner).finalize();
    outer.to_vec()
}

/// Seals of version 0.1.0, to verify them.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> Vec<u8> {
    hmac::<Sha256, 64>(key, msg)
}

pub fn hmac_sha384(key: &[u8], msg: &[u8]) -> Vec<u8> {
    hmac::<Sha384, 128>(key, msg)
}

/// Bytes written as hexadecimal digits, `None` when they are not.
pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.bytes().all(|b| b.is_ascii_hexdigit()) || !text.len().is_multiple_of(2) {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Where the project key lives: outside version control, one per repository.
pub fn key_path(root: &Path) -> std::path::PathBuf {
    crate::store::config_dir(root).join("signing.key")
}

/// The project key, `None` when there is none yet.
fn read_key(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read_to_string(path) {
        Ok(text) => parse_key(text.trim())
            .map(Some)
            .with_context(|| format!("unusable key {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// Load the project key, creating one on first use (64 hex chars = 32 bytes).
pub fn load_or_create_key(root: &Path) -> Result<Vec<u8>> {
    let path = key_path(root);
    if let Some(key) = read_key(&path)? {
        return Ok(key);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
        ignore_key(dir)?;
    }
    // No fallback: a guessable key is worse than no seal at all.
    let mut raw = [0u8; 32];
    {
        use std::io::Read;
        fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut raw))
            .context("no secure entropy source")?;
    }
    match write_private(&path, format!("{}\n", hex(&raw)).as_bytes()) {
        Ok(()) => Ok(raw.to_vec()),
        // Another command created it meanwhile: there is one key for all.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            read_key(&path)?.with_context(|| format!("cannot read {}", path.display()))
        }
        Err(e) => Err(e).with_context(|| format!("cannot create {}", path.display())),
    }
}

/// A damaged key is an error, never a reason to generate another one: every
/// seal made with the original would stop verifying.
fn parse_key(text: &str) -> Result<Vec<u8>> {
    unhex(text)
        .filter(|key| key.len() == 32)
        .context("64 hexadecimal characters expected")
}

/// Keeps the key out of version control, before the key itself exists.
fn ignore_key(dir: &Path) -> Result<()> {
    let path = dir.join(".gitignore");
    let mut text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    // The key, and the file it is written to before it takes its name.
    let missing: Vec<&str> = ["/signing.key", "/.signing.key.*.tmp"]
        .into_iter()
        .filter(|rule| {
            !text
                .lines()
                .any(|l| l.trim().trim_start_matches('/') == rule.trim_start_matches('/'))
        })
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for rule in missing {
        text.push_str(rule);
        text.push('\n');
    }
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))
}

/// Short public name of a key: the start of its SHA-384 digest.
pub fn fingerprint(key: &[u8]) -> String {
    short(&Sha384::new_with_prefix(KEY_LABEL).chain_update(key).finalize())
}

/// Name that version 0.1.0 printed for the same key.
pub fn fingerprint_v1(key: &[u8]) -> String {
    short(&Sha256::new_with_prefix(KEY_LABEL).chain_update(key).finalize())
}

const KEY_LABEL: &[u8] = b"tessagraph-signing-key:";

fn short(digest: &[u8]) -> String {
    hex(digest).chars().take(16).collect()
}

pub fn seal(key: &[u8], digest: &str) -> String {
    hex(&hmac_sha384(key, digest.as_bytes()))
}

/// Seal of version 0.1.0.
pub fn seal_v1(key: &[u8], digest: &str) -> String {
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

    #[test]
    fn hmac_sha384_matches_rfc4231() {
        assert_eq!(
            hex(&hmac_sha384(b"Jefe", b"what do ya want for nothing?")),
            "af45d2e376484031617f78d2b58a6b1b9c7ef464f5a01b47e42ec3736322445e8e2240ca5e69e2c78b3239ecfab21649"
        );
        // Case 6: a key longer than the 128-byte block.
        assert_eq!(
            hex(&hmac_sha384(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "4ece084485813e9088d2c63a041bc5b44f9ef1012a2b588f3cd11f05033ac4c60c2ef6ab4030fe8296248df163f44952"
        );
    }

    #[test]
    fn unhex_reads_back_hex_only() {
        assert_eq!(unhex("00fF0a"), Some(vec![0, 255, 10]));
        for bad in ["0", "0g", "+1", "é"] {
            assert_eq!(unhex(bad), None, "{bad}");
        }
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
        let ignored = std::fs::read_to_string(key_path(&root).with_file_name(".gitignore")).unwrap();
        assert_eq!(
            ignored, "/signing.key\n/.signing.key.*.tmp\n",
            "the key stays out of version control"
        );
        assert!(
            write_private(&key_path(&root), b"other").is_err(),
            "never replaced"
        );
        let left = std::fs::read_dir(key_path(&root).parent().unwrap())
            .unwrap()
            .count();
        assert_eq!(left, 2, "the key and .gitignore, no temporary file");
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
    fn first_uses_at_the_same_time_share_one_key() {
        let root = std::env::temp_dir().join(format!("tsg-seal-race-{}", std::process::id()));
        for round in 0..20 {
            let root = root.join(round.to_string());
            let start = std::sync::Barrier::new(4);
            let keys: Vec<_> = std::thread::scope(|s| {
                let runs: Vec<_> = (0..4)
                    .map(|_| {
                        s.spawn(|| {
                            start.wait();
                            load_or_create_key(&root).unwrap()
                        })
                    })
                    .collect();
                runs.into_iter().map(|r| r.join().unwrap()).collect()
            });
            assert!(keys.iter().all(|k| *k == keys[0]));
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn invalid_key_is_refused_and_never_replaced() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("tsg-sealx-{nanos}"));
        std::fs::create_dir_all(key_path(&root).parent().unwrap()).unwrap();
        // 64 non-hex characters: explicit error
        std::fs::write(key_path(&root), "z".repeat(64)).unwrap();
        assert!(load_or_create_key(&root).is_err());
        // key too short: refused too, and left untouched
        std::fs::write(key_path(&root), "abcd\n").unwrap();
        assert!(load_or_create_key(&root).is_err());
        assert_eq!(std::fs::read_to_string(key_path(&root)).unwrap(), "abcd\n");
    }
}
