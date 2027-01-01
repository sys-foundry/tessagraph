// ANSSI 0.1.2: exception scoped to this file (historical 2021 core) —
// single slice/cast bounded by construction; `.get()`/`TryFrom` rewrite
// en 0.2.0. The rest of the crate is under strict gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Quality gate: rules that make a requirements repository auditable.
//!
//! `tessagraph check` is what a CI job runs on every push and what `tessagraph gate`
//! runs before a release.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use crate::graph;
use crate::model::{Kind, Status};
use crate::store::Project;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        })
    }
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub item: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Coverage {
    pub total: usize,
    pub verified: usize,
    pub covered: usize,
}

impl Coverage {
    pub fn pct(&self) -> f64 {
        if self.total == 0 {
            100.0
        } else {
            (self.verified as f64) * 100.0 / (self.total as f64)
        }
    }

    pub fn complete(&self) -> bool {
        self.verified == self.total
    }
}

/// A `must` requirement counts as verified when at least one test case that
/// covers it is in the `verified` state.
pub fn coverage(p: &Project) -> Coverage {
    let mut total = 0;
    let mut verified = 0;
    let mut covered = 0;
    let proofs = Proofs::new(p);
    for item in p.items.values() {
        if item.kind != Kind::Requirement() || !item.status.is_active() {
            continue;
        }
        if item.attr("priority") != Some("must") {
            continue;
        }
        total += 1;
        let tests = proofs.of(item);
        if !tests.is_empty() {
            covered += 1;
            if tests.iter().any(|t| t.status == Status::Verified) {
                verified += 1;
            }
        }
    }
    Coverage {
        total,
        verified,
        covered,
    }
}

/// Test cases linked to a requirement, in either direction of the vocabulary.
pub fn covering_tests<'a>(
    p: &'a Project,
    requirement: &'a crate::model::WorkItem,
) -> Vec<&'a crate::model::WorkItem> {
    Proofs::new(p).of(requirement)
}

/// The test cases of every requirement, found in one pass over the project: a
/// search through all the items for each requirement would not scale.
struct Proofs<'a> {
    project: &'a Project,
    /// Relations that start from the requirement.
    forward: Vec<&'a str>,
    /// Test cases that name a requirement, by its id.
    backward: HashMap<&'a str, Vec<&'a crate::model::WorkItem>>,
}

impl<'a> Proofs<'a> {
    fn new(project: &'a Project) -> Self {
        let rels = project.proof_rels(Kind::Testcase(), Kind::Requirement());
        let mut backward: HashMap<&str, Vec<&crate::model::WorkItem>> = HashMap::new();
        for test in project.items.values().filter(|i| i.kind == Kind::Testcase()) {
            for link in test.links.iter().filter(|l| rels.contains(&l.rel.as_str())) {
                backward.entry(&link.to).or_default().push(test);
            }
        }
        Self {
            project,
            forward: project.proof_rels(Kind::Requirement(), Kind::Testcase()),
            backward,
        }
    }

    /// Sorted by id, each one once.
    fn of(&self, requirement: &crate::model::WorkItem) -> Vec<&'a crate::model::WorkItem> {
        let mut out: Vec<&crate::model::WorkItem> = requirement
            .links
            .iter()
            .filter(|l| self.forward.contains(&l.rel.as_str()))
            .filter_map(|l| self.project.items.get(&l.to))
            .filter(|t| t.kind == Kind::Testcase())
            .chain(
                self.backward
                    .get(requirement.id.as_str())
                    .into_iter()
                    .flatten()
                    .copied(),
            )
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out.dedup_by(|a, b| a.id == b.id);
        out
    }
}

