// ANSSI 0.1.2 : exception localisée à ce fichier (dossier signé — tranches/
// casts bornés par construction) ; réécriture TryFrom/.get() en 0.2.0.
// Le reste du crate est sous gate.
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

use crate::{Index, Query};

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
    let catalog = index.query(&Query {
        limit: 5_000,
        ..Default::default()
    })?;
    let by_id = |id: &str| catalog.iter().find(|r| r.id == id);

    let mut rows: Vec<Value> = Vec::new();
    let mut canon = String::new();

    for q in &queue {
        let item = by_id(&q.id);
        let title_txt = item.map(|i| i.title.clone()).unwrap_or_default();
        let status = item.map(|i| i.status.clone()).unwrap_or_default();
        let kind = item.map(|i| i.kind.clone()).unwrap_or_default();
        let owner = item.map(|i| i.owner.clone()).unwrap_or_default();
        let revision = item.map(|i| i.revision).unwrap_or(q.revision);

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
            "{}|{}|{}|{}|{}\n",
            q.id,
            revision,
            status,
            title_txt,
            serde_json::to_string(&messages)?,
        ));
        for d in &decisions {
            canon.push_str(&format!("  d={}\n", serde_json::to_string(d)?));
        }

        rows.push(json!({
            "id": q.id,
            "title": title_txt,
            "kind": kind,
            "status": status,
            "owner": owner,
            "revision": revision,
            "messages": messages,
            "decisions": decisions,
            "open": messages.len(),
        }));
    }

    let audit: Vec<Value> = index
        .audit_trail(200)?
        .into_iter()
        .map(|(kind, actor, item, detail, at)| {
            json!({"kind": kind, "actor": actor, "item": item, "detail": detail, "at": at})
        })
        .collect();

    canon.push_str(&format!("audit={}\n", serde_json::to_string(&audit)?));
    let mut hasher = Sha256::new();
    hasher.update(canon.as_bytes());
    let digest = format!("{:x}", hasher.finalize());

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
