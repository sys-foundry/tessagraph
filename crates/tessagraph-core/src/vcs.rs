//! Accès au système de versions, derrière un **point de couture**.
//!
//! Tessagraph n'a besoin que de deux choses du VCS : connaître la révision
//! courante (et si l'arbre est sale), et restaurer des chemins depuis une
//! révision. Tout le reste — branches, revues, fusions — appartient à
//! l'utilisateur et à son outil.
//!
//! Ce module isole donc ces deux opérations derrière `Backend`, pour que le
//! moteur puisse changer sans toucher au reste du code. Voir ADR-006 pour la
//! décision concernant `jj-lib` (moteur en processus plutôt que ligne de commande).

use std::path::Path;
use std::process::{Command, Output};

/// Moteur de version utilisé par le dépôt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Jj,
    Git,
}

impl Backend {
    pub fn as_str(self) -> &'static str {
        match self {
            Backend::Jj => "jj",
            Backend::Git => "git",
        }
    }

    /// Détecte le moteur d'un dépôt : jj d'abord (un dépôt colocalisé a les deux),
    /// git ensuite. Renvoie `None` hors de tout dépôt.
    pub fn detect(root: &Path) -> Option<Backend> {
        if root.join(".jj").exists() {
            Some(Backend::Jj)
        } else if root.join(".git").exists() {
            Some(Backend::Git)
        } else {
            None
        }
    }

    /// Révision courante et état de l'arbre de travail.
    ///
    /// `None` si l'outil n'est pas installé ou si la commande échoue : l'appelant
    /// dégrade sans erreur, une baseline sans VCS reste possible.
    pub fn capture(self, root: &Path) -> Option<(String, bool)> {
        match self {
            Backend::Jj => {
                let revision = run(root, "jj", &["log", "-r", "@", "--no-graph", "-T", "commit_id"])?;
                let dirty = run(root, "jj", &["log", "-r", "@", "--no-graph", "-T", "empty"]).as_deref()
                    != Some("true");
                Some((revision, dirty))
            }
            Backend::Git => {
                let revision = run(root, "git", &["rev-parse", "HEAD"])?;
                let dirty = run(root, "git", &["status", "--porcelain"])
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false);
                Some((revision, dirty))
            }
        }
    }

    /// Restaure `path` depuis `revision`.
    pub fn restore(self, root: &Path, revision: &str, path: &str) -> std::io::Result<Output> {
        match self {
            Backend::Git => Command::new("git")
                .arg("-C")
                .arg(root)
                .arg("checkout")
                .arg(revision)
                .arg("--")
                .arg(path)
                .output(),
            Backend::Jj => Command::new("jj")
                .arg("--repository")
                .arg(root)
                .arg("restore")
                .arg("--from")
                .arg(revision)
                .arg(path)
                .output(),
        }
    }

    /// Contenu d'un fichier à une révision — lecture seule (jamais de
    /// checkout) : le redline relit les états passés sans toucher l'arbre de
    /// travail. `None` si le fichier ou la révision n'existe pas.
    pub fn show(self, root: &Path, revision: &str, path: &str) -> Option<String> {
        let out = match self {
            Backend::Git => Command::new("git")
                .arg("-C")
                .arg(root)
                .arg("show")
                .arg(format!("{revision}:{path}"))
                .output()
                .ok()?,
            Backend::Jj => Command::new("jj")
                .arg("--repository")
                .arg(root)
                .arg("file")
                .arg("show")
                .arg("-r")
                .arg(revision)
                .arg(path)
                .current_dir(root)
                .output()
                .ok()?,
        };
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    }

    /// Chemins relatifs des fichiers d'un dossier à une révision, triés.
    pub fn list_dir(self, root: &Path, revision: &str, dir: &str) -> Option<Vec<String>> {
        let out = match self {
            Backend::Git => Command::new("git")
                .arg("-C")
                .arg(root)
                .arg("ls-tree")
                .arg("-r")
                .arg("--name-only")
                .arg(revision)
                .arg("--")
                .arg(dir)
                .output()
                .ok()?,
            Backend::Jj => Command::new("jj")
                .arg("--repository")
                .arg(root)
                .arg("file")
                .arg("list")
                .arg("-r")
                .arg(revision)
                .arg(dir)
                .current_dir(root)
                .output()
                .ok()?,
        };
        if !out.status.success() {
            return None;
        }
        let mut paths: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.trim().to_string())
            .collect();
        paths.sort();
        Some(paths)
    }
}

/// Exécute une commande et renvoie sa sortie standard nettoyée, ou `None`.
fn run(root: &Path, bin: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(bin).args(args).current_dir(root).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
