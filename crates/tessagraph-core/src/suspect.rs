//! Polarion-style suspicion: an artefact is *suspect* when something it relies
//! on has moved underneath it. Polarion flags a link as suspect when the target
//! is modified after the link was accepted; we derive the same signal from the
//! data we actually version — execution records and link targets.
//!
//! Three rules:
//!   1. a test case whose last execution in the journal failed makes every
//!      requirement it covers suspect — the evidence no longer supports the claim;
//!   2. a link pointing at a missing or obsolete artefact makes the source suspect;
//!   3. a link whose target no longer has the content that was accepted makes the
//!      source suspect, until somebody accepts the new content.
//!
//! The third compares contents, never dates: a link keeps the digest of what its
//! target said when it was made (`model::Accepted`), in the file of its source.
//! The answer is therefore the same after a `git clone`, a restored backup or a
//! checkout. A link without that record can be neither cleared nor blamed: it is
//! counted apart (`unrecorded`), so that nobody reads silence as a clean result.
//!
//! Suspicion never blocks anything: it is a review flag, exactly like Polarion's.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::model::{Accepted, Link, Status, WorkItem};
use crate::store::Project;

#[derive(Debug, Clone)]
pub struct Suspect {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub reasons: Vec<String>,
}

/// What a link is worth today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    /// The target still says what was accepted.
    Accepted,
    /// It says something else.
    Changed,
    /// Nobody recorded what was accepted.
    Unrecorded,
    Missing,
    Obsolete,
}

impl LinkState {
    pub fn as_str(self) -> &'static str {
        match self {
            LinkState::Accepted => "accepted",
            LinkState::Changed => "changed",
            LinkState::Unrecorded => "unrecorded",
            LinkState::Missing => "missing",
            LinkState::Obsolete => "obsolete",
        }
    }
}

/// Reads each target once, however many links lead to it.
struct Targets<'a> {
    project: &'a Project,
    digests: HashMap<&'a str, [u8; 48]>,
}

impl<'a> Targets<'a> {
    fn new(project: &'a Project) -> Self {
        Self {
            project,
            digests: HashMap::new(),
        }
    }

    fn state(&mut self, link: &'a Link) -> LinkState {
        let Some(target) = self.project.items.get(&link.to) else {
            return LinkState::Missing;
        };
        if target.status == Status::Obsolete {
            return LinkState::Obsolete;
        }
        let Some(accepted) = link.accepted else {
            return LinkState::Unrecorded;
        };
        let digest = self
            .digests
            .entry(link.to.as_str())
            .or_insert_with(|| target.content_digest());
        if *digest == accepted.digest {
            LinkState::Accepted
        } else {
            LinkState::Changed
        }
    }
}

pub fn link_state(p: &Project, link: &Link) -> LinkState {
    Targets::new(p).state(link)
}

/// Links whose accepted content is unknown: those of item files, which
/// `accept` can record, and those of `tables/`, which have no place for it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unrecorded {
    pub files: usize,
    pub tables: usize,
}

pub fn unrecorded(p: &Project) -> Unrecorded {
    let mut count = Unrecorded::default();
    for item in p.items.values().filter(|i| i.status != Status::Obsolete) {
        // Only links that lead somewhere: the others are suspect already.
        let open = |l: &&Link| {
            l.accepted.is_none() && p.items.get(&l.to).is_some_and(|t| t.status != Status::Obsolete)
        };
        let links = item.links.iter().filter(open).count();
        if item.table {
            count.tables += links;
        } else {
            count.files += links;
        }
    }
    count
}