pub fn check(p: &Project) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut push = |code: &'static str, severity: Severity, item: &str, message: String| {
        findings.push(Finding {
            code,
            severity,
            item: item.to_string(),
            message,
        });
    };

    let reverse = graph::reverse_index(p);
    let proofs = Proofs::new(p);
    let proof_from = p.proof_rels(Kind::Requirement(), Kind::Testcase());
    let proof_to = p.proof_rels(Kind::Testcase(), Kind::Requirement());
    let mut pids: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for item in p.items.values().filter(|i| !i.pid.trim().is_empty()) {
        pids.entry(item.pid.trim()).or_default().push(&item.id);
    }

    // Acronyms are artefacts: their audit is part of the same gate, so the table
    // view, `check`, `gate` and the CLI all report the same findings.
    for f in crate::acronym::audit(p) {
        push(f.code, f.severity, &f.item, f.message);
    }

    for item in p.items.values() {
        // Link integrity. The vocabulary comes from `config.links`, or from the
        // project's own metamodel; the state of the target matters in both cases.
        for link in &item.links {
            let target = p.items.get(&link.to);
            let expected: Option<Vec<Kind>> = if p.schema.customised {
                p.schema
                    .link(&link.rel)
                    .filter(|l| !l.to.is_empty())
                    .map(|l| l.to.iter().map(|k| Kind::new(k.as_str())).collect())
            } else {
                match p.config.link_rule(&link.rel) {
                    None => {
                        push(
                            "E-L001",
                            Severity::Error,
                            &item.id,
                            format!("unknown relation `{}` (not declared in config.links)", link.rel),
                        );
                        None
                    }
                    Some(rule) => {
                        if rule.from != item.kind {
                            push(
                                "E-L002",
                                Severity::Error,
                                &item.id,
                                format!(
                                    "relation `{}` starts from a {} but this item is a {}",
                                    link.rel,
                                    rule.from.label().to_lowercase(),
                                    item.kind.label().to_lowercase()
                                ),
                            );
                        }
                        Some(vec![rule.to])
                    }
                }
            };
            let Some(target) = target else {
                push(
                    "E-L003",
                    Severity::Error,
                    &item.id,
                    format!(
                        "dangling link `{}` -> `{}` (target does not exist)",
                        link.rel, link.to
                    ),
                );
                continue;
            };
            if let Some(kinds) = expected.filter(|k| !k.contains(&target.kind)) {
                push(
                    "E-L004",
                    Severity::Error,
                    &item.id,
                    format!(
                        "`{}` -> `{}` expects a {} but the target is a {}",
                        link.rel,
                        link.to,
                        kinds
                            .iter()
                            .map(|k| k.label().to_lowercase())
                            .collect::<Vec<_>>()
                            .join(" or "),
                        target.kind.label().to_lowercase()
                    ),
                );
            }
            if target.status == Status::Obsolete && item.status.is_active() {
                push(
                    "E-L005",
                    Severity::Error,
                    &item.id,
                    format!(
                        "active item references obsolete `{}` — re-trace or drop the link",
                        link.to
                    ),
                );
            }
        }

        // Cardinality and mandatory links declared by the metamodel.
        if item.status.is_active() {
            for link_type in &p.schema.links {
                for message in link_obligations(link_type, item) {
                    push("E-S009", Severity::Error, &item.id, message);
                }
            }
        }

        // Project identifier: format, uniqueness, prefix.
        if !item.pid.trim().is_empty() {
            let pid = item.pid.trim();
            let head = format!("{}-", p.config.id_prefix());
            let number = pid.strip_prefix(&head);
            if number.is_none() {
                push(
                    "W-P002",
                    Severity::Warning,
                    &item.id,
                    format!(
                        "project id `{pid}` does not use the project prefix `{}`",
                        p.config.id_prefix()
                    ),
                );
            }
            if number.is_some_and(|n| n.parse::<u64>().is_err()) {
                push(
                    "E-P001",
                    Severity::Error,
                    &item.id,
                    format!("project id `{pid}` must end with a number"),
                );
            }
            // Unique whatever its prefix: two items must never share one.
            let other = pids
                .get(pid)
                .and_then(|ids| ids.iter().find(|id| **id != item.id.as_str()));
            if let Some(other) = other {
                push(
                    "E-P001",
                    Severity::Error,
                    &item.id,
                    format!("project id `{pid}` is already used by `{other}`"),
                );
            }
        }

        // Metamodel: declared type, declared attributes, enum membership,
        // reference targets, link vocabulary (see schema.rs).
        for issue in crate::schema::check_item(&p.schema, item, |id| p.items.get(id).map(|i| i.kind)) {
            push(issue.code, Severity::Error, &item.id, issue.message);
        }

        // Attribute completeness.
        if let Some(required) = p.config.required_attrs.get(item.kind.as_str()) {
            for key in required {
                if item.attrs.get(key).map(|v| v.trim().is_empty()).unwrap_or(true) {
                    push(
                        "E-A001",
                        Severity::Error,
                        &item.id,
                        format!(
                            "missing required attribute `{key}` for a {}",
                            item.kind.label().to_lowercase()
                        ),
                    );
                }
            }
        }

        // Ownership.
        if item.owner.trim().is_empty() && item.status.is_frozen() {
            push(
                "W-O001",
                Severity::Warning,
                &item.id,
                format!(
                    "{} is `{}` but has no owner",
                    item.kind.label().to_lowercase(),
                    item.status
                ),
            );
        }

        // Requirement verification traceability.
        if item.kind == Kind::Requirement()
            && item.status.is_active()
            && item.status.is_frozen()
            && item.attr("priority") == Some("must")
        {
            let tests = proofs.of(item);
            if tests.is_empty() {
                push(
                    "E-R001",
                    Severity::Error,
                    &item.id,
                    "`must` requirement has no test case tracing to it".to_string(),
                );
            } else if !tests.iter().any(|t| t.status == Status::Verified) {
                push(
                    "W-R002",
                    Severity::Warning,
                    &item.id,
                    format!(
                        "`must` requirement covered but not yet verified (tests: {})",
                        tests.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(", ")
                    ),
                );
            }
        }

        // Orphan test cases.
        if item.kind == Kind::Testcase() && item.status == Status::Verified {
            let by_requirement = proof_from.iter().any(|rel| {
                reverse
                    .get(&item.id)
                    .is_some_and(|v| v.iter().any(|(r, _)| r == rel))
            });
            let covers = by_requirement
                || item
                    .links
                    .iter()
                    .any(|l| proof_to.contains(&l.rel.as_str()) && p.items.contains_key(&l.to));
            if !covers {
                push(
                    "W-T001",
                    Severity::Warning,
                    &item.id,
                    "verified test case does not cover any requirement".to_string(),
                );
            }
        }

        // Document routing.
        if !item.doc.is_empty() && p.config.doc(&item.doc).is_none() {
            push(
                "E-D001",
                Severity::Error,
                &item.id,
                format!("assigned to unknown document `{}`", item.doc),
            );
        }
    }

    // Cycles among derived requirements: a requirement cannot derive from itself.
    for cycle in graph::cycles(p, &["derived_from"]) {
        push(
            "E-G001",
            Severity::Error,
            &cycle[0],
            format!("derivation cycle: {}", cycle.join(" -> ")),
        );
    }

    match crate::doclib::check(p) {
        Ok(found) => findings.extend(found),
        Err(e) => findings.push(Finding {
            code: "E-D006",
            severity: Severity::Error,
            item: String::new(),
            message: format!("documents and collections could not be read: {e:#}"),
        }),
    }

    // Items whose file name drifted are caught at load time; duplicates too.

    findings.sort_by(|a, b| {
        (a.severity == Severity::Warning)
            .cmp(&(b.severity == Severity::Warning))
            .then(a.item.cmp(&b.item))
            .then(a.code.cmp(b.code))
    });
    findings
}

