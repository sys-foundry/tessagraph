# Tessagraph

![CI](https://github.com/sys-foundry/tessagraph/actions/workflows/ci.yml/badge.svg)
![Quality Gate](https://sonarcloud.io/api/project_badges/measure?project=sys-foundry_tessagraph&metric=alert_status)
![CodeRabbit](https://img.shields.io/badge/CodeRabbit-PR%20reviews-00A67E?logo=coderabbit&logoColor=white)
![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT_OR_Apache--2.0-2b3630.svg)
![Latest release](https://img.shields.io/github/v/release/sys-foundry/tessagraph?style=flat-square&color=3b5bdb&label=latest%20release)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-2b47b5?style=flat-square&logo=rust&logoColor=white)
![Runs on Linux](https://img.shields.io/badge/runs%20on-Linux%20%C2%B7%20.deb-3b5bdb?style=flat-square)
![Validated on 20 000 objects](https://img.shields.io/badge/validated%20on-20%20000%20objects-2f9e44?style=flat-square)

**Tessagraph** — gestion d'exigences et de traçabilité (ALM) en Rust pur : le
dépôt versionné (git) **EST** la base de données. Un fichier Markdown typé par
objet, des tables `CSV/TOML` pour les référentiels volumineux, un index
dérivable (SQLite + Tantivy), des documents imprimables Typst aux folios ISO,
et une interface web **Vue 3** servie par un binaire unique. Aucun serveur
externe, aucun CDN, aucun champ de base de données — `git diff` montre
exactement ce que l'interface a fait.

## Pile technique

- **Backend** : Rust (7 crates durcies ANSSI, `#![forbid(unsafe_code)]`),
  serveur HTTP `tiny_http`, index SQLite + Tantivy, graphe `petgraph`, rendu Typst.
- **Frontend** : Vue 3 + Vite + TypeScript strict + Tailwind CSS v4 + TipTap 3
  (WYSIWYG) + RevoGrid (grille), bundle embarqué dans le binaire via
  `scripts/build-web.sh` — zéro ressource externe au runtime.

## Fonctionnalités clés

- **SSOT Markdown/CSV** : un objet = un fichier `.md` (front-matter YAML) ;
  `tables/` pour les milliers de lignes ; index dérivable reconstruisible.
- **Multi-projets** : `--projects-dir` sert plusieurs projets depuis un seul
  binaire (`/api/p/<id>/...`), garde-fou anti-perte sur les éditions en cours.
- **Workspaces imbriqués** : arborescence de documents versionnée (JSON),
  classement sans perte.
- **Split View** : deux panneaux synchronisés (Document / Grille / Schémas),
  file PENDING commune, `Ctrl+S`.
- **Redline** : diff inline dans l'éditeur (segments mot-à-mot) et export PDF
  entre deux baselines ou révisions VCS.
- **Documents** : gabarits Typst, folios ISO 5457 / cartouche 7200, A3/A4,
  PDF document / schémas / redline, dossier de revue signé (HMAC-SHA256).
- **Import/export Excel** : `.xlsx` ↔ tables ingérables.
- **Traçabilité** : cycles, orphelins, analyse d'impact amont/aval, matrice.
- **Charge validée** : 20 000 objets (corpus de démonstration reproductible,
  seed 42) — grille exhaustive, recherche, redline et exports couverts par la
  suite E2E (`web/e2e/z-load.spec.ts`).

## Démarrage rapide

```bash
# 1. Bundle frontend — une seule commande, zéro patch manuel
bash scripts/build-web.sh

# 2. Binaire unique (serveur + CLI + UI embarquée)
cargo build --release
./target/release/tessagraph serve --root examples/acme-aeb --port 8123
# → http://localhost:8123 (corpus de démonstration AEB)
```

Prérequis : Rust stable (`rustup`) et [`typst`](https://typst.app) dans le
`PATH` (rendu PDF). Le bundle front est préconstruit par `build-web.sh`
(Node 22 + npm), puis embarqué — aucun CDN, aucune requête externe.

## Commandes principales

| Commande | Rôle |
|---|---|
| `tessagraph serve --root <projet> --port <n>` | serveur local + interface web (mono-projet) |
| `tessagraph serve --projects-dir <dir>` | multi-projets (`/api/p/<id>/...`) |
| `tessagraph render-diagram <doc>` | schémas SVG/PDF (folios ISO) |
| `tessagraph render-redline <doc> --from <base>` | PDF de révision |
| `tessagraph export-xlsx <doc> -o <fichier.xlsx>` | export Excel d'un document |
| `tessagraph import-xlsx <fichier.xlsx> --out tables/<nom>.csv` | classeur → table ingérable |
| `tessagraph check` | règles de qualité (couverture, suspects, cycles) |
| `tessagraph gate` | verrou de release (qualité + baseline signée) |

## Pyramide de tests

- **Unitaires Rust + intégration** : `cargo test --workspace` — modèle, index,
  serveur (harnais App sur racines temporaires), redline VCS sur dépôts git jetables.
- **Unitaires front** : `cd web && npm test` (Vitest) — file PENDING
  (coalescence, miroir local, conservation sur échec réseau), arbre Workspaces,
  filtrage grille, périmètre document/tout.
- **E2E Playwright (1366×768)** : `cd web && npx playwright test` — chargement
  propre (console, CSP, zéro externe), Document WYSIWYG, Grille, Workspaces,
  Split View + impact, baseline + redline + exports PDF/xlsx, audit 100 % des
  boutons ; et la suite de charge 20 000 objets (`playwright.load.config.ts`).

## Documentation

- [Architecture](ARCHITECTURE.md) — les 7 crates, flux de données, durcissement ANSSI
- [Manuel utilisateur (Typst)](manuel.typ) — vues, Split View, baselines, redline, Excel
- [Sécurité Rust (ANSSI)](docs/rust-securite.md) — lints, profil release, supply chain
- [CI](docs/ci.md) — pipeline local (`scripts/ci.sh`) et GitHub Actions

## Licence

Sous double licence au choix : [MIT](LICENSE) ou
[Apache-2.0](LICENSE-APACHE) — © 2026 Sys Foundry.
La clause de brevets explicite d'Apache-2.0 protège les contributeurs et les
utilisateurs ; choisissez la licence qui convient à votre usage.