/// Accept the present content of the targets of `item`, for the links that
/// `chosen` keeps. Returns how many links this changes.
pub fn accept(p: &Project, item: &mut WorkItem, chosen: impl Fn(&Link) -> bool) -> usize {
    let mut changed = 0;
    for link in item.links.iter_mut().filter(|l| chosen(l)) {
        let Some(target) = p.items.get(&link.to) else {
            continue;
        };
        let now = Accepted::of(target);
        if link.accepted.is_none_or(|old| old.digest != now.digest) {
            link.accepted = Some(now);
            changed += 1;
        }
    }
    changed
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
    let runs = latest_runs(p);
    let mut targets = Targets::new(p);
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

        // Earlier runs of a case report on what it said then: only the last one
        // has to match what it says now.
        let superseded = |l: &Link| {
            item.kind.as_str() == "testrun"
                && l.rel == "executes"
                && runs.get(&l.to).is_some_and(|run| run.id != item.id)
        };
        for l in &item.links {
            match targets.state(l) {
                LinkState::Missing => reasons.push(format!("missing target: {} ({})", l.to, l.rel)),
                LinkState::Obsolete => reasons.push(format!("obsolete target: {} ({})", l.to, l.rel)),
                LinkState::Changed if !superseded(l) => {
                    let revision = l.accepted.map_or(0, |a| a.revision);
                    reasons.push(format!(
                        "target changed since revision {revision} was accepted: {} ({})",
                        l.to, l.rel
                    ));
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

    /// In-memory project: nothing is read from its root.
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

    /// A requirement that relies on a test case, and accepted what it says.
    fn linked() -> Project {
        let mut case = WorkItem::new("TC-0001", Kind::Testcase(), "Case");
        case.body = "Press the pedal.".into();
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Need");
        req.link_to("verified_by", &case);
        projet(vec![req, case])
    }

    fn reasons(p: &Project, id: &str) -> Vec<String> {
        suspect_ids(p).remove(id).unwrap_or_default()
    }

    #[test]
    fn a_target_that_says_something_else_makes_its_source_suspect() {
        type Edit = fn(&mut WorkItem);
        let suspect: [(&str, Edit); 4] = [
            ("title", |t| t.title = "Other".into()),
            ("text", |t| t.body = "Release the pedal.".into()),
            ("attribute", |t| {
                t.attrs.insert("steps".into(), "1".into());
            }),
            ("type", |t| t.kind = Kind::Risk()),
        ];
        for (what, edit) in suspect {
            let mut p = linked();
            assert!(suspects(&p).is_empty());
            // The revision stays the same, as after an edit in a text editor.
            edit(p.items.get_mut("TC-0001").unwrap());
            assert_eq!(
                reasons(&p, "REQ-0001"),
                ["target changed since revision 1 was accepted: TC-0001 (verified_by)"],
                "{what}"
            );
        }
        let harmless: [(&str, Edit); 6] = [
            ("status", |t| t.status = Status::Approved),
            ("revision", |t| t.revision = 9),
            ("owner", |t| t.owner = "zoe".into()),
            ("section", |t| t.section = "4".into()),
            ("order", |t| {
                t.attrs.insert("ord".into(), "7".into());
            }),
            ("line endings and links", |t| {
                t.body = "Press the pedal.\r\n".into();
                t.add_link("covers", "REQ-0001");
            }),
        ];
        for (what, edit) in harmless {
            let mut p = linked();
            edit(p.items.get_mut("TC-0001").unwrap());
            assert!(suspects(&p).is_empty(), "{what}");
        }
    }

    #[test]
    fn only_an_acceptance_clears_the_warning() {
        let mut p = linked();
        let case = p.items.get_mut("TC-0001").unwrap();
        case.body = "Release the pedal.".into();
        case.revision = 2;
        let mut req = p.items.get("REQ-0001").unwrap().clone();
        req.title = "Edited".into();
        p.items.insert(req.id.clone(), req.clone());
        assert_eq!(
            reasons(&p, "REQ-0001").len(),
            1,
            "an edit of the source is not one"
        );

        assert_eq!(accept(&p, &mut req, |l| l.to == "OTHER"), 0);
        assert_eq!(accept(&p, &mut req, |_| true), 1);
        assert_eq!(accept(&p, &mut req, |_| true), 0, "nothing left to accept");
        assert_eq!(req.links[0].accepted.unwrap().revision, 2);
        p.items.insert(req.id.clone(), req);
        assert!(suspects(&p).is_empty());
    }

    #[test]
    fn links_without_a_record_are_counted_not_cleared() {
        let mut p = linked();
        let mut by_hand = WorkItem::new("REQ-0002", Kind::Requirement(), "By hand");
        by_hand.add_link("verified_by", "TC-0001");
        by_hand.add_link("verified_by", "GHOST");
        let mut row = WorkItem::new("REQ-0003", Kind::Requirement(), "Row");
        row.add_link("verified_by", "TC-0001");
        row.table = true;
        for item in [by_hand, row] {
            p.items.insert(item.id.clone(), item);
        }
        assert_eq!(unrecorded(&p), Unrecorded { files: 1, tables: 1 });
        let link = &p.items["REQ-0002"].links[0];
        assert_eq!(link_state(&p, link), LinkState::Unrecorded);
    }

    #[test]
    fn only_the_last_run_has_to_match_the_case() {
        let case = WorkItem::new("TC-0001", Kind::Testcase(), "Case");
        let mut old = run("TR-0001", "2026-01-01", "TC-0001", "passed");
        let mut last = run("TR-0002", "2026-01-02", "TC-0001", "passed");
        old.link_to("executes", &case);
        last.link_to("executes", &case);
        let mut p = projet(vec![case, old, last]);
        p.items.get_mut("TC-0001").unwrap().body = "New steps".into();
        let ids: Vec<String> = suspects(&p).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["TR-0002"]);
    }

    #[test]
    fn the_record_survives_the_file() {
        let p = linked();
        let req = &p.items["REQ-0001"];
        let text = req.to_text().unwrap();
        assert!(text.contains("accepted: r1@sha384-"), "{text}");
        assert_eq!(WorkItem::parse(&text).unwrap().links, req.links);
        for bad in ["r1", "1@sha384-AAAA", "r1@sha256-AAAA", "r1@sha384-00"] {
            assert!(bad.parse::<Accepted>().is_err(), "{bad}");
        }
        // A file of version 0.1.0.
        let old = "---\nid: A-1\nkind: requirement\ntitle: T\nlinks:\n- rel: x\n  to: B-1\n---\n";
        let old = WorkItem::parse(old).unwrap();
        assert_eq!(old.links, [Link::new("x", "B-1")]);
        assert!(!old.to_text().unwrap().contains("accepted"));
    }
}
