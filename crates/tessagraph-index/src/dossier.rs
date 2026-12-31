// ANSSI 0.1.2: exception scoped to this file (signed dossier — slices/
// casts bounded by construction); TryFrom/.get() rewrite in 0.2.0.
// The rest of the crate is under gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Signed review dossier: the approval queue frozen into a JSON model plus a
//! SHA-256 digest over exactly what that model contains. Typst turns the model
//! into the PDF; nothing in the PDF is computed at layout time, so the digest
//! can be recomputed later from the repository alone (`tessagraph review --verify`).

use anyhow::Result;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::Index;

/// Civil date from Unix seconds (Howard Hinnant's algorithm), UTC.
pub fn iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 {
        yoe + era * 400 + 1
    } else {
        yoe + era * 400
    };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3_600,
        (rem % 3_600) / 60,
        rem % 60
    )
}

pub fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    iso8601(secs)
}

fn pick(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(|x| x.as_str()))
        .unwrap_or("")
        .to_string()
}

/// Normalise a comment/approval object coming from the index into the flat
/// shape the template consumes (the index structs may grow fields; the
/// template must not care).
fn message(v: &Value) -> Value {
    json!({
        "actor": pick(v, &["actor", "author", "user"]),
        "body": pick(v, &["body", "text", "comment"]),
        "at": pick(v, &["at", "created_at", "when", "ts"]),
    })
}

fn decision(v: &Value) -> Value {
    json!({
        "actor": pick(v, &["actor", "author"]),
        "meaning": pick(v, &["meaning", "verdict", "decision"]),
        "revision": v.get("revision").and_then(|x| x.as_u64()).unwrap_or(0),
        "at": pick(v, &["at", "created_at", "when", "ts"]),
    })
}

