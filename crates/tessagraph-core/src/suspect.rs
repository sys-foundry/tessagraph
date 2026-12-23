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

/// Latest verdict per test case, from the execution journal.
pub fn latest_verdicts(p: &Project) -> BTreeMap<String, (String, String)> {
    let mut latest: BTreeMap<String, (String, String)> = BTreeMap::new();
    for run in p.items.values().filter(|i| i.kind.as_str() == "testrun") {
        let date = run.attrs.get("executed_at").cloned().unwrap_or_default();
        let verdict = run.attrs.get("verdict").cloned().unwrap_or_default();
        for l in &run.links {
            if l.rel != "executes" {
                continue;
            }
            let e = latest
                .entry(l.to.clone())
                .or_insert_with(|| (String::new(), String::new()));
            if date >= e.0 {
                *e = (date.clone(), verdict.clone());
            }
        }
    }
    latest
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
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for case_id in failed.keys() {
        let Some(case) = p.items.get(case_id) else {
            continue;
        };
        for l in &case.links {
            if l.rel == "covers" || l.rel == "verified_by" || l.rel == "satisfies" {
                out.entry(l.to.clone()).or_default().insert(case_id.clone());
            }
        }
        // The requirement may hold the link instead of the test case.
        for other in p.items.values() {
            if other.id == *case_id {
                continue;
            }
            if other.has_link("verified_by", case_id) || other.has_link("covers", case_id) {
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
            reasons.push(format!("preuve en échec : {}", list.join(", ")));
        }

        // A target written after its source means the evidence moved under the
        // claim. File mtimes are a proxy for link creation time: we do not
        // timestamp links, so a link added *after* an edit stays silent.
        let own_day = modified_day(p, &item.id);
        for l in &item.links {
            if let (Some(own), Some(target_day)) = (own_day.as_deref(), modified_day(p, &l.to).as_deref()) {
                if target_day > own {
                    reasons.push(format!("cible modifiée après la source : {} ({})", l.to, l.rel));
                }
            }
            match p.items.get(&l.to) {
                None => reasons.push(format!("cible absente : {} ({})", l.to, l.rel)),
                Some(t) if t.status == Status::Obsolete => {
                    reasons.push(format!("cible obsolète : {} ({})", l.to, l.rel))
                }
                _ => {}
            }
        }

        // A test case that fails is itself suspect for review.
        if let Some((date, _)) = latest_verdicts(p).get(&item.id) {
            if failed.contains_key(&item.id) {
                reasons.push(format!("dernière exécution en échec ({date})"));
            }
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
