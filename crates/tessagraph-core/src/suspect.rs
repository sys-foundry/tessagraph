//! Polarion-style suspicion: an artefact is *suspect* when something it relies
//! on has moved underneath it. Polarion flags a link as suspect when the target
//! is modified after the link was accepted; we derive the same signal from the
//! data we actually version — execution records and link targets.
//!
//! Two rules today, both conservative (no false positives, some false negatives):
//!   1. a test case whose last execution in the journal failed makes every
//!      requirement it covers suspect — the evidence no longer supports the claim;
//!   2. a link pointing at a missing or obsolete artefact makes the source suspect.
//!
//! Suspicion never blocks anything: it is a review flag, exactly like Polarion's.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Status, WorkItem};

/// Date of the last write to an item's file, as a civil date. Used to detect a
/// link that predates a change to its target — Polarion's "suspect link".
fn modified_day(p: &Project, id: &str) -> Option<String> {
    let meta = std::fs::metadata(p.item_path(id)).ok()?;
    let t = meta.modified().ok()?;
    let secs = i64::try_from(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs()).ok()?;
    let days = secs / 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    Some(format!("{y:04}-{m:02}-{d:02}"))
}
use crate::store::Project;

#[derive(Debug, Clone)]
pub struct Suspect {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub reasons: Vec<String>,
}

/// Seconds since the epoch, then the digits of the fraction, of an ISO 8601 date, with an optional time and
/// offset (`2026-01-02`, `2026-01-01T23:30:00Z`, `2026-01-02T00:00:00+02:00`).
/// Without an offset the time is taken as UTC.
fn instant(text: &str) -> Option<(i64, String)> {
    let text = text.trim();
    let date = text.get(..10).filter(|d| crate::schema::is_iso_date(d))?;
    let mut ymd = date.split('-').filter_map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (ymd.next()?, ymd.next()?, ymd.next()?);
    // Days from civil (Howard Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;

    let rest = text.get(10..)?;
    if rest.is_empty() {
        return Some((days * 86_400, String::new()));
    }
    let time = rest.strip_prefix(['T', 't', ' '])?;
    let (clock, offset) = if let Some(clock) = time.strip_suffix(['Z', 'z']) {
        (clock, 0)
    } else if let Some(at) = time.rfind(['+', '-']) {
        let (clock, zone) = time.split_at(at);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let digits: String = zone.chars().filter(char::is_ascii_digit).collect();
        let hours = digits.get(..2)?.parse::<i64>().ok()?;
        let minutes = digits.get(2..4).map_or(Some(0), |m| m.parse::<i64>().ok())?;
        (clock, sign * (hours * 3600 + minutes * 60))
    } else {
        (time, 0)
    };
    let mut hms = clock.split(':');
    let hours = hms.next()?.parse::<i64>().ok()?;
    let minutes = hms.next()?.parse::<i64>().ok()?;
    let (seconds, fraction) = match hms.next() {
        Some(s) => {
            let (whole, fraction) = s.split_once(['.', ',']).unwrap_or((s, "0"));
            if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            // Without its last zeros, a fraction sorts as text, whatever its length.
            (whole.parse::<i64>().ok()?, fraction.trim_end_matches('0'))
        }
        None => (0, ""),
    };
    let valid = (0..24).contains(&hours) && (0..60).contains(&minutes) && (0..=60).contains(&seconds);
    if !valid {
        return None;
    }
    let at = days * 86_400 + hours * 3600 + minutes * 60 + seconds - offset;
    Some((at, fraction.to_string()))
}

/// Order of a run in the journal: its instant, then its number — `TR-10000`
/// comes after `TR-9999` when both carry the same date.
fn run_order(run: &WorkItem) -> (Option<(i64, String)>, String, u64) {
    let date = run.attrs.get("executed_at").cloned().unwrap_or_default();
    let number = run.id.rsplit('-').next().and_then(|n| n.parse().ok());
    match instant(&date) {
        Some(at) => (Some(at), String::new(), number.unwrap_or(0)),
        None => (None, date, number.unwrap_or(0)),
    }
}

