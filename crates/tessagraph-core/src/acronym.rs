// ANSSI 0.1.2 : exception localisée à ce fichier (noyau historique 2021) —
// tranches et casts de numérotation bornés par construction ; réécriture
// `.get()`/`TryFrom` en 0.2.0. Le reste du crate est sous gate stricte.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Acronymes : objets `ABR` du référentiel, développés à la première occurrence,
//! listés automatiquement en tête du document, et **audités** comme n'importe
//! quelle autre règle de qualité.
//!
//! Le principe est celui du reste d'Tessagraph : l'acronyme est un artefact, pas une
//! décoration de mise en page. Il a un identifiant, un cycle de vie, il est
//! validable, indexable et traçable. Le rendu n'en est qu'une projection — c'est
//! pourquoi le mécanisme vit ici et non dans un paquet Typst.

use crate::model::WorkItem;
use crate::store::Project;
use crate::validate::Severity;

/// Un acronyme déclaré (objet de type `acronym`, préfixe `ABR`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acronym {
    pub id: String,
    pub short: String,
    pub long: String,
    pub definition: String,
}

impl Acronym {
    /// `attrs.short` porte le sigle, `title` (ou `attrs.long`) la forme développée,
    /// le corps la définition. Sans sigle, l'objet est ignoré au rendu — `audit`
    /// le signale.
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

/// Registre du projet, trié par sigle (ordre stable dans le document).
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

/// Développe les sigles à leur **première** occurrence, une fois par document.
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

    /// Acronymes effectivement rencontrés, dans l'ordre d'apparition.
    pub fn used(&self) -> Vec<Acronym> {
        self.order
            .iter()
            .filter_map(|s| self.regs.iter().find(|a| &a.short == s).cloned())
            .collect()
    }

    /// Sigles déclarés jamais employés dans le texte traité.
    pub fn unused(&self) -> Vec<Acronym> {
        self.regs
            .iter()
            .filter(|a| !self.seen.contains(&a.short))
            .cloned()
            .collect()
    }

