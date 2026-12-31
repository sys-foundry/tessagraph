//! Audit journal: who did what, when, on what, with which result.
//!
//! Rows are only added: triggers refuse any other change, and each row holds the
//! SHA-384 digest of the previous one. A row changed or removed in the middle
//! breaks the chain. Someone who controls the machine can still rewrite the whole
//! file, or cut its end: keep the last digest somewhere else to detect it.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use sha2::{Digest, Sha384};

use crate::secret::hex;

pub(crate) const DDL: &str = "
CREATE TABLE IF NOT EXISTS journal(
  seq     INTEGER PRIMARY KEY,
  at      INTEGER NOT NULL,
  actor   TEXT NOT NULL,
  action  TEXT NOT NULL,
  project TEXT NOT NULL,
  target  TEXT NOT NULL,
  outcome TEXT NOT NULL,
  hash    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS journal_actor ON journal(actor, seq);
CREATE INDEX IF NOT EXISTS journal_project ON journal(project, seq);
CREATE TRIGGER IF NOT EXISTS journal_no_update BEFORE UPDATE ON journal
  BEGIN SELECT RAISE(ABORT, 'the journal is append-only'); END;
CREATE TRIGGER IF NOT EXISTS journal_no_delete BEFORE DELETE ON journal
  BEGIN SELECT RAISE(ABORT, 'the journal is append-only'); END;
";

/// One event, before it is dated and numbered.
#[derive(Debug, Clone, Copy, Default)]
pub struct Event<'a> {
    pub actor: &'a str,
    pub action: &'a str,
    pub project: &'a str,
    pub target: &'a str,
    pub outcome: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub seq: i64,
    /// Milliseconds since 1970, by the clock of the server.
    pub at: i64,
    pub actor: String,
    pub action: String,
    pub project: String,
    pub target: String,
    pub outcome: String,
    pub hash: String,
}

/// Which entries to read, newest first.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub actor: Option<String>,
    pub project: Option<String>,
    /// Only entries older than this number: the next page.
    pub before: Option<i64>,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verification {
    pub entries: i64,
    /// Digest of the last entry, to keep elsewhere.
    pub last_hash: String,
    /// First entry that does not follow from the previous one.
    pub broken_at: Option<i64>,
}

/// Each field is preceded by its length: no two different entries can give the
/// same bytes.
fn chain(previous: &str, seq: i64, at: i64, event: &Event) -> String {
    let mut hasher = Sha384::new();
    hasher.update(seq.to_be_bytes());
    hasher.update(at.to_be_bytes());
    for field in [
        previous,
        event.actor,
        event.action,
        event.project,
        event.target,
        event.outcome,
    ] {
        hasher.update((field.len() as u64).to_be_bytes());
        hasher.update(field.as_bytes());
    }
    hex(&hasher.finalize())
}

pub(crate) fn append(conn: &mut Connection, at: i64, event: &Event) -> Result<()> {
    // Another process, such as the command line, may write at the same time.
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    append_in(&tx, at, event)?;
    tx.commit()?;
    Ok(())
}

/// Inside a transaction of the caller: the change and its trace are written
/// together, or not at all.
pub(crate) fn append_in(tx: &Connection, at: i64, event: &Event) -> Result<()> {
    let last: Option<(i64, String)> = tx
        .query_row(
            "SELECT seq, hash FROM journal ORDER BY seq DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (seq, previous) = last.unwrap_or_default();
    let seq = seq.saturating_add(1);
    tx.execute(
        "INSERT INTO journal(seq, at, actor, action, project, target, outcome, hash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            seq,
            at,
            event.actor,
            event.action,
            event.project,
            event.target,
            event.outcome,
            chain(&previous, seq, at, event)
        ],
    )?;
    Ok(())
}

fn entry(r: &rusqlite::Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        seq: r.get(0)?,
        at: r.get(1)?,
        actor: r.get(2)?,
        action: r.get(3)?,
        project: r.get(4)?,
        target: r.get(5)?,
        outcome: r.get(6)?,
        hash: r.get(7)?,
    })
}

const COLUMNS: &str = "seq, at, actor, action, project, target, outcome, hash";

