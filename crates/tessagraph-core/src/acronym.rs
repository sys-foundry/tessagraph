// ANSSI 0.1.2: exception scoped to this file (historical 2021 core) —
// numbering slices and casts bounded by construction; rewrite
// `.get()`/`TryFrom` in 0.2.0. The rest of the crate is under strict gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Acronyms: `ABR` items of the repository, expanded at first occurrence,
//! listed automatically at the top of the document, and **audited** like any
//! other quality rule.
//!
//! The principle is that of the rest of Tessagraph: the acronym is an artifact, not a
//! page decoration. It has an identifier, a lifecycle, it is
//! validatable, indexable and traceable. Rendering is only a projection — that
//! is why the mechanism lives here and not in a Typst package.

use crate::model::WorkItem;
use crate::store::Project;
use crate::validate::Severity;

/// A declared acronym (item of kind `acronym`, prefix `ABR`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acronym {
    pub id: String,
    pub short: String,
    pub long: String,
    pub definition: String,
}

impl Acronym {
    /// `attrs.short` holds the acronym, `title` (or `attrs.long`) the expanded form,
    /// the body the definition. Without an acronym the item is ignored at render — `audit`
    /// flags it.
    pub fn from_item(item: &WorkItem) -> Option<Acronym> {
        let short = item
            .attrs
            .get("short")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if short.is_empty() {
            return None;
        }
        let long = item
            .attrs
            .get("long")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| item.title.clone());
        Some(Acronym {
            id: item.id.clone(),
            short,
            long,
            definition: item.body.trim().to_string(),
        })
    }
}

/// Project registry, sorted by acronym (stable order in the document).
pub fn registry(p: &Project) -> Vec<Acronym> {
    let mut out: Vec<Acronym> = p
        .items
        .values()
        .filter(|i| i.kind.as_str() == "acronym")
        .filter_map(Acronym::from_item)
        .collect();
    out.sort_by(|a, b| a.short.cmp(&b.short));
    out.dedup_by(|a, b| a.short == b.short);
    out
}

/// Expands acronyms at their **first** occurrence, once per document.
#[derive(Debug, Clone)]
pub struct Expander {
    regs: Vec<Acronym>,
    seen: std::collections::HashSet<String>,
    order: Vec<String>,
}

impl Expander {
    pub fn new(regs: Vec<Acronym>) -> Expander {
        Expander {
            regs,
            seen: Default::default(),
            order: Default::default(),
        }
    }

    /// Acronyms actually encountered, in order of appearance.
    pub fn used(&self) -> Vec<Acronym> {
        self.order
            .iter()
            .filter_map(|s| self.regs.iter().find(|a| &a.short == s).cloned())
            .collect()
    }

    /// Declared acronyms never used in the processed text.
    pub fn unused(&self) -> Vec<Acronym> {
        self.regs
            .iter()
            .filter(|a| !self.seen.contains(&a.short))
            .cloned()
            .collect()
    }

    /// `Long (ACRONYM)` at first occurrence, unchanged afterwards. Code blocks
    /// and inline code are protected: a `UCM --force` command stays
    /// intacte.
    pub fn expand(&mut self, md: &str) -> String {
        let mut out = String::with_capacity(md.len());
        for (code, text) in segments(md) {
            if code {
                out.push_str(text);
            } else {
                out.push_str(&self.expand_prose(text));
            }
        }
        out
    }

    fn expand_prose(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut token = String::new();
        for ch in text.chars() {
            if ch.is_alphanumeric() || ch == '_' {
                token.push(ch);
            } else {
                if !token.is_empty() {
                    out.push_str(&self.rewrite(&token));
                    token.clear();
                }
                out.push(ch);
            }
        }
        if !token.is_empty() {
            out.push_str(&self.rewrite(&token));
        }
        out
    }

    fn rewrite(&mut self, token: &str) -> String {
        if let Some(a) = self.regs.iter().find(|a| a.short == token) {
            if self.seen.insert(a.short.clone()) {
                self.order.push(a.short.clone());
                return format!("{} ({})", a.long, a.short);
            }
        }
        token.to_string()
    }
}

