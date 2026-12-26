// ANSSI 0.1.2 : exception localisée à ce fichier (noyau historique 2021) —
// édition chirurgicale du front-matter par tranches dérivées de `find` sur
// des marqueurs ASCII (bornées par construction) ; réécriture `.get()` en
// 0.2.0. Le reste du crate est sous gate stricte.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Surgical front-matter editing.
//!
//! The naive write path — parse, mutate, `crate::yaml::to_string`, overwrite —
//! is simple and loses things a human put in the file: comments, key order,
//! keys Tessagraph does not know about (a ticket number, a review note).
//!
//! This module rewrites **only the blocks whose value actually changed**, and
//! leaves every other line byte-identical. It is what makes hand editing and
//! UI editing coexist: a file can carry comments and foreign keys, and the
//! editor still edits it without flattening it.
//!
//! It is also what keeps `git diff` readable: a status change is a two-line
//! diff, not a whole-file rewrite.

use anyhow::{bail, Result};

use crate::model::WorkItem;

/// Top-level keys Tessagraph owns. Anything else in the front matter is foreign
/// and preserved verbatim.
pub const MANAGED_KEYS: &[&str] = &[
    "id", "pid", "kind", "title", "status", "revision", "owner", "doc", "context", "section", "attrs",
    "links",
];

#[derive(Debug, Clone)]
enum Chunk {
    /// A line that is not part of a managed block (comment, blank, foreign key).
    Line(String),
    /// A top-level `key:` block, possibly multi-line.
    Block { key: String, lines: Vec<String> },
}

fn split_document(text: &str) -> Result<(String, String)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rest = text
        .strip_prefix("---")
        .ok_or_else(|| anyhow::anyhow!("missing front matter"))?;
    let rest = match rest.find('\n') {
        Some(pos) => &rest[pos + 1..],
        None => bail!("front matter is not terminated"),
    };
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let probe = line.trim_end_matches(['\r', '\n']);
        if probe == "---" || probe == "..." {
            let front = rest[..offset].to_string();
            let body = rest[offset + line.len()..].trim_start_matches('\n').to_string();
            return Ok((front, body));
        }
        offset += line.len();
    }
    bail!("front matter is not terminated by `---`")
}

fn key_of(line: &str) -> Option<String> {
    if line.starts_with(' ') || line.starts_with('\t') || line.starts_with('-') {
        return None;
    }
    let trimmed = line.trim_end();
    let (key, _) = trimmed.split_once(':')?;
    if key.is_empty() || key.contains(' ') {
        return None;
    }
    Some(key.to_string())
}

fn chunk_front(front: &str) -> Vec<Chunk> {
    let lines: Vec<String> = front.lines().map(|s| s.to_string()).collect();
    let mut chunks = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        match key_of(&lines[i]) {
            Some(key) => {
                let start = i;
                i += 1;
                while i < lines.len() {
                    let line = &lines[i];
                    let continuation = line.starts_with(' ')
                        || line.starts_with('\t')
                        || line.starts_with("- ")
                        || line.trim().is_empty();
                    if continuation {
                        i += 1;
                    } else {
                        break;
                    }
                }
                // Trailing blank lines belong to the next chunk, not this one.
                let mut end = i;
                while end > start + 1 && lines[end - 1].trim().is_empty() {
                    end -= 1;
                }
                chunks.push(Chunk::Block {
                    key,
                    lines: lines[start..end].to_vec(),
                });
                for line in &lines[end..i] {
                    chunks.push(Chunk::Line(line.clone()));
                }
            }
            None => {
                chunks.push(Chunk::Line(lines[i].clone()));
                i += 1;
            }
        }
    }
    chunks
}

fn canonical_blocks(item: &WorkItem) -> Result<Vec<(String, Vec<String>)>> {
    let yaml = crate::yaml::to_string(item)?;
    let mut out = Vec::new();
    for chunk in chunk_front(&yaml) {
        if let Chunk::Block { key, lines } = chunk {
            out.push((key, lines));
        }
    }
    Ok(out)
}