/// Latest run of each test case, from the execution journal.
pub fn latest_runs(p: &Project) -> BTreeMap<String, &WorkItem> {
    let mut runs: Vec<&WorkItem> = p
        .items
        .values()
        .filter(|i| i.kind.as_str() == "testrun")
        .collect();
    runs.sort_by_cached_key(|run| run_order(run));
    // Oldest first: the last one written is the latest.
    runs.iter()
        .flat_map(|run| {
            run.links
                .iter()
                .filter(|l| l.rel == "executes")
                .map(|l| (l.to.clone(), *run))
        })
        .collect()
}

/// Date and verdict of the latest run of each test case.
pub fn latest_verdicts(p: &Project) -> BTreeMap<String, (String, String)> {
    let attr = |run: &WorkItem, key: &str| run.attrs.get(key).cloned().unwrap_or_default();
    latest_runs(p)
        .into_iter()
        .map(|(case, run)| (case, (attr(run, "executed_at"), attr(run, "verdict"))))
        .collect()
}

fn failed_cases(p: &Project) -> BTreeMap<String, String> {
    latest_verdicts(p)
        .into_iter()
        .filter(|(_, (_, v))| v == "failed")
        .map(|(k, (date, _))| (k, date))
        .collect()
}

/// Requirements reached from a failing test case, with the case that broke them.
fn propagated(p: &Project, failed: &BTreeMap<String, String>) -> BTreeMap<String, BTreeSet<String>> {
    // The relations of the project's own metamodel count as proof too.
    let proves = |from: &WorkItem, link: &crate::model::Link| {
        p.items
            .get(&link.to)
            .is_some_and(|to| p.proof_rels(from.kind, to.kind).contains(&link.rel.as_str()))
    };
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let reverse = crate::graph::reverse_index(p);
    for case_id in failed.keys() {
        let Some(case) = p.items.get(case_id) else {
            continue;
        };
        for l in &case.links {
            if ["covers", "verified_by", "satisfies"].contains(&l.rel.as_str()) || proves(case, l) {
                out.entry(l.to.clone()).or_default().insert(case_id.clone());
            }
        }
        // The requirement may hold the link instead of the test case.
        let sources = reverse.get(case_id).into_iter().flatten();
        for other in sources.filter_map(|(_, id)| p.items.get(id)) {
            // A run reports on its case, it does not rest on it.
            if other.id == *case_id || other.kind.as_str() == "testrun" {
                continue;
            }
            if other.links.iter().any(|l| {
                l.to == *case_id && (l.rel == "verified_by" || l.rel == "covers" || proves(other, l))
            }) {
                out.entry(other.id.clone()).or_default().insert(case_id.clone());
            }
        }
    }
    out
}