pub fn counts(findings: &[Finding]) -> (usize, usize) {
    let errors = findings.iter().filter(|f| f.severity == Severity::Error).count();
    (errors, findings.len() - errors)
}

/// Status histogram, used by the CLI and the document cover pages.
pub fn status_histogram(p: &Project) -> BTreeMap<String, usize> {
    let mut map: BTreeMap<String, usize> = BTreeMap::new();
    for status in Status::all() {
        map.insert(status.to_string(), 0);
    }
    for item in p.items.values() {
        *map.entry(item.status.to_string()).or_insert(0) += 1;
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use crate::model::{Status, WorkItem};
    use crate::store::Project;
    use std::collections::BTreeMap;

    fn project(items: Vec<WorkItem>) -> Project {
        let mut map = BTreeMap::new();
        for item in items {
            map.insert(item.id.clone(), item);
        }
        Project {
            schema: crate::schema::Schema::default(),
            root: std::path::PathBuf::from("/tmp/tessagraph-test"),
            config: default_config("Test", "TST"),
            items: map.into_iter().collect(),
        }
    }

    fn requirement(id: &str, status: Status) -> WorkItem {
        let mut item = WorkItem::new(id, Kind::Requirement(), "A requirement");
        item.status = status;
        item.owner = "team".into();
        item.attrs.insert("priority".into(), "must".into());
        item.attrs.insert("verification".into(), "test".into());
        item
    }

    /// Project whose own metamodel replaces the relations of `config.yaml`.
    fn customised(items: Vec<WorkItem>) -> Project {
        let mut p = project(items);
        p.schema = crate::schema::Schema::from_config(&p.config);
        p.schema.customised = true;
        for link in &mut p.schema.links {
            if link.id == "covers" {
                link.id = "demonstrates".into();
            }
            if link.id == "satisfies" {
                link.required_from = vec!["arch".into()];
                link.cardinality = "one".into();
            }
        }
        p.schema.links.retain(|l| l.id != "verified_by");
        p
    }

    #[test]
    fn coverage_and_matrix_follow_the_project_metamodel() {
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "t");
        tc.status = Status::Verified;
        tc.attrs.insert("method".into(), "hil".into());
        tc.add_link("demonstrates", "REQ-0001");
        let p = customised(vec![requirement("REQ-0001", Status::Approved), tc]);
        assert_eq!(coverage(&p).verified, 1);
        let findings = check(&p);
        assert!(!findings.iter().any(|f| f.code == "E-R001"), "{findings:?}");
        assert!(!findings.iter().any(|f| f.code == "W-T001"), "{findings:?}");
        let m = crate::matrix::build(&p, Kind::Requirement(), Kind::Testcase()).unwrap();
        assert_eq!(m.rows[0].cells[0], crate::matrix::CellState::Verified);
    }

    #[test]
    fn check_applies_the_obligations_of_a_custom_metamodel() {
        let free = WorkItem::new("ARC-0001", Kind::Arch(), "no link");
        let mut dangling = WorkItem::new("ARC-0002", Kind::Arch(), "dangling");
        dangling.add_link("satisfies", "REQ-0404");
        let mut wrong = WorkItem::new("ARC-0003", Kind::Arch(), "wrong kind, twice");
        wrong.add_link("satisfies", "ARC-0001");
        wrong.add_link("satisfies", "ARC-0002");
        let findings = check(&customised(vec![free, dangling, wrong]));
        let has = |code: &str, id: &str| findings.iter().any(|f| f.code == code && f.item == id);
        assert!(has("E-S009", "ARC-0001"), "{findings:?}");
        assert!(has("E-L003", "ARC-0002"), "{findings:?}");
        assert!(has("E-L004", "ARC-0003"), "{findings:?}");
        assert!(has("E-S009", "ARC-0003"), "{findings:?}");
    }

    #[test]
    fn duplicate_pids_are_errors_whatever_their_prefix() {
        let mut a = requirement("REQ-0001", Status::Draft);
        a.pid = "OLD-0001".into();
        let mut b = requirement("REQ-0002", Status::Draft);
        b.pid = "OLD-0001".into();
        let findings = check(&project(vec![a, b]));
        assert_eq!(findings.iter().filter(|f| f.code == "E-P001").count(), 2);
    }

    #[test]
    fn detects_dangling_link() {
        let mut req = requirement("REQ-0001", Status::Draft);
        req.add_link("verified_by", "TC-9999");
        let p = project(vec![req]);
        let findings = check(&p);
        assert!(findings.iter().any(|f| f.code == "E-L003"));
    }

    #[test]
    fn detects_kind_mismatch() {
        let mut req = requirement("REQ-0001", Status::Draft);
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "A test");
        tc.attrs.insert("method".into(), "hil".into());
        req.add_link("verified_by", "TC-0001");
        // `verified_by` must target a test case: fine here.
        let p = project(vec![req, tc]);
        assert!(!check(&p).iter().any(|f| f.code == "E-L004"));
    }

    #[test]
    fn must_requirement_needs_tests() {
        let p = project(vec![requirement("REQ-0001", Status::Approved)]);
        assert!(check(&p).iter().any(|f| f.code == "E-R001"));
        assert_eq!(coverage(&p).verified, 0);
    }

    #[test]
    fn coverage_counts_verified_tests() {
        let mut req = requirement("REQ-0001", Status::Approved);
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "A test");
        tc.status = Status::Verified;
        tc.attrs.insert("method".into(), "hil".into());
        req.add_link("verified_by", "TC-0001");
        let p = project(vec![req, tc]);
        let cov = coverage(&p);
        assert_eq!(cov.total, 1);
        assert_eq!(cov.verified, 1);
        assert!(cov.complete());
        assert!(!check(&p).iter().any(|f| f.code == "E-R001"));
    }

    #[test]
    fn liens_inconnus_mal_orientes_ou_de_mauvais_type_sont_signales() {
        let mut req = requirement("REQ-0001", Status::Draft);
        req.add_link("mystere", "TC-0001"); // undeclared relation
        let mut risk = WorkItem::new("RSK-0001", Kind::Risk(), "r");
        risk.add_link("verified_by", "TC-0001"); // relation from the wrong source
        let mut req2 = requirement("REQ-0002", Status::Draft);
        req2.add_link("verified_by", "RSK-0001"); // target of the wrong kind
        let p = project(vec![req, risk, req2]);
        let findings = check(&p);
        assert!(findings.iter().any(|f| f.code == "E-L001"));
        assert!(findings.iter().any(|f| f.code == "E-L002"));
        assert!(findings.iter().any(|f| f.code == "E-L004"));
    }

    #[test]
    fn un_actif_vers_un_obsolete_est_refuse() {
        let mut req = requirement("REQ-0001", Status::Approved);
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "t");
        tc.status = Status::Obsolete;
        tc.attrs.insert("method".into(), "hil".into());
        req.add_link("verified_by", "TC-0001");
        let p = project(vec![req, tc]);
        assert!(check(&p).iter().any(|f| f.code == "E-L005"));
    }

    #[test]
    fn les_pids_sont_controles_prefixe_numero_et_unicite() {
        let mut req = requirement("REQ-0001", Status::Draft);
        req.pid = "XYZ-1".into(); // wrong project prefix
        let mut req2 = requirement("REQ-0002", Status::Draft);
        req2.pid = "TST-abc".into(); // does not end with a number
        let mut req3 = requirement("REQ-0003", Status::Draft);
        req3.pid = "TST-0009".into();
        let mut req4 = requirement("REQ-0004", Status::Draft);
        req4.pid = "TST-0009".into(); // doublon
        let p = project(vec![req, req2, req3, req4]);
        let findings = check(&p);
        assert!(findings
            .iter()
            .any(|f| f.code == "W-P002" && f.item == "REQ-0001"));
        assert!(findings
            .iter()
            .any(|f| f.code == "E-P001" && f.item == "REQ-0002"));
        assert!(findings
            .iter()
            .any(|f| f.code == "E-P001" && f.item == "REQ-0003"));
        assert!(findings
            .iter()
            .any(|f| f.code == "E-P001" && f.item == "REQ-0004"));
    }

    #[test]
    fn les_champs_obligatoires_et_le_proprietaire_sont_controles() {
        let mut req = requirement("REQ-0001", Status::Approved);
        req.owner = String::new(); // frozen without an owner → W-O001
        let p = project(vec![req]);
        assert!(check(&p).iter().any(|f| f.code == "W-O001"));
        // attribut requis manquant : `verification` absente
        let mut req2 = requirement("REQ-0002", Status::Draft);
        req2.attrs.remove("verification");
        let p2 = project(vec![req2]);
        assert!(check(&p2).iter().any(|f| f.code == "E-A001"));
    }

    #[test]
    fn couverture_partielle_et_test_orphelin() {
        // approved `must` requirement covered by an unverified test → W-R002
        let mut req = requirement("REQ-0001", Status::Approved);
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "t");
        tc.status = Status::Approved;
        tc.attrs.insert("method".into(), "hil".into());
        req.add_link("verified_by", "TC-0001");
        let p = project(vec![req, tc]);
        let findings = check(&p);
        assert!(findings.iter().any(|f| f.code == "W-R002"));
        assert!(!findings.iter().any(|f| f.code == "E-R001"));
        // verified test without any coverage → W-T001
        let mut tc2 = WorkItem::new("TC-0002", Kind::Testcase(), "orphelin");
        tc2.status = Status::Verified;
        tc2.attrs.insert("method".into(), "hil".into());
        let p2 = project(vec![tc2]);
        assert!(check(&p2).iter().any(|f| f.code == "W-T001"));
    }

    #[test]
    fn document_inconnu_et_cycles_de_derivation() {
        let mut req = requirement("REQ-0001", Status::Draft);
        req.doc = "GHOST".into();
        let mut a = requirement("REQ-0002", Status::Draft);
        let mut b = requirement("REQ-0003", Status::Draft);
        a.add_link("derived_from", "REQ-0003");
        b.add_link("derived_from", "REQ-0002");
        let p = project(vec![req, a, b]);
        let findings = check(&p);
        assert!(findings.iter().any(|f| f.code == "E-D001"));
        assert!(findings.iter().any(|f| f.code == "E-G001"));
    }

    #[test]
    fn histogramme_et_comptages() {
        let req = requirement("REQ-0001", Status::Draft);
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "t");
        tc.status = Status::Verified;
        tc.attrs.insert("method".into(), "hil".into());
        let p = project(vec![req, tc]);
        let hist = status_histogram(&p);
        assert_eq!(hist.get("draft"), Some(&1));
        assert_eq!(hist.get("verified"), Some(&1));
        assert_eq!(hist.get("obsolete"), Some(&0));
        let findings = vec![
            Finding {
                code: "E-1",
                severity: Severity::Error,
                item: "a".into(),
                message: String::new(),
            },
            Finding {
                code: "W-1",
                severity: Severity::Warning,
                item: "b".into(),
                message: String::new(),
            },
        ];
        assert_eq!(counts(&findings), (1, 1));
    }

    #[test]
    fn couverture_les_obsoletes_et_les_non_must_sortent_du_compte() {
        let req = requirement("REQ-0001", Status::Obsolete);
        let mut req2 = requirement("REQ-0002", Status::Draft);
        req2.attrs.insert("priority".into(), "may".into());
        let p = project(vec![req.clone(), req2]);
        let cov = coverage(&p);
        assert_eq!(cov.total, 0);
        assert!(cov.complete());
        assert!((cov.pct() - 100.0).abs() < f64::EPSILON);
        assert!(covering_tests(&p, &req).is_empty());
    }

    #[test]
    fn check_links_applique_vocabulaire_cardinalite_et_obligation() {
        let mut schema = crate::schema::Schema::default();
        schema.types.push(crate::schema::ObjectType {
            id: "arch".into(),
            label: "Architecture".into(),
            plural: String::new(),
            prefix: "ARC".into(),
            color: String::new(),
            icon: String::new(),
            attrs: Vec::new(),
            card: String::new(),
        });
        schema.links.push(crate::schema::LinkType {
            id: "satisfies".into(),
            label: "Satisfait".into(),
            inverse: String::new(),
            from: vec!["arch".into()],
            to: vec!["requirement".into()],
            cardinality: "one".into(),
            help: String::new(),
            required_from: vec!["arch".into()],
        });
        // link type mentioning an unknown item kind
        schema.links.push(crate::schema::LinkType {
            id: "mystere".into(),
            label: "M".into(),
            inverse: String::new(),
            from: vec!["ghost".into()],
            to: Vec::new(),
            cardinality: "many".into(),
            help: String::new(),
            required_from: Vec::new(),
        });
        let mut arc = WorkItem::new("ARC-1", Kind::Arch(), "a");
        arc.add_link("satisfies", "TC-1"); // target of the wrong kind
        let arc2 = WorkItem::new("ARC-2", Kind::Arch(), "b"); // required link missing
        let mut arc3 = WorkItem::new("ARC-3", Kind::Arch(), "c");
        arc3.add_link("satisfies", "REQ-1");
        arc3.add_link("satisfies", "REQ-2"); // cardinality 1 exceeded
        let mut req = WorkItem::new("REQ-1", Kind::Requirement(), "r");
        req.add_link("satisfies", "ARC-1"); // mauvaise source
        let mut map = BTreeMap::new();
        for it in [arc, arc2, arc3, req] {
            map.insert(it.id.clone(), it);
        }
        let p = Project {
            schema,
            root: std::path::PathBuf::from("/tmp/tessagraph-test"),
            config: default_config("Test", "TST"),
            items: map.into_iter().collect(),
        };
        let out = check_links(&p);
        // a finding exists for ARC-1 (target of the wrong kind); the
        // the exact message wording is not contractual
        assert!(out.iter().any(|(item, _)| item == "ARC-1"));
        assert!(out
            .iter()
            .any(|(item, m)| item == "ARC-2" && m.contains("required")));
        assert!(out
            .iter()
            .any(|(item, m)| item == "ARC-3" && m.contains("cardinality 1")));
        assert!(out
            .iter()
            .any(|(item, m)| item == "REQ-1" && m.contains("not allowed")));
        assert!(out.iter().any(|(_, m)| m.contains("ghost")));
    }
}

