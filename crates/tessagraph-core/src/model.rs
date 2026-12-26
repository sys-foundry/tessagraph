//! Work item model: the atom of an Tessagraph repository.
//!
//! An item is a Markdown file with a YAML front matter. The front matter is the
//! machine-readable part (identity, workflow state, traceability links), the
//! Markdown body is the human prose that ends up in the rendered document.

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::str::FromStr;

/// Artifact types. Seven are built in; the set is open — any type declared in
/// `.tessagraph/schema.yaml` is a valid kind, so a project defines its own object
/// types without recompiling (see `schema.rs`).
///
/// The id is interned once per process, which keeps `Kind` `Copy` (it is passed
/// around by value everywhere) and makes equality a pointer/length compare. Only
/// *distinct* type ids are allocated, never per item, so the cost is bounded by
/// the metamodel — a few dozen strings — even at a million artefacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Kind(&'static str);

impl Kind {
    pub fn new(id: impl Into<String>) -> Self {
        let raw = id.into();
        let cleaned: String = raw
            .trim()
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        Kind(intern(cleaned.trim_matches('_')))
    }

    pub fn requirement() -> Self {
        Kind::new("requirement")
    }
    pub fn arch() -> Self {
        Kind::new("arch")
    }
    pub fn testcase() -> Self {
        Kind::new("testcase")
    }
    pub fn risk() -> Self {
        Kind::new("risk")
    }
    pub fn defect() -> Self {
        Kind::new("defect")
    }
    pub fn change() -> Self {
        Kind::new("change")
    }
    pub fn sop() -> Self {
        Kind::new("sop")
    }

    pub fn as_str(&self) -> &str {
        self.0
    }

    /// Display label. Built-ins keep their historical wording; a custom type
    /// gets its id humanised (`hazard` -> `Hazard`, `safety_goal` -> `Safety goal`).
    pub fn label(&self) -> String {
        match self.0 {
            "acronym" => "Acronym".into(),
            "requirement" => "Requirement".into(),
            "arch" => "Architecture".into(),
            "testcase" => "Test case".into(),
            "risk" => "Risk".into(),
            "defect" => "Defect".into(),
            "change" => "Change request".into(),
            "sop" => "Procedure".into(),
            other => {
                let spaced = other.replace('_', " ");
                let mut chars = spaced.chars();
                match chars.next() {
                    Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            }
        }
    }

    /// The built-in seven, in historical order.
    pub fn all() -> Vec<Kind> {
        vec![
            Kind::requirement(),
            Kind::arch(),
            Kind::testcase(),
            Kind::risk(),
            Kind::defect(),
            Kind::change(),
            Kind::sop(),
        ]
    }

    pub fn is_builtin(&self) -> bool {
        matches!(
            self.0,
            "requirement" | "arch" | "testcase" | "risk" | "defect" | "change" | "sop"
        )
    }
}

fn intern(s: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static POOL: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let pool = POOL.get_or_init(|| Mutex::new(HashSet::new()));
    let mut set = pool.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = set.get(s) {
        return existing;
    }
    let leaked: &'static str = Box::leak(s.to_string().into_boxed_str());
    set.insert(leaked);
    leaked
}

impl Serialize for Kind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for Kind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(Kind::new(s))
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl FromStr for Kind {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        let t = s.trim().to_ascii_lowercase();
        let canonical = match t.as_str() {
            "req" => "requirement",
            "tc" | "test" => "testcase",
            "architecture" => "arch",
            "bug" => "defect",
            "cr" => "change",
            "procedure" => "sop",
            other => other,
        };
        if canonical.is_empty() {
            return Err(anyhow!("empty kind"));
        }
        Ok(Kind::new(canonical))
    }
}

