//! Project configuration: ID prefixes, workflow, link vocabulary, documents.
//!
//! Everything that makes an Tessagraph repository *this* project is a single
//! versioned YAML file, so process changes are reviewed like code.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::model::{Kind, Status};

/// Which kinds a link relation connects.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkRule {
    pub from: Kind,
    pub to: Kind,
}

/// A generated document, in the Polarion "LiveDoc" sense.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kinds: Vec<Kind>,
    /// Typst template to use: `spec`, `testreport`, `risk`, `traceability`.
    #[serde(default = "default_template")]
    pub template: String,
}

fn default_template() -> String {
    "spec".to_string()
}

/// Document lifecycle. Deliberately distinct from artefact states: a document is
/// not edited field by field, it is approved then released against a baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocState {
    Draft,
    InReview,
    Approved,
    Released,
    Obsolete,
}

impl std::fmt::Display for DocState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl DocState {
    pub fn as_str(&self) -> &'static str {
        match self {
            DocState::Draft => "draft",
            DocState::InReview => "in_review",
            DocState::Approved => "approved",
            DocState::Released => "released",
            DocState::Obsolete => "obsolete",
        }
    }

    pub fn parse(s: &str) -> Result<DocState> {
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "draft" => DocState::Draft,
            "in_review" | "in-review" => DocState::InReview,
            "approved" => DocState::Approved,
            "released" => DocState::Released,
            "obsolete" => DocState::Obsolete,
            other => bail!("unknown document state `{other}`"),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Format of the project files, see `FORMAT`. Written once it is not 1.
    #[serde(default = "first", skip_serializing_if = "is_first")]
    pub format: u32,
    pub project: String,
    pub key: String,
    /// `flat` (default) writes one directory; `shard` buckets by id so the
    /// repository stays usable past ~10^4 artefacts.
    #[serde(default)]
    pub layout: String,
    #[serde(default)]
    pub prefixes: BTreeMap<String, String>,
    /// Prefix of the project-global identifier (`PR` → `PR-0001`). Falls back
    /// to the project key.
    #[serde(default)]
    pub id_prefix: String,
    /// Minimum digits of the global counter. The number widens on its own past
    /// this width (9999 → 10000), it is never truncated.
    #[serde(default = "four")]
    pub id_width: usize,
    /// current state -> allowed next states (project default, every kind)
    #[serde(default)]
    pub workflow: BTreeMap<Status, Vec<Status>>,
    /// Per object type overrides: kind -> (state -> allowed next states).
    /// A type absent from this map inherits the project default above.
    #[serde(default)]
    pub workflows: BTreeMap<String, BTreeMap<Status, Vec<Status>>>,
    /// Document lifecycle, independent from artefact states: a document is
    /// released by a baseline, not by an artefact transition.
    #[serde(default)]
    pub doc_workflow: BTreeMap<DocState, Vec<DocState>>,
    #[serde(default)]
    pub links: BTreeMap<String, LinkRule>,
    #[serde(default)]
    pub required_attrs: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub docs: Vec<DocDef>,
    /// Main colour of the interface: one of `ACCENTS`, the first when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub accent: String,
    /// Refuse an approval by the author of the last change. It needs a server
    /// with accounts: without them, names prove nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forbid_own_approval: bool,
}

/// Main colours of the interface. A closed list: each one is readable on white
/// and under white text.
pub const ACCENTS: [&str; 4] = ["blue", "green", "plum", "slate"];

fn four() -> usize {
    4
}

/// Latest format of the project files that this program reads and writes.
///
/// It goes up when files get something that an older program would drop or
/// misread, such as a new field of a link. The version that adds it also writes
/// the new number in the `config.yaml` of the projects that use it. Projects
/// without a number, those of 0.1.0 among them, have format 1.
pub const FORMAT: u32 = 1;

fn first() -> u32 {
    1
}

fn is_first(format: &u32) -> bool {
    *format == 1
}