pub fn suspects(p: &Project) -> Vec<Suspect> {
    let failed = failed_cases(p);
    let propagated = propagated(p, &failed);
    let mut out: Vec<Suspect> = Vec::new();

    for item in p.items.values() {
        if item.status == Status::Obsolete {
            continue;
        }
        let mut reasons: Vec<String> = Vec::new();

        if let Some(cases) = propagated.get(&item.id) {
            let mut list: Vec<String> = cases.iter().cloned().collect();
            list.sort();
            reasons.push(format!("failing proof: {}", list.join(", ")));
        }

        // A target written after its source means the evidence moved under the
        // claim. File mtimes are a proxy for link creation time: we do not
        // timestamp links, so a link added *after* an edit stays silent.
        let own_day = modified_day(p, &item.id);
        for l in &item.links {
            if let (Some(own), Some(target_day)) = (own_day.as_deref(), modified_day(p, &l.to).as_deref()) {
                if target_day > own {
                    reasons.push(format!("target modified after the source: {} ({})", l.to, l.rel));
                }
            }
            match p.items.get(&l.to) {
                None => reasons.push(format!("missing target: {} ({})", l.to, l.rel)),
                Some(t) if t.status == Status::Obsolete => {
                    reasons.push(format!("obsolete target: {} ({})", l.to, l.rel))
                }
                _ => {}
            }
        }

        // A test case that fails is itself suspect for review.
        if let Some(date) = failed.get(&item.id) {
            reasons.push(format!("last run failed ({date})"));
        }

        reasons.sort();
        reasons.dedup();
        if !reasons.is_empty() {
            out.push(Suspect {
                id: item.id.clone(),
                kind: item.kind.as_str().to_string(),
                title: item.title.clone(),
                reasons,
            });
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Ids only — what the renderer and the API need for a badge.
pub fn suspect_ids(p: &Project) -> BTreeMap<String, Vec<String>> {
    suspects(p).into_iter().map(|s| (s.id, s.reasons)).collect()
}

pub fn reason_for(map: &BTreeMap<String, Vec<String>>, item: &WorkItem) -> Vec<String> {
    map.get(&item.id).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use crate::model::Kind;

    /// In-memory project with a fileless root: `modified_day` finds
    /// no mtime, so the "target modified after the source" detection
    /// stays silent and the tests depend on no clock.
    fn projet(items: Vec<WorkItem>) -> Project {
        let mut map = BTreeMap::new();
        for item in items {
            map.insert(item.id.clone(), item);
        }
        Project {
            schema: crate::schema::Schema::default(),
            root: std::env::temp_dir().join("tsg-suspect-tests"),
            config: default_config("Test", "TST"),
            items: map.into_iter().collect(),
        }
    }

    fn run(id: &str, date: &str, cas: &str, verdict: &str) -> WorkItem {
        let mut r = WorkItem::new(id, Kind::new("testrun"), "Campagne");
        r.attrs.insert("executed_at".into(), date.into());
        r.attrs.insert("verdict".into(), verdict.into());
        r.add_link("executes", cas);
        r
    }

    #[test]
    fn a_failure_follows_the_relations_of_the_project() {
        let mut case = WorkItem::new("TC-0001", Kind::Testcase(), "Case");
        case.add_link("demonstrates", "REQ-0001");
        let mut p = projet(vec![
            WorkItem::new("REQ-0001", Kind::Requirement(), "Need"),
            case,
            run("TR-0001", "2026-01-01", "TC-0001", "failed"),
        ]);
        let failing = |p: &Project| {
            suspects(p)
                .iter()
                .any(|s| s.id == "REQ-0001" && s.reasons.iter().any(|r| r.contains("TC-0001")))
        };
        assert!(!failing(&p), "an undeclared relation proves nothing");
        let rule = crate::config::LinkRule {
            from: Kind::Testcase(),
            to: Kind::Requirement(),
        };
        p.config.links.insert("demonstrates".into(), rule);
        assert!(failing(&p));
    }

    #[test]
    fn runs_are_ordered_by_instant_then_by_number() {
        let latest = |runs: Vec<WorkItem>| latest_verdicts(&projet(runs))["TC-0001"].1.clone();
        // 23:30 UTC is after midnight at +02:00.
        assert_eq!(
            latest(vec![
                run("TR-0001", "2026-01-01T23:30:00Z", "TC-0001", "failed"),
                run("TR-0002", "2026-01-02T00:00:00+02:00", "TC-0001", "passed"),
            ]),
            "failed"
        );
        assert_eq!(
            latest(vec![
                run("TR-9999", "2026-01-01", "TC-0001", "passed"),
                run("TR-10000", "2026-01-01", "TC-0001", "failed"),
            ]),
            "failed"
        );
        assert_eq!(
            latest(vec![
                run("TR-0001", "2026-01-01T12:00:00.900Z", "TC-0001", "failed"),
                run("TR-0002", "2026-01-01T12:00:00.10Z", "TC-0001", "passed"),
            ]),
            "failed"
        );
        assert_eq!(
            latest(vec![
                run("TR-0001", "2026-01-01T12:00:00.0000000009Z", "TC-0001", "failed"),
                run("TR-0002", "2026-01-01T12:00:00.0000000001Z", "TC-0001", "passed"),
            ]),
            "failed"
        );
        assert_eq!(
            instant("2026-01-01T12:00:00.500"),
            instant("2026-01-01T12:00:00.5Z")
        );
        assert_eq!(instant("2026-01-01T9223372036854775807:00"), None);
        assert_eq!(instant("1970-01-02"), Some((86_400, String::new())));
        assert_eq!(instant("2024-02-29T01:00:00+01:00"), instant("2024-02-29"));
        assert_eq!(instant("yesterday"), None);
        assert_eq!(instant("2026-01-01T99:00"), None);
    }

    #[test]
    fn les_verdicts_prennent_la_derniere_execution() {
        let p = projet(vec![
            run("RUN-0001", "2026-01-01", "TC-0001", "failed"),
            run("RUN-0002", "2026-01-02", "TC-0001", "passed"),
        ]);
        let v = latest_verdicts(&p);
        assert_eq!(
            v.get("TC-0001").map(|(_, verdict)| verdict.as_str()),
            Some("passed")
        );
    }

    #[test]
    fn un_run_sans_lien_executes_n_alimente_rien() {
        let mut r = WorkItem::new("RUN-0001", Kind::new("testrun"), "Campagne");
        r.attrs.insert("executed_at".into(), "2026-01-01".into());
        r.attrs.insert("verdict".into(), "failed".into());
        let p = projet(vec![r]);
        assert!(latest_verdicts(&p).is_empty());
        assert!(suspects(&p).is_empty());
    }

    #[test]
    fn un_test_en_echec_rend_sa_preuve_suspecte() {
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Requirement");
        req.add_link("verified_by", "TC-0001");
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "Test");
        tc.add_link("covers", "REQ-0001");
        let p = projet(vec![req, tc, run("RUN-0001", "2026-01-02", "TC-0001", "failed")]);
        let out = suspects(&p);
        let ids: Vec<String> = out.iter().map(|s| s.id.clone()).collect();
        assert!(ids.contains(&"REQ-0001".to_string()));
        assert!(ids.contains(&"TC-0001".to_string()));
        assert!(!ids.contains(&"RUN-0001".to_string()));
        let req_s = out.iter().find(|s| s.id == "REQ-0001").unwrap();
        assert!(req_s
            .reasons
            .iter()
            .any(|r| r.contains("failing proof") && r.contains("TC-0001")));
        let tc_s = out.iter().find(|s| s.id == "TC-0001").unwrap();
        assert!(tc_s.reasons.iter().any(|r| r.contains("last run failed")));
    }

    #[test]
    fn un_verdict_repare_la_preuve() {
        // same scene, but the last run passes: no suspects left
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Requirement");
        req.add_link("verified_by", "TC-0001");
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "Test");
        tc.add_link("covers", "REQ-0001");
        let p = projet(vec![req, tc, run("RUN-0001", "2026-01-02", "TC-0001", "passed")]);
        assert!(suspects(&p).is_empty());
    }

    #[test]
    fn les_liens_casses_ou_obsoletes_sont_signales() {
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Requirement");
        req.add_link("verified_by", "TC-9999"); // cible absente
        let mut obs = WorkItem::new("ARC-0001", Kind::Arch(), "Vieille archi");
        obs.status = Status::Obsolete;
        let mut req2 = WorkItem::new("REQ-0002", Kind::Requirement(), "Requirement 2");
        req2.add_link("implemented_by", "ARC-0001"); // obsolete target
        let p = projet(vec![req, req2, obs]);
        let out = suspects(&p);
        // the obsolete item is excluded from the report
        assert!(out.iter().all(|s| s.id != "ARC-0001"));
        let req_s = out.iter().find(|s| s.id == "REQ-0001").unwrap();
        assert!(req_s
            .reasons
            .iter()
            .any(|r| r.contains("missing target") && r.contains("TC-9999")));
        let req2_s = out.iter().find(|s| s.id == "REQ-0002").unwrap();
        assert!(req2_s
            .reasons
            .iter()
            .any(|r| r.contains("obsolete target") && r.contains("ARC-0001")));
    }

    #[test]
    fn suspect_ids_et_reason_for_exposent_les_raisons() {
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Requirement");
        req.add_link("verified_by", "GHOST");
        let p = projet(vec![req]);
        let map = suspect_ids(&p);
        assert!(map.contains_key("REQ-0001"));
        let saine = WorkItem::new("REQ-0002", Kind::Requirement(), "Saine");
        assert!(reason_for(&map, &saine).is_empty());
        let fautive = WorkItem::new("REQ-0001", Kind::Requirement(), "Fautive");
        assert_eq!(reason_for(&map, &fautive), map.get("REQ-0001").unwrap().clone());
    }
}