/// Cut a Markdown text into code (`true`) and prose (`false`), nothing lost.
/// A code span closes on a run of backticks as long as the one that opened it;
/// without one, the backticks are plain text.
fn segments(md: &str) -> Vec<(bool, &str)> {
    let mut out = Vec::new();
    let mut fence = None;
    for line in md.split_inclusive('\n') {
        if let Some(open) = fence {
            if crate::md::fence_closes(line, open) {
                fence = None;
            }
            out.push((true, line));
            continue;
        }
        fence = crate::md::fence_open(line);
        if fence.is_some() {
            out.push((true, line));
            continue;
        }
        let mut rest = line;
        let mut from = 0usize;
        while let Some(at) = rest[from..].find('`').map(|p| p + from) {
            let run = rest[at..].bytes().take_while(|b| *b == b'`').count();
            match closing_run(&rest[at + run..], run) {
                Some(end) => {
                    let end = at + run + end;
                    out.push((false, &rest[..at]));
                    out.push((true, &rest[at..end]));
                    rest = &rest[end..];
                    from = 0;
                }
                None => from = at + run,
            }
        }
        out.push((false, rest));
    }
    out
}

/// End of the first run of exactly `len` backticks.
fn closing_run(text: &str, len: usize) -> Option<usize> {
    let mut at = 0usize;
    while let Some(p) = text[at..].find('`') {
        let start = at + p;
        let run = text[start..].bytes().take_while(|b| *b == b'`').count();
        at = start + run;
        if run == len {
            return Some(at);
        }
    }
    None
}

/// Markdown table of the list, inserted at the top of the document.
pub fn markdown_table(used: &[Acronym]) -> String {
    if used.is_empty() {
        return String::new();
    }
    let mut s = String::from("**List of acronyms used in this document**\n\n");
    s.push_str("| Acronym | Meaning | Definition |\n|---|---|---|\n");
    for a in used {
        let def = a.definition.replace('\n', " ").replace('|', "\\|");
        s.push_str(&format!(
            "| {} | {} | {} |\n",
            a.short,
            a.long.replace('|', "\\|"),
            def
        ));
    }
    s
}

// ---------------------------------------------------------------- audit

/// Audit finding on acronyms (`E-ACR-xx` / `W-ACR-xx`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub item: String,
    pub message: String,
}

/// Does a token look like an acronym? 2 to 5 alphanumeric characters, at least
/// two uppercase letters, at most one lowercase: `UCM`, `PDF`, `4x4`. Rejects `The`,
/// `system`, and thus ordinary prose noise.
pub fn is_sigle(token: &str) -> bool {
    let n = token.chars().count();
    if !(2..=5).contains(&n) {
        return false;
    }
    let upper = token.chars().filter(|c| c.is_uppercase()).count();
    let lower = token.chars().filter(|c| c.is_lowercase()).count();
    upper >= 2 && lower <= 1
}

/// Acronyms present in a text, excluding code blocks and inline code.
pub fn scan(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (_, prose) in segments(text).into_iter().filter(|(code, _)| !code) {
        out.extend(
            prose
                .split(|c: char| !c.is_alphanumeric())
                .filter(|token| is_sigle(token))
                .map(str::to_string),
        );
    }
    out
}