/// Refuse a project made by a newer version. The number is read alone: the rest
/// of a newer `config.yaml` may not be understood.
pub fn check_format(yaml: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Only {
        #[serde(default = "first")]
        format: u32,
    }
    match crate::yaml::from_str::<Only>(yaml) {
        Ok(Only { format }) if format > FORMAT => bail!(
            "this project has format {format}, and this version of Tessagraph knows formats up to \
             {FORMAT}: it could lose what a newer version wrote. Update Tessagraph to open the project"
        ),
        // Anything else that is wrong is said by whoever reads the whole file.
        _ => Ok(()),
    }
}

impl DocDef {
    /// Items that belong to the document: explicit `doc` field first, then
    /// kind membership as the default routing rule.
    pub fn holds(&self, item: &crate::model::WorkItem) -> bool {
        if item.doc.is_empty() {
            self.kinds.contains(&item.kind)
        } else {
            item.doc.eq_ignore_ascii_case(&self.id)
        }
    }
}

impl Config {
    pub fn id_prefix(&self) -> &str {
        if self.id_prefix.trim().is_empty() {
            &self.key
        } else {
            self.id_prefix.trim()
        }
    }

    pub fn sharded(&self) -> bool {
        self.layout.eq_ignore_ascii_case("shard")
    }

    pub fn prefix(&self, kind: Kind) -> String {
        self.prefixes
            .get(kind.as_str())
            .cloned()
            .unwrap_or_else(|| default_prefix(&kind))
    }

    pub fn doc(&self, id: &str) -> Option<&DocDef> {
        self.docs.iter().find(|d| d.id.eq_ignore_ascii_case(id))
    }

