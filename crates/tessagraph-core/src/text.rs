// ANSSI 0.1.2: exception scoped to this file (historical 2021 core) —
// surgical front-matter editing via slices derived from `find` on
// ASCII markers (bounded by construction); `.get()` rewrite in
// 0.2.0. The rest of the crate is under strict gate.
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
    // `'title': …` is the same key as `title: …`.
    let key = ['\'', '"']
        .iter()
        .find_map(|q| key.strip_prefix(*q)?.strip_suffix(*q))
        .unwrap_or(key);
    Some(key.to_string())
}

/// Continuation of a block: an indented line, or an item of an unindented
/// sequence.
fn belongs(line: &str) -> bool {
    !line.trim().is_empty()
        && (line.starts_with([' ', '\t']) || line.trim_end() == "-" || line.starts_with("- "))
}

/// Blank line or unindented comment: inside a block when the block goes on
/// after it, outside otherwise.
fn interlude(line: &str) -> bool {
    line.trim().is_empty() || line.starts_with('#')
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
                while i < lines.len() && (belongs(&lines[i]) || interlude(&lines[i])) {
                    i += 1;
                }
                // Trailing blank lines and comments belong to the next chunk.
                let mut end = i;
                while end > start + 1 && interlude(&lines[end - 1]) {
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
    // As the file will read back: the order of the links is not a change.
    let mut item = item.clone();
    item.normalize();
    let item = &item;
    let canonical = canonical_blocks(item)?;
    // Values as they were: a block whose value did not move keeps its own
    // quoting and comments, even where the serializer would write it otherwise.
    let previous = WorkItem::parse(original)
        .and_then(|old| canonical_blocks(&old))
        .unwrap_or_default();
    let unchanged = |key: &str| {
        let value =
            |blocks: &[(String, Vec<String>)]| blocks.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        value(&previous).is_some_and(|old| Some(old) == value(&canonical))
    };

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
                    if unchanged(&key) {
                        rebuilt.extend(lines);
                    } else {
                        // The comments written between the old lines survive.
                        rebuilt.extend(lines.into_iter().filter(|l| l.starts_with('#')));
                        rebuilt.extend(new_lines.clone());
                    }
                }
            }
        }
    }

    // Append managed keys the file did not carry, in canonical order.
    for (key, lines) in &canonical {
        if MANAGED_KEYS.contains(&key.as_str()) && !seen.contains(key) && !unchanged(key) {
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
    let new_body = item.trimmed_body();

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
    // A kept line can depend on a replaced one (`*alias` of a lost `&anchor`):
    // what is written must read back as the item, or not be written.
    let written = WorkItem::parse(&out)?;
    if canonical_blocks(&written)? != canonical || written.trimmed_body() != new_body {
        bail!("the edited file would not read back as `{}`", item.id);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Status};

    const HAND_EDITED: &str = "---\n# Reviewed by the chassis team on 2026-11-20\nid: REQ-0001\nkind: requirement\ntitle: Brake force distribution\nstatus: draft\nrevision: 1\nowner: chassis\nexternal_ticket: JIRA-4211\nattrs:\n  priority: must\n  verification: test\nlinks: []\n---\n\nThe system shall distribute braking force.\n";

    fn patched(original: &str, edit: impl Fn(&mut WorkItem)) -> String {
        let mut item = WorkItem::parse(original).unwrap();
        edit(&mut item);
        let out = patch_preserving(original, &item).unwrap();
        let again = WorkItem::parse(&out).unwrap();
        assert_eq!(again, item, "{out}");
        out
    }

    #[test]
    fn a_comment_inside_a_block_does_not_end_it() {
        let text = "---\nid: REQ-0001\nkind: requirement\ntitle: T\nattrs:\n  priority: must\n# Verification rationale\n  verification: test\nlinks:\n-\n  rel: verified_by\n  to: TC-0001\n---\n\nBody\n";
        let out = patched(text, |i| {
            i.attrs.remove("verification");
            i.links.clear();
        });
        assert!(!out.contains("verification: test"), "{out}");
        assert!(!out.contains("TC-0001"), "{out}");
        assert!(out.contains("# Verification rationale"), "{out}");
    }

    #[test]
    fn links_added_in_any_order_keep_the_rest() {
        use crate::model::Link;
        let link = |rel: &str, to: &str| Link {
            rel: rel.into(),
            to: to.into(),
        };
        let mut item = WorkItem::parse(HAND_EDITED).unwrap();
        item.links = vec![link("verified_by", "TC-0002"), link("derived_from", "NED-0001")];
        let out = patch_preserving(HAND_EDITED, &item).unwrap();
        assert!(out.contains("# Reviewed by the chassis team"), "{out}");
        assert!(out.contains("external_ticket: JIRA-4211"), "{out}");
        assert_eq!(WorkItem::parse(&out).unwrap().links.len(), 2);
    }

    #[test]
    fn a_lost_anchor_is_refused_rather_than_written() {
        let text = "---\nid: REQ-0001\nkind: requirement\ntitle: &t Shared\nowner: *t\n---\n\nBody\n";
        let mut item = WorkItem::parse(text).unwrap();
        assert_eq!(item.owner, "Shared");
        item.title = "New".into();
        assert!(patch_preserving(text, &item).is_err());
    }

    #[test]
    fn a_quoted_key_is_replaced_not_duplicated() {
        let text = "---\nid: REQ-0001\nkind: requirement\n'title': Old\n---\n\nBody\n";
        let out = patched(text, |i| i.title = "New".into());
        assert_eq!(out.matches("title").count(), 1, "{out}");
    }

    #[test]
    fn unchanged_values_keep_their_comments_and_quotes() {
        let text = "---\nid: REQ-0001\nkind: requirement\ntitle: \"Example\" # review note\nstatus: draft\n---\n\n    code()\n\nBody\n";
        let out = patched(text, |i| i.status = Status::InReview);
        assert!(out.contains("title: \"Example\" # review note"), "{out}");
        assert!(out.contains("\n    code()\n"), "{out}");
        assert!(!out.contains("revision"), "{out}");
    }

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