impl PartialEq<str> for Kind {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}
impl PartialEq<&str> for Kind {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl Kind {
    #[allow(non_snake_case)]
    pub fn Requirement() -> Self {
        Kind::requirement()
    }
    #[allow(non_snake_case)]
    pub fn Arch() -> Self {
        Kind::arch()
    }
    #[allow(non_snake_case)]
    pub fn Testcase() -> Self {
        Kind::testcase()
    }
    #[allow(non_snake_case)]
    pub fn Risk() -> Self {
        Kind::risk()
    }
    #[allow(non_snake_case)]
    pub fn Defect() -> Self {
        Kind::defect()
    }
    #[allow(non_snake_case)]
    pub fn Change() -> Self {
        Kind::change()
    }
    #[allow(non_snake_case)]
    pub fn Sop() -> Self {
        Kind::sop()
    }
}

/// Workflow state. Transitions are declared in `.tessagraph/config.yaml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Draft,
    InReview,
    Approved,
    Implemented,
    Verified,
    Obsolete,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::InReview => "in_review",
            Status::Approved => "approved",
            Status::Implemented => "implemented",
            Status::Verified => "verified",
            Status::Obsolete => "obsolete",
        }
    }

    /// States that count as "active" (still part of the current baseline scope).
    pub fn is_active(self) -> bool {
        self != Status::Obsolete
    }

    /// States in which the item is considered frozen for review purposes.
    pub fn is_frozen(self) -> bool {
        matches!(self, Status::Approved | Status::Implemented | Status::Verified)
    }

    pub fn all() -> &'static [Status] {
        &[
            Status::Draft,
            Status::InReview,
            Status::Approved,
            Status::Implemented,
            Status::Verified,
            Status::Obsolete,
        ]
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Status {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "draft" | "new" => Ok(Status::Draft),
            "in_review" | "review" | "in_review_pending" => Ok(Status::InReview),
            "approved" | "released" => Ok(Status::Approved),
            "implemented" | "done" => Ok(Status::Implemented),
            "verified" | "passed" => Ok(Status::Verified),
            "obsolete" | "dropped" => Ok(Status::Obsolete),
            other => Err(anyhow!(
                "unknown status `{other}` — expected: draft, in_review, approved, implemented, verified, obsolete"
            )),
        }
    }
}

/// A directed, typed traceability link stored on the source side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub rel: String,
    pub to: String,
}

/// One tracked artifact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkItem {
    pub id: String,
    /// Project-global identifier (`PR-0001`): unique across every type. The
    /// document-facing id is built from it (see `render::document_id`).
    #[serde(default)]
    pub pid: String,
    pub kind: Kind,
    pub title: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default = "one")]
    pub revision: u32,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub doc: String,
    /// Identifier context of *this object* (`AEB`, `MUT`, …). Decides the middle
    /// segment of the document id, independently of the document it is shown
    /// in — a mutualised object keeps `MUT` wherever it is published.
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub section: String,
    #[serde(default)]
    pub attrs: BTreeMap<String, String>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(skip)]
    pub body: String,
    /// v0.1.0 — provenance tabulaire : vrai pour un objet issu de
    /// `tables/*.csv|*.toml` (jamais sérialisé — le fichier objet n'existe
    /// pas, l'édition passe par le fichier source).
    #[serde(skip)]
    pub table: bool,
}

fn one() -> u32 {
    1
}

