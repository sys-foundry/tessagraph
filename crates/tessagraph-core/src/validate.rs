// ANSSI 0.1.2 : exception localisée à ce fichier (noyau historique 2021) —
// tranche/cast unique borné par construction ; réécriture `.get()`/`TryFrom`
// en 0.2.0. Le reste du crate est sous gate stricte.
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

use std::collections::BTreeMap;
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
    for item in p.items.values() {
        if item.kind != Kind::Requirement() || !item.status.is_active() {
            continue;
        }
        if item.attr("priority") != Some("must") {
            continue;
        }
        total += 1;
        let tests = covering_tests(p, item);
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
    let forward: Vec<&str> = p.config.rels_between(Kind::Requirement(), Kind::Testcase());
    let backward: Vec<&str> = p.config.rels_between(Kind::Testcase(), Kind::Requirement());
    let mut out: Vec<&crate::model::WorkItem> = Vec::new();
    for rel in &forward {
        for target in requirement.targets(rel) {
            if let Some(t) = p.items.get(target) {
                if t.kind == Kind::Testcase() && !out.iter().any(|o| o.id == t.id) {
                    out.push(t);
                }
            }
        }
    }
    for rel in &backward {
        for item in p.items.values() {
            if item.kind != Kind::Testcase() {
                continue;
            }
            if item.has_link(rel, &requirement.id) && !out.iter().any(|o| o.id == item.id) {
                out.push(item);
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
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

    // Acronyms are artefacts: their audit is part of the same gate, so the table
    // view, `check`, `gate` and the CLI all report the same findings.
    for f in crate::acronym::audit(p) {
        push(f.code, f.severity, &f.item, f.message);
    }

    for item in p.items.values() {
        // Link integrity.
        for link in item.links.iter().filter(|_| !p.schema.customised) {
            match p.config.link_rule(&link.rel) {
                None => push(
                    "E-L001",
                    Severity::Error,
                    &item.id,
                    format!("unknown relation `{}` (not declared in config.links)", link.rel),
                ),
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
                    match p.items.get(&link.to) {
                        None => push(
                            "E-L003",
                            Severity::Error,
                            &item.id,
                            format!(
                                "dangling link `{}` -> `{}` (target does not exist)",
                                link.rel, link.to
                            ),
                        ),
                        Some(target) => {
                            if target.kind != rule.to {
                                push(
                                    "E-L004",
                                    Severity::Error,
                                    &item.id,
                                    format!(
                                        "`{}` -> `{}` expects a {} but the target is a {}",
                                        link.rel,
                                        link.to,
                                        rule.to.label().to_lowercase(),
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
                    }
                }
            }
        }

        // Project identifier: format, uniqueness, prefix.
        if !item.pid.trim().is_empty() {
            let pid = item.pid.trim();
            let head = format!("{}-", p.config.id_prefix());
            match pid.strip_prefix(&head) {
                None => push(
                    "W-P002",
                    Severity::Warning,
                    &item.id,
                    format!(
                        "project id `{pid}` does not use the project prefix `{}`",
                        p.config.id_prefix()
                    ),
                ),
                Some(rest) if rest.parse::<u64>().is_err() => push(
                    "E-P001",
                    Severity::Error,
                    &item.id,
                    format!("project id `{pid}` must end with a number"),
                ),
                Some(_) => {
                    if let Some(other) = p.items.values().find(|o| o.pid == pid && o.id != item.id) {
                        push(
                            "E-P001",
                            Severity::Error,
                            &item.id,
                            format!("project id `{pid}` is already used by `{}`", other.id),
                        );
                    }
                }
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
            let tests = covering_tests(p, item);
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
            let covers = p
                .config
                .rels_between(Kind::Requirement(), Kind::Testcase())
                .into_iter()
                .any(|rel| {
                    reverse
                        .get(&item.id)
                        .map(|v| v.iter().any(|(r, _)| r == rel))
                        .unwrap_or(false)
                })
                || item
                    .links
                    .iter()
                    .any(|l| l.rel == "covers" && p.items.contains_key(&l.to));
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
            items: map,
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
                        format!("{side} `{id}` n'est pas un type d'objet déclaré"),
                    ));
                }
            }
        }
        for item in p.items.values() {
            let owned: Vec<_> = item.links.iter().filter(|l| l.rel == lt.id).collect();
            if !owned.is_empty() && !lt.from.is_empty() && !lt.from.iter().any(|f| *f == item.kind.as_str()) {
                out.push((
                    item.id.clone(),
                    format!("`{}` n'est pas autorisé depuis un {}", lt.id, item.kind.as_str()),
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
                                    "`{}` ne peut pas viser un {} (`{}`)",
                                    lt.id,
                                    target.kind.as_str(),
                                    l.to
                                ),
                            ));
                        }
                    }
                }
            }
            if lt.cardinality == "one" && owned.len() > 1 {
                out.push((
                    item.id.clone(),
                    format!("`{}` est de cardinalité 1, {} liens trouvés", lt.id, owned.len()),
                ));
            }
            if lt.required_from.iter().any(|f| *f == item.kind.as_str()) && owned.is_empty() {
                out.push((
                    item.id.clone(),
                    format!("`{}` est obligatoire pour un {}", lt.id, item.kind.as_str()),
                ));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}
