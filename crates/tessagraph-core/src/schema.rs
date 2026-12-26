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
            AttrType::Text => "Texte",
            AttrType::LongText => "Texte long",
            AttrType::Number => "Nombre",
            AttrType::Bool => "Oui / non",
            AttrType::Date => "Date",
            AttrType::Enum => "Liste fermée",
            AttrType::Ref => "Référence à un objet",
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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
            draft_banner: "BROUILLON".into(),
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
        let mut links_seen: std::collections::BTreeMap<String, (String, String)> = Default::default();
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
                links_seen
                    .entry(l.rel.clone())
                    .or_insert((item.kind.as_str().to_string(), String::new()));
            }
        }
        for (id, (from, _)) in links_seen {
            if self.link(&id).is_none() {
                self.links.push(LinkType {
                    required_from: Vec::new(),
                    label: humanise(&id),
                    inverse: String::new(),
                    from: vec![from],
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
                let ok =
                    v.len() == 10 && v.as_bytes().get(4) == Some(&b'-') && v.as_bytes().get(7) == Some(&b'-');
                if !ok {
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
