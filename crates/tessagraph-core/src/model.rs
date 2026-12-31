//! Work item model: the atom of an Tessagraph repository.
//!
//! An item is a Markdown file with a YAML front matter. The front matter is the
//! machine-readable part (identity, workflow state, traceability links), the
//! Markdown body is the human prose that ends up in the rendered document.

use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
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
    /// Content of the target when somebody last vouched for this link. Absent
    /// from a link written by hand, or by a version older than 0.2.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted: Option<Accepted>,
}

impl Link {
    pub fn new(rel: impl Into<String>, to: impl Into<String>) -> Self {
        Self {
            rel: rel.into(),
            to: to.into(),
            accepted: None,
        }
    }

    pub fn is(&self, rel: &str, to: &str) -> bool {
        self.rel == rel && self.to == to
    }
}

/// A revision of an item and the SHA-384 digest of its content, written
/// `r4@sha384-…` in base64. The digest decides; the revision is there for people, since an
/// edit made outside Tessagraph does not always raise it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accepted {
    pub revision: u32,
    pub digest: [u8; 48],
}

impl Accepted {
    pub fn of(target: &WorkItem) -> Self {
        Self {
            revision: target.revision,
            digest: target.content_digest(),
        }
    }
}

impl fmt::Display for Accepted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "r{}@sha384-{}", self.revision, BASE64.encode(self.digest))
    }
}

impl FromStr for Accepted {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let read = || {
            let (revision, digest) = text.trim().split_once('@')?;
            let revision = revision.strip_prefix('r')?.parse().ok()?;
            let digest = digest.strip_prefix("sha384-")?;
            let digest = BASE64.decode(digest).ok()?.try_into().ok()?;
            Some(Self { revision, digest })
        };
        read().with_context(|| format!("`{text}` is not an accepted revision (`r<number>@sha384-<digest>`)"))
    }
}