/// Full audit: invalid declarations, contradictory duplicates, acronyms
/// used without declaration, declarations never used.
pub fn audit(p: &Project) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    let declared = registry(p);

    // 1. Malformed declaration.
    for item in p.items.values().filter(|i| i.kind.as_str() == "acronym") {
        let short = item.attrs.get("short").map(|s| s.trim()).unwrap_or("");
        if short.is_empty() {
            findings.push(Finding {
                code: "E-ACR-01",
                severity: Severity::Error,
                item: item.id.clone(),
                message: "acronym without a `short` attribute: it will never be expanded".into(),
            });
        } else if !is_sigle(short) {
            findings.push(Finding {
                code: "E-ACR-01",
                severity: Severity::Error,
                item: item.id.clone(),
                message: format!(
                    "acronym `{short}` invalid: 2 to 5 characters, at least two uppercase letters"
                ),
            });
        }
    }

    // 2. Same acronym, two different expanded forms.
    let mut originals: std::collections::BTreeMap<String, Vec<Acronym>> = Default::default();
    for item in p.items.values().filter(|i| i.kind.as_str() == "acronym") {
        if let Some(a) = Acronym::from_item(item) {
            originals.entry(a.short.clone()).or_default().push(a);
        }
    }
    for (short, list) in originals.iter() {
        let distinct: std::collections::HashSet<&str> = list.iter().map(|a| a.long.as_str()).collect();
        if list.len() > 1 && distinct.len() > 1 {
            findings.push(Finding {
                code: "E-ACR-02",
                severity: Severity::Error,
                item: list[0].id.clone(),
                message: format!(
                    "acronym `{short}` declared {} times with different forms: {}",
                    list.len(),
                    list.iter()
                        .map(|a| a.long.as_str())
                        .collect::<Vec<_>>()
                        .join(" / ")
                ),
            });
        }
    }

    // 3. Acronyms used without declaration, 4. declarations never used.
    let mut counts: std::collections::BTreeMap<String, (usize, Vec<String>)> = Default::default();
    let mut used_declared: std::collections::HashSet<String> = Default::default();
    for item in p.items.values().filter(|i| i.kind.as_str() != "acronym") {
        for sigle in scan(&format!("{}\n{}", item.title, item.body)) {
            if declared.iter().any(|a| a.short == sigle) {
                used_declared.insert(sigle);
                continue;
            }
            let entry = counts.entry(sigle).or_insert((0, Vec::new()));
            entry.0 += 1;
            if !entry.1.contains(&item.id) {
                entry.1.push(item.id.clone());
            }
        }
    }
    for (sigle, (n, items)) in counts {
        if n >= 2 || items.len() >= 2 {
            findings.push(Finding {
                code: "W-ACR-03",
                severity: Severity::Warning,
                item: items[0].clone(),
                message: format!(
                    "acronym `{sigle}` used {n} times without declaration — `tessagraph new acronym \"…\" --attr short={sigle}`"
                ),
            });
        }
    }
    for a in &declared {
        if !used_declared.contains(&a.short) {
            findings.push(Finding {
                code: "W-ACR-04",
                severity: Severity::Warning,
                item: a.id.clone(),
                message: format!("acronym `{}` declared but never used in the repository", a.short),
            });
        }
    }

    findings.sort_by(|a, b| (a.code, &a.item).cmp(&(b.code, &b.item)));
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acr(short: &str, long: &str) -> Acronym {
        Acronym {
            id: format!("ABR-{short}"),
            short: short.into(),
            long: long.into(),
            definition: format!("definition of {short}"),
        }
    }

    fn regs() -> Vec<Acronym> {
        vec![
            acr("UCM", "Engine control unit"),
            acr("ABS", "Anti-lock braking system"),
        ]
    }

    fn temp_project(files: &[(&str, &str)]) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("tessagraph-acr-{nanos}"));
        std::fs::create_dir_all(root.join("items")).expect("items/");
        Project::init(&root, "Test", "TST").expect("init");
        for (id, body) in files {
            std::fs::write(root.join("items").join(format!("{id}.md")), body).expect("write");
        }
        root
    }

    #[test]
    fn code_spans_close_on_the_run_that_opened_them() {
        let cut = |s| {
            segments(s)
                .into_iter()
                .filter(|(c, _)| *c)
                .map(|(_, t)| t)
                .collect::<Vec<_>>()
        };
        assert_eq!(cut("a ``UCM ` x`` b `Y`"), vec!["``UCM ` x``", "`Y`"]);
        assert!(cut("Text `unfinished").is_empty());
        assert_eq!(scan("``UCM`` then PDF"), vec!["PDF"]);
        let mut e = Expander::new(Vec::new());
        for text in ["Text `unfinished", "``a`` b `c", "````\n```\nx\n````\n"] {
            assert_eq!(e.expand(text), text);
        }
    }

    #[test]
    fn developpe_a_la_premiere_occurrence_seulement() {
        let mut e = Expander::new(regs());
        let out = e.expand("The controller UCM drives. Then the UCM goes quiet.");
        assert_eq!(
            out,
            "The controller Engine control unit (UCM) drives. Then the UCM goes quiet."
        );
        assert_eq!(e.used().len(), 1);
    }

    #[test]
    fn respecte_les_mots_qui_contiennent_le_sigle() {
        let mut e = Expander::new(regs());
        let out = e.expand("The UCMX variable and the ABSolute file stay intact.");
        assert_eq!(out, "The UCMX variable and the ABSolute file stay intact.");
        assert!(e.used().is_empty());
    }

    #[test]
    fn protege_les_blocs_de_code_et_le_code_inline() {
        let mut e = Expander::new(regs());
        let md = "Text with `UCM` inline.\n\n```\nUCM in a code block\n```\n\nThen UCM outside.\n";
        let out = e.expand(md);
        assert!(out.contains("`UCM` inline"), "{out}");
        assert!(out.contains("UCM in a code block"), "{out}");
        assert!(out.contains("Engine control unit (UCM) outside"), "{out}");
    }

    #[test]
    fn plusieurs_sigles_et_ordre_d_apparition() {
        let mut e = Expander::new(regs());
        let out = e.expand("The ABS braking then the UCM module, ABS again.");
        assert!(out.starts_with("The Anti-lock braking system (ABS) braking"));
        let used: Vec<String> = e.used().into_iter().map(|a| a.short).collect();
        assert_eq!(used, vec!["ABS".to_string(), "UCM".to_string()]);
        assert!(e.unused().is_empty());
    }

    #[test]
    fn liste_markdown_bien_formee() {
        let mut e = Expander::new(regs());
        e.expand("UCM then ABS");
        let table = markdown_table(&e.used());
        assert!(table.contains("| Acronym | Meaning | Definition |"));
        assert!(table.contains("| UCM | Engine control unit |"));
        assert_eq!(markdown_table(&[]), "");
    }

    #[test]
    fn un_objet_sans_sigle_est_ignore() {
        let mut item = WorkItem::parse(
            "---\nid: ABR-0001\nkind: acronym\ntitle: No acronym\nstatus: draft\nrevision: 1\n---\n\nbody\n",
        )
        .unwrap();
        assert!(Acronym::from_item(&item).is_none());
        item.attrs.insert("short".into(), "SGL".into());
        let a = Acronym::from_item(&item).expect("acronym built");
        assert_eq!(a.long, "No acronym");
    }

    #[test]
    fn scan_reconnait_les_sigles_et_ignore_le_code() {
        let got = scan(
            "The controller UCM drives `UCM --force`.\n```\nABS in a code block\n```\nA normal sentence.",
        );
        assert_eq!(got, vec!["UCM".to_string()], "{got:?}");
    }

    #[test]
    fn scan_ecarte_les_mots_ordinaires() {
        assert!(scan("The system must respond quickly and well.").is_empty());
        assert_eq!(
            scan("A PDF and a UCM"),
            vec!["PDF".to_string(), "UCM".to_string()]
        );
    }

    #[test]
    fn audit_signale_usage_sans_declaration_et_declaration_inutilisee() {
        let root = temp_project(&[
            ("REQ-0001", "---\nid: REQ-0001\nkind: requirement\ntitle: The UCM regulates\nstatus: draft\nrevision: 1\n---\n\nThe UCM acts again. ABS too.\n"),
            ("ABR-0001", "---\nid: ABR-0001\nkind: acronym\ntitle: Acronym never used\nstatus: draft\nrevision: 1\nattrs:\n  short: ZZZ\n---\n\ndead declaration\n"),
        ]);
        let p = Project::load(&root).expect("project");
        let f = audit(&p);
        let codes: Vec<&str> = f.iter().map(|x| x.code).collect();
        assert!(codes.contains(&"W-ACR-03"), "{f:?}");
        assert!(codes.contains(&"W-ACR-04"), "{f:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn audit_refuse_un_sigle_mal_forme_et_un_doublon_contradictoire() {
        let root = temp_project(&[
            ("ABR-0001", "---\nid: ABR-0001\nkind: acronym\ntitle: Bad acronym\nstatus: draft\nrevision: 1\nattrs:\n  short: trop-long\n---\n\n\n"),
            ("ABR-0002", "---\nid: ABR-0002\nkind: acronym\ntitle: First meaning\nstatus: draft\nrevision: 1\nattrs:\n  short: DUP\n---\n\n\n"),
            ("ABR-0003", "---\nid: ABR-0003\nkind: acronym\ntitle: Other meaning\nstatus: draft\nrevision: 1\nattrs:\n  short: DUP\n---\n\n\n"),
        ]);
        let p = Project::load(&root).expect("project");
        let f = audit(&p);
        assert!(f.iter().any(|x| x.code == "E-ACR-01"), "{f:?}");
        assert!(f.iter().any(|x| x.code == "E-ACR-02"), "{f:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
