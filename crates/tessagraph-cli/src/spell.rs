//! spell — reports words found in item bodies that are not in the
//! dictionary. YAML front matter is not scanned. The built-in list covers
//! common English words plus Tessagraph vocabulary; a project teaches its
//! own terms by listing them (one per line) in `.tessagraph/spell.dic`.

use anyhow::Result;
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;

/// Starter dictionary: common English words plus Tessagraph vocabulary.
/// Extend per project with `.tessagraph/spell.dic` (one word per line).
const BASE_WORDS: &str = "a about after all also an and any are as at be because been before being between both but by call called can cannot case change check checked come could create created data date default define defined design details diagram do does done down during each else empty end ensure error errors event every example expect expected false field file files find first fix flow for fold for from full function functions get give given goal graph group has have help here how id if import in include input into is it item items its keep key kind label last layout let like line list log look made main make makes many may mean means might model more most move must name need needs new next no node none nor not now number object of off on one only open or order other our out output over own page part pass per place plan point points print process project projects put read release rendered report req requirement requirements review role route routes srs status section sections sealed should show sign signal signals so some spec specification structure such summary system systems take test tests than that the their them then there these they this those through time title to too tst under until up use used using value values very view was way we well were what when where which while who why will with within without would you your";

fn strip_front_matter(text: &str) -> &str {
    if text.starts_with("---\n") {
        if let Some((_, body)) = text.split_once("\n---\n") {
            return body;
        }
    }
    text
}

/// Scans `project/items/*.md` bodies and reports unknown words, at most
/// `max_report` lines written; returns the total unknown-word count.
pub fn run(project: &Path, out: &mut impl Write, max_report: usize) -> Result<usize> {
    let mut dict: HashSet<String> = BASE_WORDS
        .split_whitespace()
        .map(|w| w.to_ascii_lowercase())
        .collect();
    let dic = project.join(".tessagraph").join("spell.dic");
    if let Ok(content) = std::fs::read_to_string(&dic) {
        for line in content.lines() {
            let word = line.trim();
            if !word.is_empty() {
                dict.insert(word.to_ascii_lowercase());
            }
        }
    }
    let items = project.join("items");
    if !items.is_dir() {
        return Ok(0);
    }
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(&items)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    paths.sort();
    let mut total = 0usize;
    let mut reported = 0usize;
    for path in paths {
        let text = std::fs::read_to_string(&path)?;
        let body = strip_front_matter(&text);
        let rel = path.strip_prefix(project).unwrap_or(&path).display();
        for raw in body.split(|c: char| !(c.is_ascii_alphabetic() || c == '\'')) {
            let word = raw.trim_matches('\'');
            if word.len() < 2 {
                continue;
            }
            let lower = word.to_ascii_lowercase();
            if dict.contains(&lower) {
                continue;
            }
            total = total.saturating_add(1);
            if reported < max_report {
                writeln!(out, "{rel}: {word}")?;
                reported = reported.saturating_add(1);
            }
        }
    }
    Ok(total)
}