impl Serialize for Accepted {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Accepted {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        text.parse()
            .map_err(|e: anyhow::Error| serde::de::Error::custom(e.to_string()))
    }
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
    /// v0.1.0 — tabular provenance: true for an item coming from
    /// `tables/*.csv|*.toml` (never serialized — the item file does not
    /// exist, editing goes through the source file).
    #[serde(skip)]
    pub table: bool,
    /// File the item was loaded from. It may sit anywhere under `items/`, so
    /// a save must go back to it instead of guessing a path from the id.
    #[serde(skip)]
    pub file: Option<std::path::PathBuf>,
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
            file: None,
        }
    }

    /// Read an item from disk. Errors carry the file path.
    pub fn from_path(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("cannot read item {}", path.display()))?;
        let mut item = Self::parse(&text).with_context(|| format!("cannot parse item {}", path.display()))?;
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if stem != item.id {
                bail!(
                    "file name `{stem}.md` does not match item id `{}` (rename the file or fix the id)",
                    item.id
                );
            }
        }
        item.file = Some(path.to_path_buf());
        Ok(item)
    }

    /// Parse `---` front matter + Markdown body.
    pub fn parse(text: &str) -> Result<Self> {
        let (yaml, body) = Self::split(text)?;
        let mut item: WorkItem = crate::yaml::from_str(yaml).context("invalid front matter")?;
        item.body = body.to_string();
        item.normalize();
        Ok(item)
    }

    /// The front matter of an item file and its body.
    pub fn split(text: &str) -> Result<(&str, &str)> {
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

        Ok((
            &rest[..fm_end],
            rest[body_start..].trim_start_matches('\n').trim_end(),
        ))
    }

    /// Serialize back to the on-disk representation.
    pub fn to_text(&self) -> Result<String> {
        let mut yaml = crate::yaml::to_string(self).context("cannot serialize item")?;
        if let Some(stripped) = yaml.strip_prefix("---\n") {
            yaml = stripped.to_string();
        }
        let body = self.trimmed_body();
        if body.is_empty() {
            Ok(format!("---\n{}---\n", yaml))
        } else {
            Ok(format!("---\n{}---\n\n{}\n", yaml, body))
        }
    }

    /// Body without surrounding blank lines. The indentation of the first line
    /// stays: it can be a code block.
    pub(crate) fn trimmed_body(&self) -> &str {
        let body = self.body.trim_end();
        let blank: usize = body
            .split_inclusive('\n')
            .take_while(|line| line.trim().is_empty())
            .map(str::len)
            .sum();
        body.get(blank..).unwrap_or(body)
    }

    pub(crate) fn normalize(&mut self) {
        self.id = self.id.trim().to_string();
        self.title = self.title.trim().to_string();
        self.links
            .sort_by(|a, b| (a.rel.as_str(), a.to.as_str()).cmp(&(b.rel.as_str(), b.to.as_str())));
        let same = |a: &Link, b: &Link| a.is(&b.rel, &b.to);
        if self.links.is_sorted_by(|a, b| !same(a, b)) {
            return;
        }
        // A link written twice, by hand or by a merge, keeps what was accepted.
        // Two different records are no proof of anything: it is to be checked.
        self.links = self
            .links
            .chunk_by(same)
            .filter_map(|copies| {
                let mut records = copies.iter().filter_map(|l| l.accepted);
                let first = records.next();
                Some(Link {
                    accepted: first.filter(|first| records.all(|other| other == *first)),
                    ..copies.first()?.clone()
                })
            })
            .collect();
    }

    pub fn targets(&self, rel: &str) -> Vec<&str> {
        self.links
            .iter()
            .filter(|l| l.rel == rel)
            .map(|l| l.to.as_str())
            .collect()
    }

    pub fn has_link(&self, rel: &str, to: &str) -> bool {
        self.links.iter().any(|l| l.is(rel, to))
    }

    pub fn add_link(&mut self, rel: &str, to: &str) {
        if !self.has_link(rel, to) {
            self.links.push(Link::new(rel, to));
        }
    }

    /// Link to `target` as it is now, whose content is thereby accepted.
    pub fn link_to(&mut self, rel: &str, target: &WorkItem) {
        self.add_link(rel, &target.id);
        if let Some(link) = self.links.iter_mut().find(|l| l.is(rel, &target.id)) {
            link.accepted = Some(Accepted::of(target));
        }
    }

    /// Digest of what a link to this item relies on: its type, title, text and
    /// attributes. The status, the owner, the place in the document and the
    /// links are left out: they move without changing what the item says.
    pub fn content_digest(&self) -> [u8; 48] {
        use sha2::{Digest, Sha384};
        let mut hasher = Sha384::new();
        // A length before each field: two contents never give the same bytes.
        // Line endings are those of the system that checked the file out.
        let mut field = |text: &str| {
            let text = text.replace("\r\n", "\n");
            hasher.update((text.len() as u64).to_be_bytes());
            hasher.update(text.as_bytes());
        };
        field("tessagraph-content-1");
        field(self.kind.as_str());
        field(self.title.trim());
        field(self.trimmed_body());
        for (key, value) in self.attrs.iter().filter(|(key, _)| *key != "ord") {
            field(key);
            field(value.trim());
        }
        hasher.finalize().into()
    }

    pub fn remove_link(&mut self, rel: &str, to: &str) -> bool {
        let before = self.links.len();
        self.links.retain(|l| !l.is(rel, to));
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

    // -- added coverage: exotic Kind, exotic Status, tolerant parse, truncate --

    #[test]
    fn kind_nettoie_intern_et_humainse() {
        assert_eq!(Kind::new("  Requirement ").as_str(), "requirement");
        assert_eq!(Kind::new("safety_goal").as_str(), "safety_goal");
        // observed behavior: "!" disappears, the accented letter is not transliterated
        assert_eq!(Kind::new(" Hø!! ").as_str(), "h");
        assert_eq!(Kind::new("__x__").as_str(), "x");
        // humanized label for a custom kind
        assert_eq!(Kind::new("safety_goal").label(), "Safety goal");
        assert_eq!(Kind::new("acronym").label(), "Acronym");
        assert!(Kind::new("safety_goal").label() != "");
        assert!(Kind::requirement().is_builtin());
        assert!(!Kind::new("safety_goal").is_builtin());
        assert_eq!(Kind::all().len(), 7);
        // identical cleanup → same interning
        assert_eq!(Kind::new("req-x"), Kind::new("REQ_X"));
        assert!(Kind::requirement() == "requirement");
    }

    #[test]
    fn kind_from_str_reconnait_les_alias() {
        use std::str::FromStr;
        assert_eq!(Kind::from_str("req").unwrap(), Kind::requirement());
        assert_eq!(Kind::from_str("TC").unwrap(), Kind::testcase());
        assert_eq!(Kind::from_str("test").unwrap(), Kind::testcase());
        assert_eq!(Kind::from_str("architecture").unwrap(), Kind::arch());
        assert_eq!(Kind::from_str("bug").unwrap(), Kind::defect());
        assert_eq!(Kind::from_str("cr").unwrap(), Kind::change());
        assert_eq!(Kind::from_str("procedure").unwrap(), Kind::sop());
        assert_eq!(Kind::from_str("  risk  ").unwrap(), Kind::risk());
        assert!(Kind::from_str("").is_err());
        assert_eq!("requirement".parse::<Kind>().unwrap(), Kind::requirement());
    }

    #[test]
    fn status_parsing_exotique_et_predicats() {
        use std::str::FromStr;
        assert_eq!(Status::from_str("NEW").unwrap(), Status::Draft);
        assert_eq!(Status::from_str("in-review-pending").unwrap(), Status::InReview);
        assert_eq!(Status::from_str("review").unwrap(), Status::InReview);
        assert_eq!(Status::from_str("released").unwrap(), Status::Approved);
        assert_eq!(Status::from_str(" done ").unwrap(), Status::Implemented);
        assert_eq!(Status::from_str("passed").unwrap(), Status::Verified);
        assert_eq!(Status::from_str("dropped").unwrap(), Status::Obsolete);
        assert!(Status::from_str("brouillon").is_err());
        assert_eq!("in_review".parse::<Status>().unwrap(), Status::InReview);
        // predicates and helpers
        assert!(Status::Draft.is_active());
        assert!(!Status::Obsolete.is_active());
        assert!(!Status::Draft.is_frozen());
        assert!(Status::Approved.is_frozen());
        assert!(Status::Verified.is_frozen());
        assert_eq!(Status::all().len(), 6);
        assert_eq!(Status::default(), Status::Draft);
        // snake_case serialization
        assert_eq!(serde_json::to_string(&Status::InReview).unwrap(), "\"in_review\"");
    }

    #[test]
    fn parse_tolere_le_bom_le_terminateur_points_et_crlf() {
        let texte = "\u{feff}---\nid: REQ-0001\nkind: requirement\ntitle: T\n...\r\n\r\nCorps.\r\n";
        let item = WorkItem::parse(texte).unwrap();
        assert_eq!(item.id, "REQ-0001");
        // observed behavior: only the terminator's newline is consumed,
        // the rest of the leading blank is part of the body
        assert_eq!(item.body, "\r\nCorps.");
        // tabular pid and provenance: default values when absent
        assert!(item.pid.is_empty());
        assert!(!item.table);
    }

    #[test]
    fn from_path_refuse_le_decroisage_fichier_identifiant() {
        let dir = std::env::temp_dir().join(format!("tsg-model-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let chemin = dir.join("PASBON.md");
        std::fs::write(&chemin, SAMPLE).unwrap(); // SAMPLE porte l'id REQ-0001
        assert!(WorkItem::from_path(&chemin).is_err());
        // valid file: full read
        let bon = dir.join("REQ-0001.md");
        std::fs::write(&bon, SAMPLE).unwrap();
        let item = WorkItem::from_path(&bon).unwrap();
        assert_eq!(item.id, "REQ-0001");
    }

    #[test]
    fn truncate_coupe_avec_ellipse() {
        assert_eq!(truncate("abc", 5), "abc");
        assert_eq!(truncate("abcdef", 5), "abcd…");
        assert_eq!(truncate("abcdef", 0), "…");
        assert_eq!(truncate("abcdef", 1), "…");
        let it = WorkItem::new("REQ-1", Kind::Requirement(), "a long title");
        assert_eq!(it.short_title(4), "a l…");
        assert_eq!(it.attr("inconnu"), None);
        assert!(it.targets("verified_by").is_empty());
    }

    /// Two branches can each write the same link.
    #[test]
    fn a_link_written_twice_keeps_what_was_accepted() {
        let record = |revision: u32| {
            Some(Accepted {
                revision,
                digest: [revision as u8; 48],
            })
        };
        let merged = |records: &[Option<Accepted>]| {
            let mut item = WorkItem::new("REQ-1", Kind::Requirement(), "t");
            item.links = records
                .iter()
                .map(|r| Link {
                    accepted: *r,
                    ..Link::new("verified_by", "TC-1")
                })
                .collect();
            item.normalize();
            assert_eq!(item.links.len(), 1);
            item.links[0].accepted
        };
        assert_eq!(merged(&[None, record(1)]), record(1));
        assert_eq!(merged(&[record(1), None, record(1)]), record(1));
        assert_eq!(merged(&[record(1), record(2)]), None);
        assert_eq!(merged(&[record(1), record(2), record(1)]), None);
        assert_eq!(merged(&[None, None]), None);
    }

    #[test]
    fn links_triees_et_dedoublonnees_a_la_normalisation() {
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "t");
        it.add_link("verified_by", "TC-2");
        it.add_link("satisfies", "ARC-1");
        it.add_link("verified_by", "TC-1");
        it.add_link("verified_by", "TC-2"); // duplicate ignored
        it.normalize();
        assert_eq!(it.links.len(), 3);
        assert_eq!(it.links[0].rel, "satisfies");
        assert_eq!(it.links[1].to, "TC-1");
        assert_eq!(it.links[2].to, "TC-2");
        // removing a missing link: false
        assert!(!it.remove_link("verified_by", "TC-9"));
    }

    #[test]
    fn to_text_sans_corps_n_ajoute_pas_de_ligne_vide() {
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "t");
        it.body = "  ".into();
        let texte = it.to_text().unwrap();
        assert!(texte.ends_with("---\n"), "{texte}");
        assert!(!texte.contains("\n\n"));
        let item2 = WorkItem::parse(&texte).unwrap();
        assert_eq!(item2.title, "t");
    }
}
