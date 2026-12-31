// ANSSI 0.1.2: exception scoped to this file (signed dossier — slices/
// casts bounded by construction); TryFrom/.get() rewrite in 0.2.0.
// The rest of the crate is under gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Signed review dossier: every comment, decision and governance act of the
//! project, frozen into a JSON model, with a SHA-384 digest of that content.
//! Typst turns the model into the PDF; nothing in the PDF is computed at layout
//! time, so the digest can be recomputed later from the repository alone
//! (`tessagraph review --verify`).
//!
//! A dossier is evidence: it holds everything or it is not made. There is no
//! limit on its size, and `content` counts what it read against the tables.
//!
//! Version 0.1.0 made dossiers of another format, with a SHA-256 digest and
//! limits. `digest_v1` recomputes it, only to verify those.

use anyhow::Result;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256, Sha384};
use std::collections::{BTreeMap, HashSet};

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

/// Date of the index, in milliseconds since 1970, as people read it. What is
/// not such a number is kept as it is.
fn moment(at: &str) -> String {
    match at.parse::<u64>() {
        Ok(ms) => iso8601(ms / 1_000).replace(" UTC", &format!(".{:03} UTC", ms % 1_000)),
        Err(_) => at.to_string(),
    }
}

/// Changes with the meaning or the order of the fields below.
const FORMAT: u32 = 2;

/// What the digest covers, in the order of the fields.
#[derive(Debug, Serialize)]
struct Content {
    format: u32,
    rows: Vec<Row>,
    attributes: Vec<AttributeDecision>,
    audit: Vec<Act>,
}

#[derive(Debug, Serialize)]
struct Row {
    id: String,
    title: String,
    kind: String,
    status: String,
    owner: String,
    revision: u32,
    /// The object is no longer in the project; what was said about it stays.
    deleted: bool,
    open: usize,
    messages: Vec<Message>,
    decisions: Vec<Decision>,
    /// The last decision of each person.
    standing: Vec<Decision>,
}

#[derive(Debug, Serialize)]
struct Message {
    number: i64,
    /// 0 for the first message of a thread, 1 for an answer to it, and so on.
    depth: usize,
    actor: String,
    body: String,
    at: String,
    resolved: bool,
}

#[derive(Debug, Clone, Serialize)]
struct Decision {
    actor: String,
    meaning: String,
    revision: u32,
    at: String,
    /// Digest of the text decided on. Absent before 0.2.0.
    content: Option<String>,
}

/// Version 0.1.0 kept the decisions taken in the web interface in the attribute
/// `review`, without the name of the person. They are shown, not counted.
#[derive(Debug, Serialize)]
struct AttributeDecision {
    id: String,
    value: String,
}

#[derive(Debug, Serialize)]
struct Act {
    kind: String,
    actor: String,
    item: String,
    detail: String,
    at: String,
}

/// A comment as the index holds it.
struct Said {
    parent: Option<i64>,
    message: Message,
}

/// The messages of one object, each thread followed by its answers.
fn in_threads(said: Vec<Said>) -> Vec<Message> {
    let known: HashSet<i64> = said.iter().map(|s| s.message.number).collect();
    let mut answers: BTreeMap<Option<i64>, Vec<Message>> = BTreeMap::new();
    for s in said {
        // An answer to a message that is gone starts a thread of its own.
        let parent = s.parent.filter(|p| known.contains(p));
        answers.entry(parent).or_default().push(s.message);
    }
    let mut out = Vec::new();
    let mut next = answers.remove(&None).unwrap_or_default();
    next.reverse();
    while let Some(message) = next.pop() {
        for mut answer in answers
            .remove(&Some(message.number))
            .unwrap_or_default()
            .into_iter()
            .rev()
        {
            answer.depth = message.depth + 1;
            next.push(answer);
        }
        out.push(message);
    }
    out
}

