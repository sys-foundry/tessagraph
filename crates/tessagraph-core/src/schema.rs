//! Metamodel: object types, their attributes, and the link vocabulary.
//!
//! Everything Polarion lets an administrator configure lives here, in one
//! versioned YAML file (`.tessagraph/schema.yaml`): which object types exist,
//! which attributes each carries, which of those attributes is a *reference*
//! to instances of another type (the "custom enumeration factory" pattern),
//! and which link types may connect which types.
//!
//! Defaults are derived from the legacy `config.yaml` so an existing repository
//! keeps working byte for byte; the file only appears once someone customises.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::model::{Kind, WorkItem};

pub const SCHEMA_FILE: &str = "schema.yaml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttrType {
    Text,
    LongText,
    Number,
    Bool,
    Date,
    /// Closed list of allowed values.
    Enum,
    /// Open list: the allowed values are *instances* of another object type
    /// (`target`). This is Polarion's custom enumeration factory.
    Ref,
}

impl AttrType {
    pub fn as_str(&self) -> &'static str {
        match self {
            AttrType::Text => "text",
            AttrType::LongText => "long_text",
            AttrType::Number => "number",
            AttrType::Bool => "bool",
            AttrType::Date => "date",
            AttrType::Enum => "enum",
            AttrType::Ref => "ref",
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            AttrType::Text => "Text",
            AttrType::LongText => "Long text",
            AttrType::Number => "Number",
            AttrType::Bool => "Yes / no",
            AttrType::Date => "Date",
            AttrType::Enum => "Closed list",
            AttrType::Ref => "Reference to an item",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttrDef {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: AttrType,
    /// Allowed values when `kind == Enum`.
    #[serde(default)]
    pub options: Vec<String>,
    /// Target object type when `kind == Ref`.
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub default: String,
    #[serde(default)]
    pub help: String,
    /// Show this attribute as a column in the table view by default.
    #[serde(default)]
    pub column: bool,
}

impl AttrDef {
    pub fn text(id: &str, label: &str) -> Self {
        AttrDef {
            id: id.into(),
            label: label.into(),
            kind: AttrType::Text,
            options: Vec::new(),
            target: String::new(),
            required: false,
            default: String::new(),
            help: String::new(),
            column: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectType {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub plural: String,
    pub prefix: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub attrs: Vec<AttrDef>,
    /// Typst snippet that renders this type's card, relative to `templates/`
    /// (e.g. `cards/requirement.typ`). Empty = the built-in card.
    #[serde(default)]
    pub card: String,
}

impl ObjectType {
    pub fn attr(&self, id: &str) -> Option<&AttrDef> {
        self.attrs.iter().find(|a| a.id == id)
    }
    pub fn kind(&self) -> Kind {
        Kind::new(self.id.as_str())
    }
    pub fn plural_or(&self) -> String {
        if self.plural.is_empty() {
            format!("{}s", self.label)
        } else {
            self.plural.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkType {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub inverse: String,
    /// Source object types; empty = any.
    #[serde(default)]
    pub from: Vec<String>,
    /// Target object types; empty = any.
    #[serde(default)]
    pub to: Vec<String>,
    /// `one` | `many` — how many links of this type a single source may carry.
    #[serde(default = "many")]
    pub cardinality: String,
    #[serde(default)]
    pub help: String,
    /// A source of these types must carry at least one link of this relation.
    #[serde(default)]
    pub required_from: Vec<String>,
}

fn many() -> String {
    "many".into()
}

impl LinkType {
    pub fn allows(&self, from: &Kind, to: &Kind) -> bool {
        let f = self.from.is_empty() || self.from.iter().any(|t| t == from.as_str());
        let t2 = self.to.is_empty() || self.to.iter().any(|t| t == to.as_str());
        f && t2
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Branding {
    #[serde(default)]
    pub header_left: String,
    #[serde(default)]
    pub header_center: String,
    #[serde(default)]
    pub header_right: String,
    #[serde(default)]
    pub footer_left: String,
    #[serde(default)]
    pub footer_center: String,
    #[serde(default)]
    pub footer_right: String,
    /// A4 | A5 | Letter | A3
    #[serde(default = "a4")]
    pub paper: String,
    /// Optional logo path relative to the repository root.
    #[serde(default)]
    pub logo: String,
    #[serde(default = "accent_default")]
    pub accent: String,
    #[serde(default)]
    pub draft_banner: String,
}

fn a4() -> String {
    "a4".into()
}
fn accent_default() -> String {
    "#0e4d5c".into()
}

impl Default for Branding {
    fn default() -> Self {
        Branding {
            header_left: "{key} · {doc}".into(),
            header_center: String::new(),
            header_right: "{title}".into(),
            footer_left: "{key} — Tessagraph controlled export".into(),
            footer_center: String::new(),
            footer_right: "p. {page} / {pages}".into(),
            paper: a4(),
            logo: String::new(),
            accent: accent_default(),
            draft_banner: "DRAFT".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Schema {
    #[serde(default = "one_u32")]
    pub version: u32,
    /// True when the metamodel came from `schema.yaml` rather than defaults.
    #[serde(skip)]
    pub customised: bool,
    /// Relations nobody declared, taken over from the files at load time.
    #[serde(skip)]
    pub adopted: BTreeSet<String>,
    #[serde(default)]
    pub types: Vec<ObjectType>,
    #[serde(default)]
    pub links: Vec<LinkType>,
    #[serde(default)]
    pub branding: Branding,
}

fn one_u32() -> u32 {
    1
}

impl Default for Schema {
    fn default() -> Self {
        Schema {
            version: 1,
            customised: false,
            adopted: BTreeSet::new(),
            types: Vec::new(),
            links: Vec::new(),
            branding: Branding::default(),
        }
    }
}

impl Schema {
    pub fn path(root: &Path) -> PathBuf {
        crate::store::config_dir(root).join(SCHEMA_FILE)
    }

    /// Load `.tessagraph/schema.yaml`, or derive the default from `config.yaml`.
    pub fn load(root: &Path, config: &Config) -> Result<Schema> {
        let p = Self::path(root);
        if p.is_file() {
            let text = std::fs::read_to_string(&p).with_context(|| format!("cannot read {}", p.display()))?;
            let mut schema: Schema =
                crate::yaml::from_str(&text).with_context(|| format!("invalid metamodel {}", p.display()))?;
            schema.customised = true;
            schema.verify()?;
            return Ok(schema);
        }
        Ok(Self::from_config(config))
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf> {
        self.verify()?;
        let p = Self::path(root);
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let header = "# Tessagraph metamodel — object types, attributes, link vocabulary, export branding.\n\
                      # Versioned with the requirements: a change here is a process change.\n\
                      # `type: ref` + `target:` makes an attribute whose values are instances of\n\
                      # another object type (Polarion 'custom enumeration factory').\n\n";
        std::fs::write(&p, format!("{header}{}", crate::yaml::to_string(self)?))?;
        Ok(p)
    }

    pub fn object(&self, kind: &Kind) -> Option<&ObjectType> {
        self.types.iter().find(|t| t.id == kind.as_str())
    }
    pub fn object_id(&self, id: &str) -> Option<&ObjectType> {
        self.types.iter().find(|t| t.id == id)
    }
    pub fn link(&self, id: &str) -> Option<&LinkType> {
        self.links.iter().find(|l| l.id == id)
    }
    pub fn kinds(&self) -> Vec<Kind> {
        self.types.iter().map(|t| t.kind()).collect()
    }

    /// Name of the attribute on `target` that will label a referenced instance.
    pub fn display_attr(&self, target: &str) -> &'static str {
        let _ = target;
        "title"
    }

    /// Structural checks — the metamodel must be internally consistent before
    /// any item is validated against it.
    pub fn verify(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        for t in &self.types {
            if t.id.trim().is_empty() {
                bail!("a type has an empty id");
            }
            if t.kind().as_str() != t.id {
                bail!(
                    "type id `{}` must be written `{}` (lower case, `_` between words)",
                    t.id,
                    t.kind()
                );
            }
            if !seen.insert(t.id.clone()) {
                bail!("duplicate type `{}`", t.id);
            }
            if t.prefix.trim().is_empty() {
                bail!("type `{}` has no id prefix", t.id);
            }
            let mut attrs = BTreeSet::new();
            for a in &t.attrs {
                if a.id.trim().is_empty() {
                    bail!("type `{}` has an attribute with an empty id", t.id);
                }
                if !attrs.insert(a.id.clone()) {
                    bail!("type `{}` declares `{}` twice", t.id, a.id);
                }
                if a.kind == AttrType::Enum && a.options.is_empty() {
                    bail!("attribute `{}.{}` is a closed list with no options", t.id, a.id);
                }
                if a.kind == AttrType::Ref && !self.types.iter().any(|x| x.id == a.target) {
                    bail!(
                        "attribute `{}.{}` references unknown type `{}`",
                        t.id,
                        a.id,
                        a.target
                    );
                }
                if a.kind != AttrType::Enum && !a.options.is_empty() {
                    bail!("attribute `{}.{}` has options but is not an enum", t.id, a.id);
                }
                if a.kind != AttrType::Ref && !a.target.is_empty() {
                    bail!(
                        "attribute `{}.{}` has a target but is not a reference",
                        t.id,
                        a.id
                    );
                }
            }
        }
        let mut links = BTreeSet::new();
        for l in &self.links {
            if !links.insert(l.id.clone()) {
                bail!("duplicate link type `{}`", l.id);
            }
            for end in l.from.iter().chain(l.to.iter()) {
                if !self.types.iter().any(|t| &t.id == end) {
                    bail!("link `{}` mentions unknown type `{}`", l.id, end);
                }
            }
        }
        Ok(())
    }

    /// Legacy `config.yaml` → default metamodel (built-ins + declared links).
    pub fn from_config(cfg: &Config) -> Schema {
        let base = [
            ("requirement", "Requirement", "Requirements"),
            ("arch", "Architecture", "Architectures"),
            ("testcase", "Test case", "Test cases"),
            ("risk", "Risk", "Risks"),
            ("defect", "Defect", "Defects"),
            ("change", "Change request", "Change requests"),
            ("sop", "Procedure", "Procedures"),
            ("acronym", "Acronym", "Acronyms"),
            ("testrun", "Test run", "Test runs"),
        ];
        let mut types = Vec::new();
        for (id, label, plural) in base {
            let kind = Kind::new(id);
            let mut attrs: Vec<AttrDef> = Vec::new();
            for key in cfg.required_attrs.get(id).cloned().unwrap_or_default() {
                attrs.push(AttrDef {
                    required: true,
                    ..AttrDef::text(&key, &humanise(&key))
                });
            }
            let extras: &[(&str, &str, AttrType)] = match id {
                "requirement" => &[
                    ("priority", "Priority", AttrType::Enum),
                    ("verification", "Verification", AttrType::Enum),
                    ("asil", "ASIL", AttrType::Enum),
                ],
                "testcase" => &[("method", "Method", AttrType::Enum)],
                "risk" => &[("severity", "Severity", AttrType::Enum)],
                "acronym" => &[
                    ("short", "Acronym", AttrType::Text),
                    ("long", "Expanded form", AttrType::Text),
                ],
                "testrun" => &[
                    ("verdict", "Verdict", AttrType::Enum),
                    ("executed_at", "Executed at", AttrType::Text),
                    ("executor", "Executor", AttrType::Text),
                    ("build", "Build", AttrType::Text),
                    ("results", "Results", AttrType::LongText),
                ],
                _ => &[],
            };
            for (key, label, kind_t) in extras {
                if attrs.iter().any(|a| a.id == *key) {
                    continue;
                }
                let opts = match *key {
                    "priority" => vec!["must".to_string(), "should".into(), "may".into()],
                    "verification" => vec![
                        "test".to_string(),
                        "analysis".into(),
                        "inspection".into(),
                        "demonstration".into(),
                    ],
                    "asil" => ["A", "B", "C", "D", "QM"].iter().map(|s| s.to_string()).collect(),
                    "method" => vec![
                        "unit".to_string(),
                        "integration".into(),
                        "hil".into(),
                        "bench".into(),
                    ],
                    "verdict" => ["passed", "failed", "blocked", "skipped"]
                        .iter()
                        .map(|s| s.to_string())
                        .collect(),
                    "severity" => ["low", "medium", "high", "critical"]
                        .iter()
                        .map(|s| s.to_string())
                        .collect(),
                    _ => Vec::new(),
                };
                attrs.push(AttrDef {
                    options: opts,
                    column: true,
                    ..AttrDef::text(key, label).with_kind(*kind_t)
                });
            }
            types.push(ObjectType {
                id: id.into(),
                label: label.into(),
                plural: plural.into(),
                prefix: cfg.prefix(kind),
                color: String::new(),
                icon: String::new(),
                attrs,
                card: String::new(),
            });
        }
        let links = cfg
            .links
            .iter()
            .map(|(id, rule)| LinkType {
                required_from: Vec::new(),
                id: id.clone(),
                label: humanise(id),
                inverse: String::new(),
                from: vec![rule.from.as_str().to_string()],
                to: vec![rule.to.as_str().to_string()],
                cardinality: many(),
                help: String::new(),
            })
            .collect();
        Schema {
            version: 1,
            customised: false,
            adopted: BTreeSet::new(),
            types,
            links,
            branding: Branding::default(),
        }
    }

    /// Types that declare their own Typst card, as `(kind, path)`.
    pub fn cards(&self) -> Vec<(String, String)> {
        self.types
            .iter()
            .filter(|t| !t.card.trim().is_empty())
            .map(|t| (t.id.clone(), t.card.trim().to_string()))
            .collect()
    }

    /// A repository that predates the metamodel still carries attributes and
    /// link relations nobody declared. Rather than reject them, the derived
    /// schema adopts them as plain text attributes / free link types — so the
    /// first `check` after upgrading stays green, and the editor lets you
    /// promote or delete them deliberately.
    pub fn adopt_observed<'a>(&mut self, items: impl Iterator<Item = &'a WorkItem>) {
        let mut links_seen: BTreeSet<String> = BTreeSet::new();
        for item in items {
            if let Some(ty) = self.types.iter_mut().find(|t| t.id == item.kind.as_str()) {
                for key in item.attrs.keys() {
                    if ty.attr(key).is_none() {
                        ty.attrs.push(AttrDef {
                            column: true,
                            ..AttrDef::text(key, &humanise(key))
                        });
                    }
                }
            }
            for l in &item.links {
                links_seen.insert(l.rel.clone());
            }
        }
        for id in links_seen {
            if self.link(&id).is_none() {
                self.adopted.insert(id.clone());
                self.links.push(LinkType {
                    required_from: Vec::new(),
                    label: humanise(&id),
                    inverse: String::new(),
                    // Free on both ends: several kinds may already use it.
                    from: Vec::new(),
                    to: Vec::new(),
                    cardinality: many(),
                    help: String::new(),
                    id,
                });
            }
        }
    }

    /// Allowed values of a `ref` attribute: the ids of the target type.
    pub fn ref_values<'a>(
        &self,
        items: impl Iterator<Item = &'a WorkItem>,
        target: &str,
    ) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = items
            .filter(|i| i.kind.as_str() == target)
            .map(|i| (i.id.clone(), i.title.clone()))
            .collect();
        out.sort();
        out
    }
}

impl AttrDef {
    pub fn with_kind(mut self, kind: AttrType) -> Self {
        self.kind = kind;
        self
    }
}

fn humanise(id: &str) -> String {
    let spaced = id.replace('_', " ");
    let mut c = spaced.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// A real calendar date written `YYYY-MM-DD`.
pub fn is_iso_date(v: &str) -> bool {
    let shape = v.len() == 10
        && v.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    let mut parts = v.split('-').map(|p| p.parse::<u32>().unwrap_or(0));
    let (Some(year), Some(month), Some(day)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    shape && (1..=days).contains(&day)
}

/// A metamodel violation found on one item.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaIssue {
    pub code: &'static str,
    pub item: String,
    pub message: String,
}

/// Validate one item against the metamodel: known type, known attributes,
/// scalar shape, enum membership, required values, and — for `ref` attributes —
/// that the value names an existing instance of the declared target type, plus
/// link types that exist and connect the declared types.
pub fn check_item(
    schema: &Schema,
    item: &WorkItem,
    resolve: impl Fn(&str) -> Option<Kind>,
) -> Vec<SchemaIssue> {
    let mut out = Vec::new();
    let mut push = |code: &'static str, msg: String| {
        out.push(SchemaIssue {
            code,
            item: item.id.clone(),
            message: msg,
        });
    };

    let ty = match schema.object(&item.kind) {
        Some(t) => t,
        None => {
            push(
                "E-S001",
                format!(
                    "unknown object type `{}` — declare it in .tessagraph/schema.yaml",
                    item.kind
                ),
            );
            return out;
        }
    };

    for (key, value) in &item.attrs {
        let def = match ty.attr(key) {
            Some(d) => d,
            None => {
                push(
                    "E-S002",
                    format!("attribute `{key}` is not declared on type `{}`", ty.id),
                );
                continue;
            }
        };
        let v = value.trim();
        if v.is_empty() {
            continue;
        }
        match def.kind {
            AttrType::Number => {
                if v.parse::<f64>().is_err() {
                    push("E-S005", format!("attribute `{key}` expects a number, got `{v}`"));
                }
            }
            AttrType::Bool => {
                if !matches!(
                    v.to_ascii_lowercase().as_str(),
                    "true" | "false" | "oui" | "non" | "yes" | "no"
                ) {
                    push(
                        "E-S005",
                        format!("attribute `{key}` expects true/false, got `{v}`"),
                    );
                }
            }
            AttrType::Date => {
                if !is_iso_date(v) {
                    push(
                        "E-S005",
                        format!("attribute `{key}` expects a date YYYY-MM-DD, got `{v}`"),
                    );
                }
            }
            AttrType::Enum => {
                if !def.options.iter().any(|o| o == v) {
                    push(
                        "E-S003",
                        format!(
                            "`{v}` is not a value of `{key}` (allowed: {})",
                            def.options.join(", ")
                        ),
                    );
                }
            }
            AttrType::Ref => match resolve(v) {
                None => push("E-S004", format!("`{key}` points to `{v}`, which does not exist")),
                Some(k) if k.as_str() != def.target => push(
                    "E-S004",
                    format!(
                        "`{key}` must reference a `{}`, but `{v}` is a `{}`",
                        def.target, k
                    ),
                ),
                _ => {}
            },
            _ => {}
        }
    }

    for def in &ty.attrs {
        if def.required {
            let missing = item
                .attrs
                .get(&def.id)
                .map(|v| v.trim().is_empty())
                .unwrap_or(true);
            if missing {
                push("E-S006", format!("`{}` is required on a {}", def.id, ty.label));
            }
        }
    }

    for l in &item.links {
        match schema.link(&l.rel) {
            None => push("E-S007", format!("unknown link type `{}`", l.rel)),
            Some(lt) => {
                if !lt.from.is_empty() && !lt.from.iter().any(|t| t == item.kind.as_str()) {
                    push("E-S008", format!("`{}` cannot start from a {}", lt.id, item.kind));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    // cosmetic lints accepted in tests
    #![allow(clippy::field_reassign_with_default, clippy::useless_vec)]
    use super::*;

    /// Rich yet coherent metamodel: two kinds, five attributes covering
    /// all `AttrType`s, one link type oriented arch → requirement.
    fn schema_riche() -> Schema {
        let mut s = Schema::default();
        let mut prio = AttrDef::text("priority", "Priority").with_kind(AttrType::Enum);
        prio.options = vec!["must".into(), "should".into()];
        prio.required = true;
        prio.column = true;
        let mass = AttrDef::text("mass", "Masse").with_kind(AttrType::Number);
        let ok = AttrDef::text("ok", "OK").with_kind(AttrType::Bool);
        let due = AttrDef::text("due", "Due date").with_kind(AttrType::Date);
        let parent = AttrDef::text("parent", "Parent").with_kind(AttrType::Ref);
        let mut parent = parent;
        parent.target = "arch".into();
        s.types.push(ObjectType {
            id: "requirement".into(),
            label: "Requirement".into(),
            plural: String::new(),
            prefix: "REQ".into(),
            color: String::new(),
            icon: String::new(),
            attrs: vec![prio, mass, ok, due, parent],
            card: String::new(),
        });
        s.types.push(ObjectType {
            id: "arch".into(),
            label: "Architecture".into(),
            plural: String::new(),
            prefix: "ARC".into(),
            color: String::new(),
            icon: String::new(),
            attrs: Vec::new(),
            card: String::new(),
        });
        s.links.push(LinkType {
            id: "satisfies".into(),
            label: "Satisfait".into(),
            inverse: String::new(),
            from: vec!["arch".into()],
            to: vec!["requirement".into()],
            cardinality: "many".into(),
            help: String::new(),
            required_from: Vec::new(),
        });
        s
    }

    #[test]
    fn dates_are_checked_against_the_calendar() {
        for good in ["2026-01-31", "2024-02-29"] {
            assert!(is_iso_date(good), "{good}");
        }
        for bad in [
            "abcd-ef-gh",
            "2026-99-99",
            "2026-02-29",
            "2026-1-31",
            "2026-04-31",
        ] {
            assert!(!is_iso_date(bad), "{bad}");
        }
    }

    #[test]
    fn a_type_id_must_match_its_kind() {
        let mut s = schema_riche();
        s.types[1].id = "safety-goal".into();
        s.links.clear();
        s.types[0].attrs.clear();
        assert!(s.verify().is_err());
        s.types[1].id = "safety_goal".into();
        assert!(s.verify().is_ok());
    }

    #[test]
    fn an_adopted_relation_accepts_every_source_kind() {
        let mut s = Schema::from_config(&crate::config::default_config("Test", "TST"));
        let mut a = WorkItem::new("ARC-1", Kind::Arch(), "a");
        a.add_link("traces_to", "REQ-1");
        let mut r = WorkItem::new("REQ-2", Kind::Requirement(), "r");
        r.add_link("traces_to", "REQ-1");
        s.adopt_observed([&a, &r].into_iter());
        for item in [&a, &r] {
            let issues = check_item(&s, item, |_| Some(Kind::Requirement()));
            assert!(!issues.iter().any(|i| i.code == "E-S008"), "{issues:?}");
        }
    }

    #[test]
    fn test_runs_and_acronyms_are_declared_by_default() {
        let s = Schema::from_config(&crate::config::default_config("Test", "TST"));
        let mut run = WorkItem::new("TR-0001", Kind::new("testrun"), "run");
        run.attrs.insert("verdict".into(), "passed".into());
        run.add_link("executes", "TC-0001");
        assert!(check_item(&s, &run, |_| Some(Kind::Testcase())).is_empty());
        let acr = WorkItem::new("ABR-0001", Kind::new("acronym"), "ABS");
        assert!(check_item(&s, &acr, |_| None).is_empty());
    }

    #[test]
    fn types_d_attribut_et_libelles() {
        assert_eq!(AttrType::Text.as_str(), "text");
        assert_eq!(AttrType::LongText.as_str(), "long_text");
        assert_eq!(AttrType::Number.as_str(), "number");
        assert_eq!(AttrType::Bool.as_str(), "bool");
        assert_eq!(AttrType::Date.as_str(), "date");
        assert_eq!(AttrType::Enum.as_str(), "enum");
        assert_eq!(AttrType::Ref.as_str(), "ref");
        assert_eq!(AttrType::Ref.label(), "Reference to an item");
        assert_eq!(AttrType::Bool.label(), "Yes / no");
    }

    #[test]
    fn object_type_recherche_pluriel_et_branding() {
        let s = schema_riche();
        let req = s.object(&Kind::Requirement()).unwrap();
        // pluriel vide → label + "s"
        assert_eq!(req.plural_or(), "Requirements");
        assert!(req.attr("mass").is_some());
        assert!(req.attr("inconnu").is_none());
        assert_eq!(req.kind(), Kind::Requirement());
        assert!(s.object_id("arch").is_some());
        assert!(s.link("satisfies").is_some());
        assert!(s.kinds().contains(&Kind::Arch()));
        assert_eq!(s.display_attr("arch"), "title");
        assert!(s.cards().is_empty());
        assert_eq!(s.branding.paper, "a4");
        assert_eq!(s.branding.accent, "#0e4d5c");
        assert_eq!(s.branding.draft_banner, "DRAFT");
    }

    #[test]
    fn link_type_alloue_les_bons_couples() {
        let lt = schema_riche().link("satisfies").unwrap().clone();
        assert!(lt.allows(&Kind::Arch(), &Kind::Requirement()));
        assert!(!lt.allows(&Kind::Requirement(), &Kind::Requirement()));
        // empty ends = anything allowed
        let mut libre = lt.clone();
        libre.from = Vec::new();
        libre.to = Vec::new();
        assert!(libre.allows(&Kind::Risk(), &Kind::Sop()));
    }

    #[test]
    fn verify_refuse_les_metamodeles_incoherents() {
        // doublon de type
        let mut s = schema_riche();
        s.types.push(s.types[0].clone());
        assert!(s.verify().is_err());
        // identifiant de type vide
        let mut s = schema_riche();
        s.types[0].id = "  ".into();
        assert!(s.verify().is_err());
        // empty prefix
        let mut s = schema_riche();
        s.types[0].prefix = "  ".into();
        assert!(s.verify().is_err());
        // identifiant d'attribut vide
        let mut s = schema_riche();
        s.types[0].attrs[0].id = "  ".into();
        assert!(s.verify().is_err());
        // attribute declared twice
        let mut s = schema_riche();
        let dup = s.types[0].attrs[0].clone();
        s.types[0].attrs.push(dup);
        assert!(s.verify().is_err());
        // enum without options
        let mut s = schema_riche();
        s.types[0].attrs[0].options = Vec::new();
        assert!(s.verify().is_err());
        // ref vers un type inconnu
        let mut s = schema_riche();
        s.types[0].attrs[4].target = "ghost".into();
        assert!(s.verify().is_err());
        // options sur un non-enum
        let mut s = schema_riche();
        s.types[0].attrs[1].options = vec!["x".into()];
        assert!(s.verify().is_err());
        // cible sur un non-ref
        let mut s = schema_riche();
        s.types[0].attrs[1].target = "arch".into();
        assert!(s.verify().is_err());
        // type de lien en double
        let mut s = schema_riche();
        let l = s.links[0].clone();
        s.links.push(l);
        assert!(s.verify().is_err());
        // type de lien mentionnant un type inconnu
        let mut s = schema_riche();
        s.links[0].to = vec!["ghost".into()];
        assert!(s.verify().is_err());
        // and the rich model itself passes
        assert!(schema_riche().verify().is_ok());
    }

    #[test]
    fn check_item_signale_les_violations() {
        let s = schema_riche();
        let resolve = |id: &str| match id {
            "ARC-1" => Some(Kind::Arch()),
            "REQ-1" => Some(Kind::Requirement()),
            _ => None,
        };
        // type inconnu
        let it = WorkItem::new("RSK-1", Kind::new("hazard"), "x");
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S001"));
        // undeclared attribute
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("inconnu".into(), "v".into());
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S002"));
        // nombre invalide
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("mass".into(), "lourd".into());
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S005"));
        // invalid boolean
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("ok".into(), "maybe".into());
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S005"));
        // date in the wrong format
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("due".into(), "12/05/2026".into());
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S005"));
        // date in the right format: no shape complaint
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("due".into(), "2026-12-31".into());
        assert!(!check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S005"));
        // enum hors liste
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("priority".into(), "wish".into());
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S003"));
        // ref to a missing target
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("parent".into(), "ARC-99".into());
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S004"));
        // ref to the wrong item kind
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("parent".into(), "REQ-1".into());
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S004"));
        // ref correct : pas d'E-S004
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("parent".into(), "ARC-1".into());
        assert!(!check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S004"));
        // attribut requis manquant ou vide
        let it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S006"));
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("priority".into(), "   ".into());
        let issues = check_item(&s, &it, resolve);
        assert!(issues.iter().any(|i| i.code == "E-S006"));
        assert!(!issues.iter().any(|i| i.code == "E-S003"));
        // type de lien inconnu
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.add_link("mystere", "ARC-1");
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S007"));
        // link carried by the wrong source kind
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.add_link("satisfies", "REQ-1");
        assert!(check_item(&s, &it, resolve).iter().any(|i| i.code == "E-S008"));
    }

    #[test]
    fn from_config_derive_le_metamodel_et_adopte_l_observed() {
        let s = Schema::from_config(&crate::config::default_config("Test", "TST"));
        assert_eq!(s.types.len(), 9);
        assert!(!s.customised);
        let req = s.object(&Kind::Requirement()).unwrap();
        let prio = req.attr("priority").unwrap();
        assert!(prio.required);
        assert!(s.links.len() >= 10);
        assert!(s.verify().is_ok());
        // adoption completes the metamodel without rejecting the existing
        let mut s = s;
        let mut it = WorkItem::new("REQ-9", Kind::Requirement(), "x");
        it.attrs.insert("couleur".into(), "rouge".into());
        it.add_link("traces_to", "REQ-1");
        s.adopt_observed(std::iter::once(&it));
        assert!(s.object(&Kind::Requirement()).unwrap().attr("couleur").is_some());
        assert!(s.link("traces_to").is_some());
    }

    #[test]
    fn ref_values_liste_les_instances_de_la_cible() {
        let a = WorkItem::new("ARC-2", Kind::Arch(), "b");
        let b = WorkItem::new("ARC-1", Kind::Arch(), "a");
        let c = WorkItem::new("REQ-1", Kind::Requirement(), "r");
        let items = vec![a, b, c];
        let s = Schema::default();
        assert_eq!(
            s.ref_values(items.iter(), "arch"),
            vec![
                ("ARC-1".to_string(), "a".to_string()),
                ("ARC-2".to_string(), "b".to_string())
            ]
        );
    }

    #[test]
    fn save_puis_load_conserve_le_metamodel() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("tsg-schema-{nanos}"));
        let cfg = crate::config::default_config("Test", "TST");
        schema_riche().save(&root).unwrap();
        let back = Schema::load(&root, &cfg).unwrap();
        assert!(back.customised);
        assert_eq!(back.types.len(), 2);
        // without schema.yaml, the metamodel is derived from the config
        let autre = std::env::temp_dir().join(format!("tsg-schema-vide-{nanos}"));
        let derived = Schema::load(&autre, &cfg).unwrap();
        assert!(!derived.customised);
        assert_eq!(derived.types.len(), 9);
    }

    // -- added coverage: invalid YAML, inconsistent save, valid values, adoption --

    #[test]
    fn load_refuse_un_yaml_invalide() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("tsg-schema-bad-{nanos}"));
        std::fs::create_dir_all(crate::store::config_dir(&root)).unwrap();
        std::fs::write(Schema::path(&root), "{: :: :").unwrap();
        let cfg = crate::config::default_config("Test", "TST");
        assert!(Schema::load(&root, &cfg).is_err());
    }

    #[test]
    fn save_refuse_un_metamodele_incoherent() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("tsg-schema-dup-{nanos}"));
        let mut s = schema_riche();
        s.types.push(s.types[0].clone()); // doublon de type
        assert!(s.save(&root).is_err());
        // nothing was written
        assert!(!Schema::path(&root).exists());
    }

    #[test]
    fn check_item_accepte_les_valeurs_valides_sans_bruit() {
        let s = schema_riche();
        let resolve = |_: &str| -> Option<Kind> { None };
        let mut it = WorkItem::new("REQ-1", Kind::Requirement(), "x");
        it.attrs.insert("mass".into(), "12.5".into());
        it.attrs.insert("ok".into(), "Oui".into());
        it.attrs.insert("priority".into(), "must".into());
        it.attrs.insert("due".into(), "2026-01-31".into());
        it.attrs.insert("parent".into(), "  ".into()); // empty ref: ignored
        let issues = check_item(&s, &it, resolve);
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn adopt_observed_ignore_un_type_inconnu() {
        let mut s = Schema::from_config(&crate::config::default_config("Test", "TST"));
        let mut it = WorkItem::new("HZ-1", Kind::new("hazard"), "x");
        it.attrs.insert("source".into(), "analyse".into());
        s.adopt_observed(std::iter::once(&it));
        // the unknown kind is neither invented nor enriched…
        assert!(s.object_id("hazard").is_none());
        // …and no attribute leaked into another kind
        assert!(s.object(&Kind::Requirement()).unwrap().attr("source").is_none());
    }

    #[test]
    fn from_config_honore_les_attributs_requis_declares() {
        let mut cfg = crate::config::default_config("Test", "TST");
        cfg.required_attrs
            .insert("requirement".into(), vec!["priority".into(), "source".into()]);
        let s = Schema::from_config(&cfg);
        let req = s.object(&Kind::Requirement()).unwrap();
        assert!(req.attr("priority").unwrap().required);
        // the declared required attribute is NOT duplicated by the extra enum
        assert_eq!(req.attrs.iter().filter(|a| a.id == "priority").count(), 1);
        assert!(req.attr("source").unwrap().required);
        assert!(s.verify().is_ok());
    }

    #[test]
    fn plural_personnalise_et_humanisation() {
        let mut s = Schema::default();
        s.types.push(ObjectType {
            id: "safety_goal".into(),
            label: "Safety goal".into(),
            plural: String::new(),
            prefix: "SG".into(),
            color: String::new(),
            icon: String::new(),
            attrs: Vec::new(),
            card: String::new(),
        });
        let t = &s.types[0];
        // pluriel vide → label + « s »
        assert_eq!(t.plural_or(), "Safety goals");
        assert!(t.attr("x").is_none());
        assert_eq!(t.kind().as_str(), "safety_goal");
        // humanisation d'un identifiant interne
        assert_eq!(humanise("taux_de_couverture"), "Taux de couverture");
        assert_eq!(humanise(""), "");
    }
}