impl WorkItem {
    pub fn new(id: impl Into<String>, kind: Kind, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            pid: String::new(),
            kind,
            title: title.into(),
            status: Status::Draft,
            revision: 1,
            owner: String::new(),
            doc: String::new(),
            context: String::new(),
            section: String::new(),
            attrs: BTreeMap::new(),
            links: Vec::new(),
            body: String::new(),
            table: false,
        }
    }

    /// Read an item from disk. Errors carry the file path.
    pub fn from_path(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("cannot read item {}", path.display()))?;
        let item = Self::parse(&text).with_context(|| format!("cannot parse item {}", path.display()))?;
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if stem != item.id {
                bail!(
                    "file name `{stem}.md` does not match item id `{}` (rename the file or fix the id)",
                    item.id
                );
            }
        }
        Ok(item)
    }

    /// Parse `---` front matter + Markdown body.
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let rest = text
            .strip_prefix("---")
            .context("item must start with a `---` front matter block")?;
        // Drop the remainder of the opening fence line.
        let rest = match rest.find('\n') {
            Some(pos) => &rest[pos + 1..],
            None => bail!("front matter is not terminated"),
        };

        let mut end: Option<(usize, usize)> = None; // (start of delimiter, start of body)
        let mut cursor = 0usize;
        for line in rest.split_inclusive('\n') {
            let probe = line.trim_end_matches(['\r', '\n']);
            if probe == "---" || probe == "..." {
                end = Some((cursor, cursor + line.len()));
                break;
            }
            cursor += line.len();
        }
        let (fm_end, body_start) = end.context("front matter is not terminated by `---`")?;

        let yaml = &rest[..fm_end];
        let body = rest[body_start..].trim_start_matches('\n').to_string();
        let mut item: WorkItem = crate::yaml::from_str(yaml).context("invalid front matter")?;
        item.body = body.trim_end().to_string();
        item.normalize();
        Ok(item)
    }

    /// Serialize back to the on-disk representation.
    pub fn to_text(&self) -> Result<String> {
        let mut yaml = crate::yaml::to_string(self).context("cannot serialize item")?;
        if let Some(stripped) = yaml.strip_prefix("---\n") {
            yaml = stripped.to_string();
        }
        let body = self.body.trim();
        if body.is_empty() {
            Ok(format!("---\n{}---\n", yaml))
        } else {
            Ok(format!("---\n{}---\n\n{}\n", yaml, body))
        }
    }

    pub(crate) fn normalize(&mut self) {
        self.id = self.id.trim().to_string();
        self.title = self.title.trim().to_string();
        self.links
            .sort_by(|a, b| (a.rel.as_str(), a.to.as_str()).cmp(&(b.rel.as_str(), b.to.as_str())));
        self.links.dedup();
    }

    pub fn targets(&self, rel: &str) -> Vec<&str> {
        self.links
            .iter()
            .filter(|l| l.rel == rel)
            .map(|l| l.to.as_str())
            .collect()
    }

    pub fn has_link(&self, rel: &str, to: &str) -> bool {
        self.links.iter().any(|l| l.rel == rel && l.to == to)
    }

    pub fn add_link(&mut self, rel: &str, to: &str) {
        if !self.has_link(rel, to) {
            self.links.push(Link {
                rel: rel.to_string(),
                to: to.to_string(),
            });
        }
    }

    pub fn remove_link(&mut self, rel: &str, to: &str) -> bool {
        let before = self.links.len();
        self.links.retain(|l| !(l.rel == rel && l.to == to));
        self.links.len() != before
    }

    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(|s| s.as_str())
    }

    /// Short label used in tables and CLI output.
    pub fn short_title(&self, width: usize) -> String {
        truncate(&self.title, width)
    }
}

pub fn truncate(s: &str, width: usize) -> String {
    if s.chars().count() <= width {
        return s.to_string();
    }
    let mut out: String = s.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "---\nid: REQ-0001\nkind: requirement\ntitle: Brake force distribution\nstatus: approved\nrevision: 2\nowner: chassis\nattrs:\n  priority: must\n  verification: test\nlinks:\n  - rel: verified_by\n    to: TC-0001\n---\n\nThe system shall distribute braking force.\n";

    #[test]
    fn parses_front_matter_and_body() {
        let item = WorkItem::parse(SAMPLE).unwrap();
        assert_eq!(item.id, "REQ-0001");
        assert_eq!(item.status, Status::Approved);
        assert_eq!(item.revision, 2);
        assert_eq!(item.attr("priority"), Some("must"));
        assert!(item.body.starts_with("The system shall"));
        assert_eq!(item.targets("verified_by"), vec!["TC-0001"]);
    }

    #[test]
    fn roundtrips_without_loss() {
        let item = WorkItem::parse(SAMPLE).unwrap();
        let again = WorkItem::parse(&item.to_text().unwrap()).unwrap();
        assert_eq!(item, again);
    }

    #[test]
    fn rejects_missing_front_matter() {
        assert!(WorkItem::parse("just text\n").is_err());
        assert!(WorkItem::parse("---\nid: X\n").is_err());
    }

    #[test]
    fn links_are_idempotent() {
        let mut item = WorkItem::new("REQ-1", Kind::Requirement(), "t");
        item.add_link("verified_by", "TC-1");
        item.add_link("verified_by", "TC-1");
        assert_eq!(item.links.len(), 1);
        assert!(item.remove_link("verified_by", "TC-1"));
        assert!(item.links.is_empty());
    }
}