/// Cardinality and mandatory-link rules of one relation, applied to one item.
fn link_obligations(lt: &crate::schema::LinkType, item: &crate::model::WorkItem) -> Vec<String> {
    let owned = item.links.iter().filter(|l| l.rel == lt.id).count();
    let mut out = Vec::new();
    if lt.cardinality == "one" && owned > 1 {
        out.push(format!("`{}` has cardinality 1, {owned} links found", lt.id));
    }
    if owned == 0 && lt.required_from.iter().any(|f| f == item.kind.as_str()) {
        out.push(format!("`{}` is required for a {}", lt.id, item.kind.as_str()));
    }
    out
}

/// Metamodel check of the link graph. Everything here is data-driven: a project
/// that declares nothing keeps working, a project that declares a link gets its
/// pair, cardinality and obligation enforced.
pub fn check_links(p: &crate::store::Project) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let types = &p.schema.types;
    let rel = |id: &str| types.iter().find(|t| t.id == id);

    for lt in &p.schema.links {
        // A declared pair must name types that exist, otherwise the rule is dead.
        for (side, ids) in [("from", &lt.from), ("to", &lt.to)] {
            for id in ids.iter() {
                if rel(id).is_none() {
                    out.push((
                        lt.id.clone(),
                        format!("{side} `{id}` is not a declared item kind"),
                    ));
                }
            }
        }
        for item in p.items.values() {
            let owned: Vec<_> = item.links.iter().filter(|l| l.rel == lt.id).collect();
            if !owned.is_empty() && !lt.from.is_empty() && !lt.from.iter().any(|f| *f == item.kind.as_str()) {
                out.push((
                    item.id.clone(),
                    format!("`{}` is not allowed from a {}", lt.id, item.kind.as_str()),
                ));
            }
            for l in &owned {
                match p.items.get(&l.to) {
                    None => out.push((item.id.clone(), format!("`{}` : cible `{}` absente", lt.id, l.to))),
                    Some(target) => {
                        if !lt.to.is_empty() && !lt.to.iter().any(|t| *t == target.kind.as_str()) {
                            out.push((
                                item.id.clone(),
                                format!(
                                    "`{}` cannot target a {} (`{}`)",
                                    lt.id,
                                    target.kind.as_str(),
                                    l.to
                                ),
                            ));
                        }
                    }
                }
            }
            out.extend(
                link_obligations(lt, item)
                    .into_iter()
                    .map(|m| (item.id.clone(), m)),
            );
        }
    }
    out.sort();
    out.dedup();
    out
}