fn standing(decisions: &[Decision]) -> Vec<Decision> {
    let mut seen = HashSet::new();
    // Newest first.
    decisions
        .iter()
        .filter(|d| seen.insert(d.actor.as_str()))
        .cloned()
        .collect()
}

fn content(index: &Index) -> Result<Content> {
    // One state of the database, even when a server writes to it meanwhile.
    let tx = index.conn.unchecked_transaction()?;

    let mut said: BTreeMap<String, Vec<Said>> = BTreeMap::new();
    let mut stmt = tx.prepare(
        "SELECT item_id, uid, parent_uid, author, body, created_at, resolved FROM comments ORDER BY uid",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        said.entry(r.get(0)?).or_default().push(Said {
            parent: r.get(2)?,
            message: Message {
                number: r.get(1)?,
                depth: 0,
                actor: r.get(3)?,
                body: r.get(4)?,
                at: moment(&r.get::<_, String>(5)?),
                resolved: r.get::<_, i64>(6)? != 0,
            },
        });
    }

    let mut decided: BTreeMap<String, Vec<Decision>> = BTreeMap::new();
    let mut stmt = tx.prepare(&format!(
        "SELECT item_id, actor, meaning, revision, at, content FROM approvals ORDER BY {}",
        crate::gov::NEWEST_DECISION
    ))?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        decided.entry(r.get(0)?).or_default().push(Decision {
            actor: r.get(1)?,
            meaning: r.get(2)?,
            revision: r.get(3)?,
            at: moment(&r.get::<_, String>(4)?),
            content: r.get(5)?,
        });
    }

    let mut out = Vec::new();
    let mut stmt = tx.prepare(
        "SELECT t.item_id, i.title, i.kind, i.status, i.owner, i.revision
         FROM (SELECT item_id FROM comments UNION SELECT item_id FROM approvals) t
         LEFT JOIN items i ON i.id = t.item_id ORDER BY t.item_id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let text = |column: usize| r.get::<_, Option<String>>(column).map(Option::unwrap_or_default);
        let revision: Option<u32> = r.get(5)?;
        let messages = in_threads(said.remove(&id).unwrap_or_default());
        let decisions = decided.remove(&id).unwrap_or_default();
        out.push(Row {
            title: text(1)?,
            kind: text(2)?,
            status: text(3)?,
            owner: text(4)?,
            deleted: revision.is_none(),
            revision: revision.unwrap_or(0),
            open: messages.iter().filter(|m| m.depth == 0 && !m.resolved).count(),
            messages,
            standing: standing(&decisions),
            decisions,
            id,
        });
    }

    let mut stmt = tx.prepare(
        "SELECT i.id, a.value FROM attrs a JOIN items i ON i.uid = a.uid
         WHERE a.key = 'review' AND lower(a.value) IN ('reviewed', 'approved', 'rejected') ORDER BY i.id",
    )?;
    let attributes = stmt
        .query_map([], |r| {
            Ok(AttributeDecision {
                id: r.get(0)?,
                value: r.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut stmt = tx.prepare("SELECT action, actor, item_id, detail, at FROM audit ORDER BY uid DESC")?;
    let audit = stmt
        .query_map([], |r| {
            Ok(Act {
                kind: r.get(0)?,
                actor: r.get(1)?,
                item: r.get(2)?,
                detail: r.get(3)?,
                at: moment(&r.get::<_, String>(4)?),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    for (table, kept) in [
        ("comments", out.iter().map(|r| r.messages.len()).sum::<usize>()),
        ("approvals", out.iter().map(|r| r.decisions.len()).sum()),
        ("audit", audit.len()),
    ] {
        let there: i64 = tx.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
        if there != kept as i64 {
            anyhow::bail!(
                "the dossier would hold {kept} of the {there} entries of `{table}`: it is not made"
            );
        }
    }
    Ok(Content {
        format: FORMAT,
        rows: out,
        attributes,
        audit,
    })
}

fn digest_of(content: &Content) -> Result<String> {
    // JSON separates the fields, and a structure always writes them in one order.
    Ok(tessagraph_core::seal::hex(&Sha384::digest(serde_json::to_vec(
        content,
    )?)))
}

/// Digest that a dossier made now would carry.
pub fn digest(index: &Index) -> Result<String> {
    digest_of(&content(index)?)
}

/// Build the dossier model.
pub fn build(
    index: &Index,
    project: &str,
    key: &str,
    title: &str,
    signer: &str,
    role: &str,
    signing_key: Option<&[u8]>,
) -> Result<Value> {
    let content = content(index)?;
    let digest = digest_of(&content)?;
    let seal = signing_key.map(|k| tessagraph_core::seal::seal(k, &digest));
    let fingerprint = signing_key.map(tessagraph_core::seal::fingerprint);
    let decided = content.rows.iter().filter(|r| !r.decisions.is_empty());
    let outdated = decided
        .clone()
        .filter(|r| r.decisions.iter().all(|d| d.revision != r.revision))
        .count();

    Ok(json!({
        "format": content.format,
        "project": {"name": project, "key": key},
        "title": title,
        "generated_at": now_iso(),
        "signer": signer,
        "role": role,
        "digest": digest,
        "seal": seal,
        "key_fingerprint": fingerprint,
        "counts": {
            "items": content.rows.len(),
            "decided": decided.count(),
            "outdated": outdated,
            "messages": content.rows.iter().map(|r| r.messages.len()).sum::<usize>(),
            "audit": content.audit.len(),
        },
        "rows": content.rows,
        "attributes": content.attributes,
        "audit": content.audit,
    }))
}

/// Digest of the dossiers of version 0.1.0: the first message of each thread, the
/// 500 objects with the latest comments, the last 200 entries of the audit
/// trail. It must not change: people hold PDF files that carry it.
pub fn digest_v1(index: &Index) -> Result<String> {
    // In the order of the keys that `serde_json` wrote then.
    #[derive(Serialize)]
    struct Message {
        actor: String,
        at: String,
        body: String,
    }
    #[derive(Serialize)]
    struct Decision {
        actor: String,
        at: String,
        meaning: String,
        revision: u32,
    }
    #[derive(Serialize)]
    struct Act {
        actor: String,
        at: String,
        detail: String,
        item: String,
        kind: String,
    }
    let mut canon = String::new();
    let mut decisions = index
        .conn
        .prepare("SELECT actor, at, meaning, revision FROM approvals WHERE item_id = ?1 ORDER BY uid DESC")?;
    for q in index.review_queue(500)? {
        let messages: Vec<Message> = index
            .threads(&q.id)?
            .into_iter()
            .map(|c| Message {
                actor: c.author,
                at: c.at,
                body: c.body,
            })
            .collect();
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
        let rows = decisions.query_map([&q.id], |r| {
            Ok(Decision {
                actor: r.get(0)?,
                at: r.get(1)?,
                meaning: r.get(2)?,
                revision: r.get(3)?,
            })
        })?;
        for d in rows {
            canon.push_str(&format!("  d={}\n", serde_json::to_string(&d?)?));
        }
    }
    let audit: Vec<Act> = index
        .audit_trail(200)?
        .into_iter()
        .map(|(at, actor, kind, item, detail)| Act {
            actor,
            at,
            detail,
            item,
            kind,
        })
        .collect();
    canon.push_str(&format!("audit={}\n", serde_json::to_string(&audit)?));
    Ok(tessagraph_core::seal::hex(&Sha256::digest(canon.as_bytes())))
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
        idx.approve("REQ-0001", "bob", "approved", &crate::gov::seen(1))
            .unwrap();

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
        idx.approve("REQ-0001", "bob", "approved", &crate::gov::seen(2))
            .unwrap();
        idx.approve("REQ-0001", "bob", "approved", &crate::gov::seen(2))
            .unwrap(); // duplicate ignored
        idx.add_comment("REQ-0002", "carol", "on steering", None).unwrap();

        let d = build(&idx, "P", "K", "T", "S", "r", None).unwrap();
        // counters: 2 items, 1 decided, on another revision than the present one
        assert_eq!(d["counts"]["items"].as_u64(), Some(2));
        assert_eq!(d["counts"]["decided"].as_u64(), Some(1));
        assert_eq!(d["counts"]["outdated"].as_u64(), Some(1));
        assert_eq!(d["counts"]["messages"].as_u64(), Some(3));
        assert_eq!(d["counts"]["audit"].as_u64(), Some(5));

        let lignes = d["rows"].as_array().unwrap();
        let r1 = lignes.iter().find(|l| l["id"] == "REQ-0001").unwrap();
        assert_eq!(r1["title"], "Braking");
        assert_eq!(r1["kind"], "requirement");
        assert_eq!(r1["status"], "draft");
        assert_eq!(r1["open"].as_u64(), Some(1));

        let msgs = r1["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(
            (&msgs[1]["actor"], &msgs[1]["depth"]),
            (&json!("dave"), &json!(1))
        );
        assert_eq!(msgs[0]["actor"], "alice");
        assert_eq!(msgs[0]["body"], "a question?");
        assert!(msgs[0]["at"].as_str().unwrap().ends_with(" UTC"));

        // decisions: ON CONFLICT DO NOTHING uniqueness → a single row
        let dec = r1["decisions"].as_array().unwrap();
        assert_eq!(dec.len(), 1);
        assert_eq!(dec[0]["actor"], "bob");
        assert_eq!(dec[0]["meaning"], "approved");
        assert_eq!(dec[0]["content"], crate::gov::seen(2).to_string());
        assert_eq!(dec[0]["revision"].as_u64(), Some(2));

        // audit: newest first, typed items
        // (3 comments + 2 approvals: the duplicate is audited too)
        let audit = d["audit"].as_array().unwrap();
        assert_eq!(audit.len(), 5);
        assert_eq!(audit[0]["actor"], "carol");
        assert_eq!(audit[0]["kind"], "comment");
        assert_eq!(audit[0]["item"], "REQ-0002");
        assert!(audit[0]["at"].as_str().unwrap().ends_with(" UTC"));
    }

    fn model(idx: &Index) -> Value {
        build(idx, "P", "K", "T", "S", "r", None).unwrap()
    }

    #[test]
    fn answers_follow_their_message_and_count_in_the_digest() {
        let idx = index_peuple("answers");
        let say = |who: &str, parent| idx.add_comment("REQ-0001", who, "text", parent).unwrap();
        let first = say("a", None);
        say("b", None);
        let answer = say("a.1", Some(first));
        say("a.2", Some(first));
        let before = digest(&idx).unwrap();
        say("a.1.1", Some(answer));
        assert_ne!(digest(&idx).unwrap(), before);
        assert_eq!(before.len(), 96);
        let d = model(&idx);
        let order: Vec<(&str, u64)> = d["rows"][0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| (m["actor"].as_str().unwrap(), m["depth"].as_u64().unwrap()))
            .collect();
        assert_eq!(order, [("a", 0), ("a.1", 1), ("a.1.1", 2), ("a.2", 1), ("b", 0)]);
        assert_eq!(d["rows"][0]["open"], 2);
    }

    #[test]
    fn nothing_is_left_out_whatever_the_size() {
        let idx = Index::open_memory(&racine_unique("size")).unwrap();
        for n in 0..620 {
            let id = format!("REQ-{n:04}");
            item_factice(&idx, &id, "Title");
            idx.add_comment(&id, "alice", "seen", None).unwrap();
        }
        let d = model(&idx);
        assert_eq!(d["rows"].as_array().unwrap().len(), 620);
        assert_eq!(d["audit"].as_array().unwrap().len(), 620);
    }

    #[test]
    fn what_was_said_of_a_deleted_object_stays() {
        let idx = index_peuple("deleted");
        idx.approve("REQ-0002", "bob", "approved", &crate::gov::seen(1))
            .unwrap();
        idx.conn
            .execute("DELETE FROM items WHERE id = 'REQ-0002'", [])
            .unwrap();
        let d = model(&idx);
        assert_eq!(d["rows"][0]["id"], "REQ-0002");
        assert_eq!(d["rows"][0]["deleted"], true);
        assert_eq!(d["rows"][0]["decisions"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn an_incomplete_dossier_is_not_made() {
        let idx = index_peuple("incomplete");
        idx.add_comment("REQ-0001", "alice", "lost", None).unwrap();
        // Two messages that answer each other: no thread leads to them.
        idx.conn
            .execute_batch(
                "INSERT INTO comments(uid, item_id, parent_uid, author, body, created_at)
                 VALUES (8, 'REQ-0001', 9, 'x', 'x', '1'), (9, 'REQ-0001', 8, 'x', 'x', '1');",
            )
            .unwrap();
        let error = build(&idx, "P", "K", "T", "S", "r", None)
            .unwrap_err()
            .to_string();
        assert!(error.contains("1 of the 3 entries of `comments`"), "{error}");
    }

    #[test]
    fn the_last_word_of_each_person_stands() {
        let idx = index_peuple("standing");
        for (who, meaning) in [
            ("bob", "approved"),
            ("bob", "rejected"),
            ("zoe", "reviewed"),
            ("bob", "approved"),
        ] {
            idx.approve("REQ-0001", who, meaning, &crate::gov::seen(1))
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let d = model(&idx);
        let word = |n: usize| {
            let s = &d["rows"][0]["standing"][n];
            (s["actor"].as_str().unwrap(), s["meaning"].as_str().unwrap())
        };
        assert_eq!((word(0), word(1)), (("bob", "approved"), ("zoe", "reviewed")));
        assert_eq!(d["rows"][0]["standing"].as_array().unwrap().len(), 2);
        assert_eq!(
            d["audit"].as_array().unwrap().len(),
            4,
            "every act is in the journal"
        );
        assert_eq!(d["counts"]["outdated"], 0);
    }

    #[test]
    fn a_decision_kept_as_an_attribute_is_shown() {
        let idx = index_peuple("attribute");
        idx.conn
            .execute(
                "INSERT INTO attrs(uid, key, value) SELECT uid, 'review', 'approved' FROM items WHERE id = 'REQ-0002'",
                [],
            )
            .unwrap();
        let d = model(&idx);
        assert_eq!(d["attributes"], json!([{"id": "REQ-0002", "value": "approved"}]));
        assert_eq!(d["counts"]["decided"], 0);
    }

    /// The digest printed by the program of version 0.1.0 for this content.
    #[test]
    fn dossiers_of_0_1_0_can_still_be_verified() {
        let idx = index_peuple("v1");
        idx.conn.execute_batch(V1_CONTENT).unwrap();
        assert_eq!(digest_v1(&idx).unwrap(), V1_DIGEST);
    }

    const V1_CONTENT: &str = "
        INSERT INTO comments(item_id, author, body, parent_uid, created_at) VALUES
          ('REQ-0001', 'alice', 'a \"question\"?', NULL, '1767180000001'),
          ('REQ-0001', 'dave', 'answer', 1, '1767180000002'),
          ('REQ-0002', 'carol', 'é | x', NULL, '1767180000003');
        INSERT INTO approvals(item_id, actor, meaning, revision, at) VALUES
          ('REQ-0001', 'bob', 'approved', 1, '1767180000004'),
          ('REQ-0001', 'bob', 'rejected', 2, '1767180000005');
        INSERT INTO audit(at, actor, action, item_id, detail) VALUES
          ('1767180000001', 'alice', 'comment', 'REQ-0001', 'thread 1'),
          ('1767180000004', 'bob', 'approved', 'REQ-0001', 'revision 1');";
    const V1_DIGEST: &str = "643fd26293c07cd4c75fc09ddf19f2d06a79d87945d51230aa21101e8a4b174e";
}