pub(crate) fn read(conn: &Connection, filter: &Filter) -> Result<Vec<Entry>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM journal
         WHERE (?1 IS NULL OR actor = ?1) AND (?2 IS NULL OR project = ?2) AND (?3 IS NULL OR seq < ?3)
         ORDER BY seq DESC LIMIT ?4"
    ))?;
    let rows = stmt.query_map(
        params![
            filter.actor,
            filter.project,
            filter.before,
            i64::try_from(filter.limit).unwrap_or(i64::MAX)
        ],
        entry,
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn verify(conn: &Connection) -> Result<Verification> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM journal ORDER BY seq"))?;
    let mut result = Verification {
        entries: 0,
        last_hash: String::new(),
        broken_at: None,
    };
    for row in stmt.query_map([], entry)? {
        let row = row?;
        let expected = result.entries.saturating_add(1);
        let event = Event {
            actor: &row.actor,
            action: &row.action,
            project: &row.project,
            target: &row.target,
            outcome: &row.outcome,
        };
        let sound = row.seq == expected && row.hash == chain(&result.last_hash, row.seq, row.at, &event);
        if !sound && result.broken_at.is_none() {
            result.broken_at = Some(row.seq);
        }
        result.entries = expected;
        result.last_hash = row.hash;
    }
    Ok(result)
}

/// The entries as CSV, for a spreadsheet: a cell that would start a formula is
/// preceded by an apostrophe.
pub fn to_csv(entries: &[Entry]) -> String {
    let cell = |text: &str| {
        let text = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
            format!("'{text}")
        } else {
            text.to_string()
        };
        format!("\"{}\"", text.replace('"', "\"\""))
    };
    let mut out = String::from("seq,at_ms,actor,action,project,target,outcome,sha384\r\n");
    for e in entries {
        let cells = [&e.actor, &e.action, &e.project, &e.target, &e.outcome, &e.hash].map(|c| cell(c));
        out.push_str(&format!("{},{},{}\r\n", e.seq, e.at, cells.join(",")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal(n: i64) -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(DDL).unwrap();
        for i in 0..n {
            let target = format!("REQ-{i}");
            let event = Event {
                actor: if i % 2 == 0 { "alice" } else { "bob" },
                action: "PATCH",
                project: "brakes",
                target: &target,
                outcome: "200",
            };
            append(&mut conn, 1000 + i, &event).unwrap();
        }
        conn
    }

    #[test]
    fn an_intact_journal_verifies() {
        let conn = journal(5);
        let v = verify(&conn).unwrap();
        assert_eq!((v.entries, v.broken_at), (5, None));
        assert_eq!(v.last_hash.len(), 96, "SHA-384");
        assert_eq!(verify(&journal(0)).unwrap().broken_at, None);
    }

    #[test]
    fn rows_cannot_be_changed_or_removed() {
        let conn = journal(3);
        assert!(conn.execute("UPDATE journal SET actor = 'eve'", []).is_err());
        assert!(conn.execute("DELETE FROM journal WHERE seq = 2", []).is_err());
    }

    #[test]
    fn tampering_past_the_triggers_shows() {
        for sql in [
            "UPDATE journal SET actor = 'eve' WHERE seq = 3",
            "UPDATE journal SET at = 1 WHERE seq = 3",
            "DELETE FROM journal WHERE seq = 3",
        ] {
            let conn = journal(5);
            conn.execute_batch("DROP TRIGGER journal_no_update; DROP TRIGGER journal_no_delete;")
                .unwrap();
            conn.execute(sql, []).unwrap();
            assert!(verify(&conn).unwrap().broken_at.is_some(), "{sql}");
        }
    }

    #[test]
    fn text_cannot_slide_from_one_field_to_the_next() {
        let a = Event {
            actor: "ab",
            action: "c",
            ..Default::default()
        };
        let b = Event {
            actor: "a",
            action: "bc",
            ..Default::default()
        };
        assert_ne!(chain("", 1, 1, &a), chain("", 1, 1, &b));
    }

    #[test]
    fn reading_filters_and_pages() {
        let conn = journal(6);
        let page = |before| {
            let filter = Filter {
                actor: Some("alice".into()),
                before,
                limit: 2,
                ..Default::default()
            };
            read(&conn, &filter)
                .unwrap()
                .iter()
                .map(|e| e.seq)
                .collect::<Vec<_>>()
        };
        assert_eq!(page(None), [5, 3]);
        assert_eq!(page(Some(3)), [1]);
    }

    #[test]
    fn csv_quotes_and_defuses_formulas() {
        let conn = journal(0);
        let mut conn = conn;
        let event = Event {
            actor: "=cmd()",
            target: "a \"b\", c",
            ..Default::default()
        };
        append(&mut conn, 7, &event).unwrap();
        let csv = to_csv(
            &read(
                &conn,
                &Filter {
                    limit: 9,
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        assert!(
            csv.contains("1,7,\"'=cmd()\",\"\",\"\",\"a \"\"b\"\", c\""),
            "{csv}"
        );
    }
}