    /// Relations whose source kind is `from` and target kind is `to`.
    pub fn rels_between(&self, from: Kind, to: Kind) -> Vec<&str> {
        self.links
            .iter()
            .filter(|(_, r)| r.from == from && r.to == to)
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// Preferred relation for a source/target pair (first declared, stable order).
    pub fn preferred_rel(&self, from: Kind, to: Kind) -> Option<&str> {
        self.rels_between(from, to).into_iter().next()
    }

    pub fn link_rule(&self, rel: &str) -> Option<&LinkRule> {
        self.links.get(rel)
    }

    /// Workflow applying to one object type: its own if declared, otherwise the
    /// project default.
    pub fn workflow_for(&self, kind: Kind) -> &BTreeMap<Status, Vec<Status>> {
        self.workflows.get(kind.as_str()).unwrap_or(&self.workflow)
    }

    /// True when `kind` declares its own workflow (shown in the UI so nobody
    /// wonders why two types behave differently).
    pub fn has_own_workflow(&self, kind: Kind) -> bool {
        self.workflows.contains_key(kind.as_str())
    }

    pub fn can_transition_kind(&self, kind: Kind, from: Status, to: Status) -> bool {
        self.workflow_for(kind)
            .get(&from)
            .map(|next| next.contains(&to))
            .unwrap_or(false)
    }

    pub fn allowed_next_kind(&self, kind: Kind, from: Status) -> Vec<Status> {
        self.workflow_for(kind).get(&from).cloned().unwrap_or_default()
    }

    pub fn can_transition_doc(&self, from: DocState, to: DocState) -> bool {
        self.doc_workflow
            .get(&from)
            .map(|next| next.contains(&to))
            .unwrap_or(false)
    }

    pub fn allowed_next_doc(&self, from: DocState) -> Vec<DocState> {
        self.doc_workflow.get(&from).cloned().unwrap_or_default()
    }

    pub fn can_transition(&self, from: Status, to: Status) -> bool {
        self.workflow
            .get(&from)
            .map(|next| next.contains(&to))
            .unwrap_or(false)
    }

    pub fn allowed_next(&self, from: Status) -> Vec<Status> {
        self.workflow.get(&from).cloned().unwrap_or_default()
    }

    pub fn verify(&self) -> Result<()> {
        for (rel, rule) in &self.links {
            if self.prefix(rule.from).is_empty() {
                bail!("link `{rel}` refers to unknown source kind");
            }
        }
        for doc in &self.docs {
            if doc.id.is_empty() {
                bail!("a document definition has an empty id");
            }
        }
        // A workflow that allows nothing from a state strands every artefact in
        // it — that is a configuration bug, not a policy choice.
        for (kind, wf) in &self.workflows {
            for (from, next) in wf {
                if next.is_empty() {
                    bail!("workflow of `{kind}`: no exit from `{from}`");
                }
            }
        }
        for (from, next) in &self.doc_workflow {
            if next.is_empty() {
                bail!("document workflow: no exit from `{from}`");
            }
        }
        Ok(())
    }
}

fn default_prefix(kind: &Kind) -> String {
    match kind.as_str() {
        "acronym" => "ABR".into(),
        "requirement" => "REQ".into(),
        "arch" => "ARC".into(),
        "testcase" => "TC".into(),
        "risk" => "RSK".into(),
        "defect" => "DEF".into(),
        "change" => "CHG".into(),
        "sop" => "SOP".into(),
        "testrun" => "TR".into(),
        other => other
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(3)
            .collect::<String>()
            .to_ascii_uppercase(),
    }
}

/// The configuration written by `tessagraph init`: an ISO 26262-flavoured but
/// industry-neutral process skeleton.
pub fn default_config(project: &str, key: &str) -> Config {
    let mut prefixes = BTreeMap::new();
    for kind in Kind::all() {
        prefixes.insert(kind.as_str().to_string(), default_prefix(&kind));
    }

    let mut workflow = BTreeMap::new();
    workflow.insert(Status::Draft, vec![Status::InReview]);
    workflow.insert(Status::InReview, vec![Status::Draft, Status::Approved]);
    workflow.insert(
        Status::Approved,
        vec![Status::Implemented, Status::Draft, Status::Obsolete],
    );
    workflow.insert(
        Status::Implemented,
        vec![Status::Verified, Status::Approved, Status::Obsolete],
    );
    workflow.insert(Status::Verified, vec![Status::Obsolete]);
    workflow.insert(Status::Obsolete, vec![Status::Draft]);

    let mut links = BTreeMap::new();
    let mut add = |name: &str, from: Kind, to: Kind| {
        links.insert(name.to_string(), LinkRule { from, to });
    };
    add("derived_from", Kind::Requirement(), Kind::Requirement());
    add("deviates", Kind::Requirement(), Kind::Requirement());
    // SPIKE-23: coverage declared by a requirement (demo — the nominal case
    // reste Testcase -> Requirement ci-dessus).
    add("covers", Kind::Requirement(), Kind::Requirement());
    add("verified_by", Kind::Requirement(), Kind::Testcase());
    add("covers", Kind::Testcase(), Kind::Requirement());
    add("implemented_by", Kind::Requirement(), Kind::Arch());
    add("satisfies", Kind::Arch(), Kind::Requirement());
    add("mitigates", Kind::Requirement(), Kind::Risk());
    add("threatens", Kind::Risk(), Kind::Requirement());
    add("raises", Kind::Defect(), Kind::Requirement());
    add("affects", Kind::Change(), Kind::Requirement());
    add("executes", Kind::new("testrun"), Kind::Testcase());

    let mut required_attrs = BTreeMap::new();
    required_attrs.insert(
        "requirement".to_string(),
        vec!["priority".to_string(), "verification".to_string()],
    );
    required_attrs.insert("testcase".to_string(), vec!["method".to_string()]);

    let docs = vec![
        DocDef {
            id: "SRS".to_string(),
            title: "Software Requirements Specification".to_string(),
            kinds: vec![Kind::Requirement(), Kind::Arch()],
            template: "spec".to_string(),
        },
        DocDef {
            id: "STP".to_string(),
            title: "Software Test Plan and Report".to_string(),
            kinds: vec![Kind::Testcase(), Kind::Defect()],
            template: "testreport".to_string(),
        },
        DocDef {
            id: "RMF".to_string(),
            title: "Risk Management File".to_string(),
            kinds: vec![Kind::Risk(), Kind::Change()],
            template: "risk".to_string(),
        },
        DocDef {
            id: "TRC".to_string(),
            title: "Traceability Matrix".to_string(),
            kinds: Vec::new(),
            template: "traceability".to_string(),
        },
    ];

    Config {
        forbid_own_approval: false,
        format: FORMAT,
        workflows: BTreeMap::new(),
        doc_workflow: BTreeMap::new(),
        project: project.to_string(),
        key: key.to_string(),
        layout: "flat".to_string(),
        prefixes,
        id_prefix: String::new(),
        id_width: 4,
        workflow,
        links,
        required_attrs,
        docs,
        accent: String::new(),
    }
}

/// Serialise the project configuration back to YAML, with a header that says
/// what the file governs. Shared by the CLI and the server so a workflow edited
/// from the UI and one edited by hand produce the same bytes.
pub fn dump_yaml(cfg: &Config) -> Result<String> {
    let header = "# Tessagraph project configuration — workflows, ids, links, documents.\n\
                  # `workflow` is the project default; `workflows.<kind>` overrides it\n\
                  # for one object type; `doc_workflow` governs document lifecycle.\n\n";
    Ok(format!("{header}{}", crate::yaml::to_string(cfg)?))
}

/// The lines of a top-level key: its own, and those of its value, which go on
/// until the next line that starts at the margin.
fn key_lines(lines: &[String], key: &str) -> Option<std::ops::Range<usize>> {
    let start = lines
        .iter()
        .position(|l| l.strip_prefix(key).is_some_and(|rest| rest.starts_with(':')))?;
    let inner = |l: &&String| l.starts_with([' ', '\t', '-']) || l.trim().is_empty();
    let mut end = start + 1 + lines.iter().skip(start + 1).take_while(inner).count();
    while end > start + 1 && lines.get(end - 1).is_some_and(|l| l.trim().is_empty()) {
        end -= 1;
    }
    Some(start..end)
}

/// Writes the values of `keys` from `cfg` into `text`, the configuration file as
/// it is: comments, order and settings that this version does not know all stay.
pub fn with_keys(text: &str, cfg: &Config, keys: &[&str]) -> Result<String> {
    let refused = "config.yaml cannot be changed from here, edit the file";
    let split = |text: &str| -> Vec<String> { text.lines().map(str::to_string).collect() };
    let former: Config = crate::yaml::from_str(text)?;
    let (before, after) = (serde_json::to_value(&former)?, serde_json::to_value(cfg)?);
    let mut lines = split(text);
    let written = split(&crate::yaml::to_string(cfg)?);
    for key in keys.iter().filter(|key| before.get(**key) != after.get(**key)) {
        let block = key_lines(&written, key)
            .and_then(|range| written.get(range))
            .unwrap_or_default()
            .to_vec();
        match key_lines(&lines, key) {
            Some(range) => drop(lines.splice(range, block)),
            None => lines.extend(block),
        }
    }
    let out = lines.join("\n") + "\n";
    // A file written in another style (all on one line, quoted keys) is not
    // understood above: rather refuse than write something else than asked.
    let back: Config = crate::yaml::from_str(&out).map_err(|e| anyhow::anyhow!("{refused}: {e}"))?;
    if serde_json::to_value(&back)? != after {
        bail!("{refused}");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_keys_changes_only_what_is_asked() {
        let text = "# Our project\nproject: Old name\nkey: TST\n\n# Agreed with quality\nworkflow:\n  draft:\n  - in_review\n\ndocs:\n- id: SRS\n  title: Spec\n\ndisplay:\n  template: \"{kind}\"\n";
        let mut cfg: Config = crate::yaml::from_str(text).unwrap();
        cfg.project = "New: name".into();
        cfg.accent = "plum".into();
        cfg.workflow.insert(Status::InReview, vec![Status::Draft]);
        let out = with_keys(text, &cfg, &["project", "accent", "workflow", "workflows"]).unwrap();
        for kept in [
            "# Our project",
            "# Agreed with quality",
            "display:\n  template: \"{kind}\"",
            "- id: SRS",
        ] {
            assert!(out.contains(kept), "{kept} lost in:\n{out}");
        }
        let back: Config = crate::yaml::from_str(&out).unwrap();
        assert_eq!(back.project, "New: name");
        assert_eq!(back.accent, "plum");
        assert_eq!(back.workflow.len(), 2);
        // The statuses keep the order of the life cycle, and nothing is added.
        assert!(out.find("  draft:") < out.find("  in_review:\n"), "{out}");
        assert!(!out.contains("workflows"));
        // An empty value takes its line away.
        cfg.accent.clear();
        assert!(!with_keys(&out, &cfg, &["accent"]).unwrap().contains("accent"));
    }

    #[test]
    fn with_keys_refuses_a_layout_that_it_does_not_understand() {
        let text = "{project: Old, key: TST}\n";
        let mut cfg: Config = crate::yaml::from_str(text).unwrap();
        cfg.project = "New".into();
        assert!(with_keys(text, &cfg, &["project"]).is_err());
    }

    #[test]
    fn docstate_lit_les_variantes_et_refuse_le_reste() {
        assert_eq!(DocState::parse(" in_review ").unwrap(), DocState::InReview);
        assert_eq!(DocState::parse("in-review").unwrap(), DocState::InReview);
        assert_eq!(DocState::parse("RELEASED").unwrap(), DocState::Released);
        assert!(DocState::parse("published").is_err());
        assert_eq!(DocState::Approved.as_str(), "approved");
        assert_eq!(DocState::Obsolete.to_string(), "obsolete");
    }

    #[test]
    fn id_prefix_retombe_sur_la_cle() {
        let mut cfg = default_config("Test", "TST");
        assert_eq!(cfg.id_prefix(), "TST");
        cfg.id_prefix = "  PR  ".into();
        assert_eq!(cfg.id_prefix(), "PR");
    }

    #[test]
    fn layout_shard_est_detecte() {
        let mut cfg = default_config("Test", "TST");
        assert!(!cfg.sharded());
        cfg.layout = "SHARD".into();
        assert!(cfg.sharded());
    }

    #[test]
    fn prefixes_connus_et_generiques() {
        let cfg = default_config("Test", "TST");
        assert_eq!(cfg.prefix(Kind::Requirement()), "REQ");
        assert_eq!(cfg.prefix(Kind::Testcase()), "TC");
        assert_eq!(cfg.prefix(Kind::new("hazard")), "HAZ");
    }

    #[test]
    fn vocabulaire_de_liens() {
        let cfg = default_config("Test", "TST");
        assert_eq!(
            cfg.rels_between(Kind::Requirement(), Kind::Testcase()),
            vec!["verified_by"]
        );
        assert_eq!(
            cfg.preferred_rel(Kind::Testcase(), Kind::Requirement()),
            Some("covers")
        );
        assert!(cfg.preferred_rel(Kind::Sop(), Kind::Risk()).is_none());
        let rule = cfg.link_rule("verified_by").unwrap();
        assert_eq!(rule.from, Kind::Requirement());
        assert_eq!(rule.to, Kind::Testcase());
        assert!(cfg.link_rule("mystere").is_none());
    }

    #[test]
    fn le_document_se_trouve_sans_tenir_de_casse() {
        let cfg = default_config("Test", "TST");
        assert_eq!(cfg.doc("srs").unwrap().id, "SRS");
        assert!(cfg.doc("GHOST").is_none());
    }

    #[test]
    fn workflow_projet_et_surcharge_par_type() {
        let mut cfg = default_config("Test", "TST");
        assert!(cfg.can_transition(Status::Draft, Status::InReview));
        assert!(!cfg.can_transition(Status::Draft, Status::Approved));
        assert_eq!(cfg.allowed_next(Status::Obsolete), vec![Status::Draft]);
        assert!(!cfg.has_own_workflow(Kind::Requirement()));
        let mut wf = BTreeMap::new();
        wf.insert(Status::Draft, vec![Status::InReview]);
        cfg.workflows.insert("risk".into(), wf);
        assert!(cfg.has_own_workflow(Kind::Risk()));
        assert!(cfg.can_transition_kind(Kind::Risk(), Status::Draft, Status::InReview));
        assert!(!cfg.can_transition_kind(Kind::Risk(), Status::Draft, Status::Approved));
        assert_eq!(
            cfg.allowed_next_kind(Kind::Risk(), Status::Draft),
            vec![Status::InReview]
        );
        // without an override, the default project applies
        assert!(!cfg.can_transition_kind(Kind::Requirement(), Status::Draft, Status::Approved));
    }

    #[test]
    fn workflow_document_separe_du_workflow_objet() {
        let mut cfg = default_config("Test", "TST");
        assert!(!cfg.can_transition_doc(DocState::Draft, DocState::Approved));
        assert!(cfg.allowed_next_doc(DocState::Draft).is_empty());
        let mut dwf = BTreeMap::new();
        dwf.insert(DocState::Draft, vec![DocState::InReview]);
        cfg.doc_workflow = dwf;
        assert!(cfg.can_transition_doc(DocState::Draft, DocState::InReview));
        assert_eq!(cfg.allowed_next_doc(DocState::Draft), vec![DocState::InReview]);
    }

    #[test]
    fn verify_refuse_les_configurations_cassees() {
        // document without an identifier
        let mut cfg = default_config("Test", "TST");
        assert!(cfg.verify().is_ok());
        cfg.docs[0].id = String::new();
        assert!(cfg.verify().is_err());
        // link whose source kind has no prefix
        let mut cfg = default_config("Test", "TST");
        cfg.links.insert(
            "bizarre".into(),
            LinkRule {
                from: Kind::new("!!!"),
                to: Kind::Requirement(),
            },
        );
        assert!(cfg.verify().is_err());
        // workflow of a kind without issues
        let mut cfg = default_config("Test", "TST");
        let mut wf = BTreeMap::new();
        wf.insert(Status::Draft, Vec::new());
        cfg.workflows.insert("risk".into(), wf);
        assert!(cfg.verify().is_err());
        // document workflow without issues
        let mut cfg = default_config("Test", "TST");
        let mut dwf = BTreeMap::new();
        dwf.insert(DocState::Released, Vec::new());
        cfg.doc_workflow = dwf;
        assert!(cfg.verify().is_err());
    }

    #[test]
    fn a_project_of_a_newer_format_is_refused() {
        let text = dump_yaml(&default_config("Test", "TST")).unwrap();
        assert!(!text.contains("format:"), "the first format is not written");
        assert!(check_format(&text).is_ok());
        // Even when nothing else of the file is understood.
        let newer = format!("format: {}\nlinks: [of, another, shape]\n", FORMAT + 1);
        let error = check_format(&newer).unwrap_err().to_string();
        assert!(error.contains("Update Tessagraph"), "{error}");
        // The number stays when the settings are written again.
        let mut cfg = default_config("Test", "TST");
        cfg.format = 2;
        assert!(dump_yaml(&cfg).unwrap().contains("\nformat: 2\n"));
    }

    #[test]
    fn dump_yaml_fait_le_tour() {
        let cfg = default_config("Test", "TST");
        let texte = dump_yaml(&cfg).unwrap();
        assert!(texte.starts_with('#'));
        let back: Config = crate::yaml::from_str(&texte).unwrap();
        assert_eq!(back.project, "Test");
        assert_eq!(back.key, "TST");
        assert_eq!(back.docs.len(), cfg.docs.len());
        assert!(back.can_transition(Status::Draft, Status::InReview));
    }
}