    /// `Long (SIGLE)` à la première occurrence, inchangé ensuite. Les blocs de
    /// code et le code inline sont protégés : une commande `UCM --force` reste
    /// intacte.
    pub fn expand(&mut self, md: &str) -> String {
        let mut out = String::with_capacity(md.len());
        let mut in_fence = false;
        for line in md.split_inclusive('\n') {
            let t = line.trim_start();
            if t.starts_with("```") || t.starts_with("~~~") {
                in_fence = !in_fence;
                out.push_str(line);
                continue;
            }
            if in_fence {
                out.push_str(line);
                continue;
            }
            let bytes = line.as_bytes();
            let mut start = 0usize;
            let mut k = 0usize;
            while k < bytes.len() {
                if bytes[k] == b'`' {
                    out.push_str(&self.expand_prose(&line[start..k]));
                    let open = k;
                    k += 1;
                    while k < bytes.len() && bytes[k] != b'`' {
                        k += 1;
                    }
                    if k < bytes.len() {
                        k += 1;
                        out.push_str(&line[open..k]);
                        start = k;
                    } else {
                        break;
                    }
                } else {
                    k += 1;
                }
            }
            if start < line.len() {
                out.push_str(&self.expand_prose(&line[start..]));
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

/// Tableau Markdown de la liste, inséré en tête du document.
pub fn markdown_table(used: &[Acronym]) -> String {
    if used.is_empty() {
        return String::new();
    }
    let mut s = String::from("**Liste des acronymes utilisés dans ce document**\n\n");
    s.push_str("| Sigle | Signification | Définition |\n|---|---|---|\n");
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

/// Constat d'audit sur les acronymes (`E-ACR-xx` / `W-ACR-xx`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub item: String,
    pub message: String,
}

/// Un jeton ressemble-t-il à un sigle ? 2 à 5 caractères alphanumériques, au moins
/// deux majuscules, au plus une minuscule : `UCM`, `PDF`, `4x4`. Écarte `Le`,
/// `systeme`, et donc le bruit ordinaire du français.
pub fn is_sigle(token: &str) -> bool {
    let n = token.chars().count();
    if !(2..=5).contains(&n) {
        return false;
    }
    let upper = token.chars().filter(|c| c.is_uppercase()).count();
    let lower = token.chars().filter(|c| c.is_lowercase()).count();
    upper >= 2 && lower <= 1
}

/// Sigles présents dans un texte, hors blocs de code et hors code inline.
pub fn scan(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let mut prose = String::with_capacity(line.len());
        let mut in_code = false;
        for ch in line.chars() {
            if ch == '`' {
                in_code = !in_code;
                continue;
            }
            if !in_code {
                prose.push(ch);
            }
        }
        let mut token = String::new();
        for ch in prose.chars() {
            if ch.is_alphanumeric() {
                token.push(ch);
            } else {
                if is_sigle(&token) {
                    out.push(token.clone());
                }
                token.clear();
            }
        }
        if is_sigle(&token) {
            out.push(token);
        }
    }
    out
}

/// Audit complet : déclarations invalides, doublons contradictoires, sigles
/// employés sans déclaration, déclarations jamais employées.
pub fn audit(p: &Project) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    let declared = registry(p);

    // 1. Déclaration mal formée.
    for item in p.items.values().filter(|i| i.kind.as_str() == "acronym") {
        let short = item.attrs.get("short").map(|s| s.trim()).unwrap_or("");
        if short.is_empty() {
            findings.push(Finding {
                code: "E-ACR-01",
                severity: Severity::Error,
                item: item.id.clone(),
                message: "acronyme sans attribut `short` : il ne sera jamais développé".into(),
            });
        } else if !is_sigle(short) {
            findings.push(Finding {
                code: "E-ACR-01",
                severity: Severity::Error,
                item: item.id.clone(),
                message: format!("sigle `{short}` non conforme : 2 à 5 caractères, au moins deux majuscules"),
            });
        }
    }

    // 2. Même sigle, deux formes développées différentes.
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
                    "sigle `{short}` déclaré {} fois avec des formes différentes : {}",
                    list.len(),
                    list.iter()
                        .map(|a| a.long.as_str())
                        .collect::<Vec<_>>()
                        .join(" / ")
                ),
            });
        }
    }

    // 3. Sigles employés sans déclaration, 4. déclarations jamais employées.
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
                    "sigle `{sigle}` employé {n} fois sans déclaration — `tessagraph new acronym \"…\" --attr short={sigle}`"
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
                message: format!("sigle `{}` déclaré mais jamais employé dans le dépôt", a.short),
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
            definition: format!("définition de {short}"),
        }
    }

    fn regs() -> Vec<Acronym> {
        vec![
            acr("UCM", "Unité de contrôle moteur"),
            acr("ABS", "Antiblocage des roues"),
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
    fn developpe_a_la_premiere_occurrence_seulement() {
        let mut e = Expander::new(regs());
        let out = e.expand("Le calculateur UCM pilote. Ensuite, le UCM se tait.");
        assert_eq!(
            out,
            "Le calculateur Unité de contrôle moteur (UCM) pilote. Ensuite, le UCM se tait."
        );
        assert_eq!(e.used().len(), 1);
    }

    #[test]
    fn respecte_les_mots_qui_contiennent_le_sigle() {
        let mut e = Expander::new(regs());
        let out = e.expand("La variable UCMX et le fichier ABSolu restent intacts.");
        assert_eq!(out, "La variable UCMX et le fichier ABSolu restent intacts.");
        assert!(e.used().is_empty());
    }

    #[test]
    fn protege_les_blocs_de_code_et_le_code_inline() {
        let mut e = Expander::new(regs());
        let md = "Texte avec `UCM` inline.\n\n```\nUCM dans un bloc\n```\n\nPuis UCM dehors.\n";
        let out = e.expand(md);
        assert!(out.contains("`UCM` inline"), "{out}");
        assert!(out.contains("UCM dans un bloc"), "{out}");
        assert!(out.contains("Unité de contrôle moteur (UCM) dehors"), "{out}");
    }

    #[test]
    fn plusieurs_sigles_et_ordre_d_apparition() {
        let mut e = Expander::new(regs());
        let out = e.expand("Le freinage ABS puis le module UCM, encore ABS.");
        assert!(out.starts_with("Le freinage Antiblocage des roues (ABS)"));
        let used: Vec<String> = e.used().into_iter().map(|a| a.short).collect();
        assert_eq!(used, vec!["ABS".to_string(), "UCM".to_string()]);
        assert!(e.unused().is_empty());
    }

    #[test]
    fn liste_markdown_bien_formee() {
        let mut e = Expander::new(regs());
        e.expand("UCM puis ABS");
        let table = markdown_table(&e.used());
        assert!(table.contains("| Sigle | Signification | Définition |"));
        assert!(table.contains("| UCM | Unité de contrôle moteur |"));
        assert_eq!(markdown_table(&[]), "");
    }

    #[test]
    fn un_objet_sans_sigle_est_ignore() {
        let mut item = WorkItem::parse(
            "---\nid: ABR-0001\nkind: acronym\ntitle: Sans sigle\nstatus: draft\nrevision: 1\n---\n\ncorps\n",
        )
        .unwrap();
        assert!(Acronym::from_item(&item).is_none());
        item.attrs.insert("short".into(), "SGL".into());
        let a = Acronym::from_item(&item).expect("acronyme construit");
        assert_eq!(a.long, "Sans sigle");
    }

    #[test]
    fn scan_reconnait_les_sigles_et_ignore_le_code() {
        let got =
            scan("Le calculateur UCM pilote `UCM --force`.\n```\nABS dans du code\n```\nUne phrase normale.");
        assert_eq!(got, vec!["UCM".to_string()], "{got:?}");
    }

    #[test]
    fn scan_ecarte_les_mots_ordinaires() {
        assert!(scan("Le systeme doit repondre vite et bien.").is_empty());
        assert_eq!(
            scan("Un PDF et un UCM"),
            vec!["PDF".to_string(), "UCM".to_string()]
        );
    }

    #[test]
    fn audit_signale_usage_sans_declaration_et_declaration_inutilisee() {
        let root = temp_project(&[
            ("REQ-0001", "---\nid: REQ-0001\nkind: requirement\ntitle: Le UCM regule\nstatus: draft\nrevision: 1\n---\n\nLe UCM agit encore. ABS aussi.\n"),
            ("ABR-0001", "---\nid: ABR-0001\nkind: acronym\ntitle: Sigle jamais employe\nstatus: draft\nrevision: 1\nattrs:\n  short: ZZZ\n---\n\ndeclaration morte\n"),
        ]);
        let p = Project::load(&root).expect("projet");
        let f = audit(&p);
        let codes: Vec<&str> = f.iter().map(|x| x.code).collect();
        assert!(codes.contains(&"W-ACR-03"), "{f:?}");
        assert!(codes.contains(&"W-ACR-04"), "{f:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn audit_refuse_un_sigle_mal_forme_et_un_doublon_contradictoire() {
        let root = temp_project(&[
            ("ABR-0001", "---\nid: ABR-0001\nkind: acronym\ntitle: Mauvais sigle\nstatus: draft\nrevision: 1\nattrs:\n  short: trop-long\n---\n\n\n"),
            ("ABR-0002", "---\nid: ABR-0002\nkind: acronym\ntitle: Premier sens\nstatus: draft\nrevision: 1\nattrs:\n  short: DUP\n---\n\n\n"),
            ("ABR-0003", "---\nid: ABR-0003\nkind: acronym\ntitle: Autre sens\nstatus: draft\nrevision: 1\nattrs:\n  short: DUP\n---\n\n\n"),
        ]);
        let p = Project::load(&root).expect("projet");
        let f = audit(&p);
        assert!(f.iter().any(|x| x.code == "E-ACR-01"), "{f:?}");
        assert!(f.iter().any(|x| x.code == "E-ACR-02"), "{f:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