/// Build the dossier model. `rows` = the live review queue, frozen by revision.
pub fn build(
    index: &Index,
    project: &str,
    key: &str,
    title: &str,
    signer: &str,
    role: &str,
    signing_key: Option<&[u8]>,
) -> Result<Value> {
    let queue = index.review_queue(500)?;
    let mut rows: Vec<Value> = Vec::new();
    let mut canon = String::new();

    for q in &queue {
        let raw_threads = serde_json::to_value(index.threads(&q.id)?)?;
        let raw_decisions = serde_json::to_value(index.approvals_for(&q.id)?)?;
        let messages: Vec<Value> = raw_threads
            .as_array()
            .map(|a| a.iter().map(message).collect())
            .unwrap_or_default();
        let decisions: Vec<Value> = raw_decisions
            .as_array()
            .map(|a| a.iter().map(decision).collect())
            .unwrap_or_default();

        canon.push_str(&format!(
            "{}|{}|{}|{}|{}|{}|{}\n",
            q.id,
            q.revision,
            q.kind,
            q.status,
            q.owner,
            q.title,
            serde_json::to_string(&messages)?,
        ));
        for d in &decisions {
            canon.push_str(&format!("  d={}\n", serde_json::to_string(d)?));
        }

        rows.push(json!({
            "id": q.id,
            "title": q.title,
            "kind": q.kind,
            "status": q.status,
            "owner": q.owner,
            "revision": q.revision,
            "messages": messages,
            "decisions": decisions,
            "open": q.open_threads,
        }));
    }

    let audit: Vec<Value> = index
        .audit_trail(200)?
        .into_iter()
        // audit_trail returns (at, actor, action, item_id, detail)
        .map(|(at, actor, action, item_id, detail)| {
            json!({"kind": action, "actor": actor, "item": item_id, "detail": detail, "at": at})
        })
        .collect();

    canon.push_str(&format!("audit={}\n", serde_json::to_string(&audit)?));
    let mut hasher = Sha256::new();
    hasher.update(canon.as_bytes());
    let digest = tessagraph_core::seal::hex(&hasher.finalize());

    let seal = signing_key.map(|k| tessagraph_core::seal::seal(k, &digest));
    let fingerprint = signing_key.map(tessagraph_core::seal::fingerprint);

    let decided = rows
        .iter()
        .filter(|r| {
            r.get("decisions")
                .and_then(|d| d.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false)
        })
        .count();

    Ok(json!({
        "project": {"name": project, "key": key},
        "title": title,
        "generated_at": now_iso(),
        "signer": signer,
        "role": role,
        "digest": digest,
        "seal": seal,
        "key_fingerprint": fingerprint,
        "counts": {
            "items": rows.len(),
            "decided": decided,
            "messages": rows.iter().map(|r| r["messages"].as_array().map(|a| a.len()).unwrap_or(0)).sum::<usize>(),
        },
        "rows": rows,
        "audit": audit,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Unique temporary root per test: the `Index`'s `root` is not
    /// used by `build` (in-memory index), only the name must be unique.
    fn racine_unique(nom: &str) -> std::path::PathBuf {
        static COMPTEUR: AtomicUsize = AtomicUsize::new(0);
        let n = COMPTEUR.fetch_add(1, Ordering::SeqCst);
        let racine =
            std::env::temp_dir().join(format!("tessagraph-dossier-{}-{}-{}", std::process::id(), n, nom));
        let _ = std::fs::remove_dir_all(&racine);
        std::fs::create_dir_all(&racine).unwrap();
        racine
    }

    /// Inserts a minimal `items` row: `build` joins the review queue
    /// (`review_queue`) with the item catalog (`query`).
    fn item_factice(idx: &Index, id: &str, titre: &str) {
        idx.conn
            .execute(
                "INSERT INTO items(id, kind, title, status, revision, owner, doc, section, path, size, mtime, hash, body)
                 VALUES (?1, 'requirement', ?2, 'draft', 1, '', '', '', ?3, 0, 0, '', '')",
                rusqlite::params![id, titre, format!("items/{id}.md")],
            )
            .unwrap();
    }

    fn index_peuple(nom: &str) -> Index {
        let racine = racine_unique(nom);
        let idx = Index::open_memory(&racine).unwrap();
        item_factice(&idx, "REQ-0001", "Braking");
        item_factice(&idx, "REQ-0002", "Direction");
        idx
    }

    #[test]
    fn digest_covers_owner_and_kind_and_open_counts_unresolved_threads() {
        let idx = index_peuple("owner");
        let uid = idx.add_comment("REQ-0001", "alice", "ok?", None).unwrap();
        idx.resolve_comment(uid, true).unwrap();
        let a = build(&idx, "P", "K", "T", "S", "r", None).unwrap();
        assert_eq!(a["rows"][0]["open"].as_u64(), Some(0));
        for change in ["owner = 'zoe'", "kind = 'architecture'"] {
            idx.conn
                .execute(&format!("UPDATE items SET {change}"), [])
                .unwrap();
            let b = build(&idx, "P", "K", "T", "S", "r", None).unwrap();
            assert_ne!(a["digest"], b["digest"], "{change}");
        }
    }

    #[test]
    fn iso8601_epoque_et_date_connue() {
        // Unix epoch
        assert_eq!(iso8601(0), "1970-01-01 00:00:00 UTC");
        // 1,700,000,000 s, computed by hand: day 19,675, remainder 80,000 s
        // → 22:13:20 on November 14, 2023
        assert_eq!(iso8601(1_700_000_000), "2023-11-14 22:13:20 UTC");
    }

    #[test]
    fn now_iso_a_le_format_attendu() {
        let s = now_iso();
        assert_eq!(s.len(), 23, "YYYY-MM-DD HH:MM:SS UTC expected, got: {s}");
        assert!(s.ends_with(" UTC"));
        let o = s.as_bytes();
        assert_eq!(o[4], b'-');
        assert_eq!(o[7], b'-');
        assert_eq!(o[10], b' ');
        assert_eq!(o[13], b':');
        assert_eq!(o[16], b':');
    }

    #[test]
    fn digest_stable_et_sceau_hmac() {
        let idx = index_peuple("stable");
        idx.add_comment("REQ-0001", "alice", "revue", None).unwrap();
        idx.approve("REQ-0001", "bob", "approved", 1).unwrap();

        let a = build(&idx, "Project", "KEY", "Report", "Marie", "engineer", None).unwrap();
        let b = build(&idx, "Project", "KEY", "Report", "Marie", "engineer", None).unwrap();
        // same content → same digest
        assert_eq!(a["digest"], b["digest"]);
        // the canon covers only the data: the dossier header is free
        let autre = build(&idx, "Other", "X", "Title", "Jean", "rq", None).unwrap();
        assert_eq!(a["digest"], autre["digest"]);
        // without a key: no seal
        assert!(a["seal"].is_null());
        assert!(a["key_fingerprint"].is_null());

        // with a key: unchanged digest, HMAC seal and 16-hex fingerprint
        let cle: &[u8] = b"test-signing-key";
        let c = build(&idx, "Project", "KEY", "Report", "Marie", "engineer", Some(cle)).unwrap();
        assert_eq!(c["digest"], a["digest"]);
        let attendu = tessagraph_core::seal::seal(cle, a["digest"].as_str().unwrap());
        assert_eq!(c["seal"].as_str(), Some(attendu.as_str()));
        let empreinte = tessagraph_core::seal::fingerprint(cle);
        assert_eq!(c["key_fingerprint"].as_str(), Some(empreinte.as_str()));
        assert_eq!(empreinte.len(), 16);
    }

    #[test]
    fn digest_bouge_quand_le_contenu_bouge() {
        let idx = index_peuple("bouge");
        idx.add_comment("REQ-0001", "alice", "before", None).unwrap();
        let avant = build(&idx, "P", "K", "T", "S", "r", None).unwrap();
        idx.add_comment("REQ-0001", "alice", "after", None).unwrap();
        let apres = build(&idx, "P", "K", "T", "S", "r", None).unwrap();
        assert_ne!(avant["digest"], apres["digest"]);
    }

    #[test]
    fn structure_json_rows_decisions_messages_audit() {
        let idx = index_peuple("structure");
        let racine = idx.add_comment("REQ-0001", "alice", "a question?", None).unwrap();
        idx.add_comment("REQ-0001", "dave", "reply", Some(racine))
            .unwrap();
        idx.approve("REQ-0001", "bob", "approved", 2).unwrap();
        idx.approve("REQ-0001", "bob", "approved", 2).unwrap(); // duplicate ignored
        idx.add_comment("REQ-0002", "carol", "on steering", None).unwrap();

        let d = build(&idx, "P", "K", "T", "S", "r", None).unwrap();
        // counters: 2 items in queue, 1 decided, 2 root messages
        assert_eq!(d["counts"]["items"].as_u64(), Some(2));
        assert_eq!(d["counts"]["decided"].as_u64(), Some(1));
        assert_eq!(d["counts"]["messages"].as_u64(), Some(2));

        let lignes = d["rows"].as_array().unwrap();
        let r1 = lignes.iter().find(|l| l["id"] == "REQ-0001").unwrap();
        assert_eq!(r1["title"], "Braking");
        assert_eq!(r1["kind"], "requirement");
        assert_eq!(r1["status"], "draft");
        assert_eq!(r1["open"].as_u64(), Some(1));

        // messages: roots only, author normalized → actor
        let msgs = r1["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0]["actor"], "alice");
        assert_eq!(msgs[0]["body"], "a question?");
        // millisecond timestamp produced by `gov::add_comment`
        assert!(msgs[0]["at"].as_str().unwrap().parse::<i64>().is_ok());

        // decisions: ON CONFLICT DO NOTHING uniqueness → a single row
        let dec = r1["decisions"].as_array().unwrap();
        assert_eq!(dec.len(), 1);
        assert_eq!(dec[0]["actor"], "bob");
        assert_eq!(dec[0]["meaning"], "approved");
        assert_eq!(dec[0]["revision"].as_u64(), Some(2));

        // audit: newest first, typed items
        // (3 comments + 2 approvals: the duplicate is audited too)
        let audit = d["audit"].as_array().unwrap();
        assert_eq!(audit.len(), 5);
        assert_eq!(audit[0]["actor"], "carol");
        assert_eq!(audit[0]["kind"], "comment");
        assert_eq!(audit[0]["item"], "REQ-0002");
        assert!(audit[0]["at"].as_str().unwrap().parse::<i64>().is_ok());
    }
}