/// Rewrite `original`, changing only the front-matter blocks whose value moved.
pub fn patch_preserving(original: &str, item: &WorkItem) -> Result<String> {
    let (front, _old_body) = split_document(original)?;
    let mut chunks = chunk_front(&front);
    let canonical = canonical_blocks(item)?;

    // Replace or drop existing blocks.
    let mut rebuilt: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for chunk in chunks.drain(..) {
        match chunk {
            Chunk::Line(line) => rebuilt.push(line),
            Chunk::Block { key, lines } => {
                if !MANAGED_KEYS.contains(&key.as_str()) {
                    rebuilt.extend(lines);
                    continue;
                }
                seen.push(key.clone());
                // The key disappeared from the model (empty optional): drop it.
                if let Some((_, new_lines)) = canonical.iter().find(|(k, _)| *k == key) {
                    if new_lines != &lines {
                        rebuilt.extend(new_lines.clone());
                    } else {
                        rebuilt.extend(lines);
                    }
                }
            }
        }
    }

    // Append managed keys the file did not carry, in canonical order.
    for (key, lines) in &canonical {
        if MANAGED_KEYS.contains(&key.as_str()) && !seen.contains(key) {
            let is_empty_default = lines.len() == 1
                && (lines[0].ends_with("[]")
                    || lines[0].ends_with("{}")
                    || lines[0].ends_with("''")
                    || lines[0].ends_with("\"\""));
            if !is_empty_default {
                rebuilt.extend(lines.clone());
            }
        }
    }

    let new_front = rebuilt.join("\n");
    let new_body = item.body.trim();

    let mut out = String::from("---\n");
    if !new_front.is_empty() {
        out.push_str(&new_front);
        if !new_front.ends_with('\n') {
            out.push('\n');
        }
    }
    out.push_str("---\n");
    if !new_body.is_empty() {
        out.push('\n');
        out.push_str(new_body);
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Status};

    const HAND_EDITED: &str = "---\n# Reviewed by the chassis team on 2026-11-20\nid: REQ-0001\nkind: requirement\ntitle: Brake force distribution\nstatus: draft\nrevision: 1\nowner: chassis\nexternal_ticket: JIRA-4211\nattrs:\n  priority: must\n  verification: test\nlinks: []\n---\n\nThe system shall distribute braking force.\n";

    #[test]
    fn comment_and_foreign_key_survive_a_status_change() {
        let mut item = WorkItem::parse(HAND_EDITED).unwrap();
        item.status = Status::InReview;
        item.revision = 2;
        let out = patch_preserving(HAND_EDITED, &item).unwrap();

        assert!(out.contains("# Reviewed by the chassis team on 2026-11-20"));
        assert!(out.contains("external_ticket: JIRA-4211"));
        assert!(out.contains("status: in_review"));
        assert!(out.contains("revision: 2"));

        let again = WorkItem::parse(&out).unwrap();
        assert_eq!(again.status, Status::InReview);
        assert_eq!(again.revision, 2);
        assert_eq!(again.body, item.body);
    }

    #[test]
    fn untouched_file_is_byte_identical() {
        let item = WorkItem::parse(HAND_EDITED).unwrap();
        let out = patch_preserving(HAND_EDITED, &item).unwrap();
        // Only the trailing newline normalisation is allowed.
        assert_eq!(out.trim_end(), HAND_EDITED.trim_end());
    }

    #[test]
    fn body_change_keeps_front_matter() {
        let mut item = WorkItem::parse(HAND_EDITED).unwrap();
        item.body = "Rewritten prose.".to_string();
        let out = patch_preserving(HAND_EDITED, &item).unwrap();
        assert!(out.contains("external_ticket: JIRA-4211"));
        assert!(out.contains("Rewritten prose."));
        assert!(!out.contains("distribute braking force"));
    }

    #[test]
    fn links_block_is_replaced_only_when_changed() {
        let mut item = WorkItem::parse(HAND_EDITED).unwrap();
        item.add_link("verified_by", "TC-0009");
        let out = patch_preserving(HAND_EDITED, &item).unwrap();
        assert!(out.contains("TC-0009"));
        assert!(out.contains("# Reviewed by"));
        let reparsed = WorkItem::parse(&out).unwrap();
        assert_eq!(reparsed.targets("verified_by"), vec!["TC-0009"]);
    }

    #[test]
    fn new_item_has_no_comment_loss_path() {
        let mut item = WorkItem::new("REQ-0002", Kind::Requirement(), "Fresh");
        item.body = "Body.".into();
        let rendered = item.to_text().unwrap();
        let reparsed = WorkItem::parse(&rendered).unwrap();
        assert_eq!(reparsed, item);
    }
}
