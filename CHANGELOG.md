# Changelog

Format [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/), versionnement
sémantique. Première publication publique.

## [0.1.19] - 2026-12-26

### Corrigé
- RUSTSEC-2024-0449 : `serde_yaml_ng` (via `unsafe-libyaml`, non maintenu) remplacé par `serde-saphyr` (Rust sûr, maintenu) — shim `tessagraph-core/src/yaml` avec `strict_booleans` + `null_as_string` pour préserver la sémantique attendue ; plus aucune crate YAML non maintenue dans le graphe
- SonarCloud S8786 : `syncId` réécrit sans regex (parcours linéaire)

## [0.1.18] - 2026-12-26

### Corrigé
- tantivy 0.22 -> 0.27 : elimine RUSTSEC-2026-0002 et RUSTSEC-2026-0253 (lru) ainsi que RUSTSEC-2024-0384 (instant) du graphe de dependances
- SonarCloud : toutes les issues de fiabilite restantes corrigees (labels/aria-label a11y, autofocus, regex ReDoS, parseInt/NaN, tests shell [[)
- .deb renomme tessagraph_<version>_amd64.deb (suffixe de revision -1 retire)
- etape SonarCloud de la CI desormais bloquante (continue-on-error retire)

## [0.1.17] — 2026-12-26

### Changé

- **Licence** : passage en double licence `MIT OR Apache-2.0` (au choix de
  l'utilisateur) — la clause de brevets explicite d'Apache-2.0 (licence
  accordée, révoquée en cas de plainte brevets, protection des marques)
  renforce la sécurité juridique des contributeurs et des utilisateurs ;
  le fichier `LICENSE-APACHE` est ajouté, MIT reste disponible.

## [0.1.16] — 2026-12-23

### Première version publique — socle

- **SSOT** : un objet = un fichier Markdown typé (front-matter YAML), tables
  `CSV/TOML` pour les référentiels volumineux, index dérivable SQLite + Tantivy.
- **Serveur + UI** : binaire unique Rust (7 crates durcies ANSSI) servant
  l'interface Vue 3 embarquée (TipTap 3, RevoGrid, Tailwind v4).
- **Fonctionnalités** : multi-projets (`--projects-dir`), Workspaces imbriqués,
  Split View, redline inline (segments mot-à-mot) et PDF, folios ISO 5457/7200
  A3/A4, import/export `.xlsx`, traçabilité (cycles, orphelins, impact),
  baselines signées (HMAC-SHA256), recherche plein texte.
- **Performances** : cache projet lecture seule (Arc, invalidation après
  écriture), `GET /item/<id>` par égalité SQL (O(log n)) — validé sur
  20 000 objets (grille exhaustive en 2,7 s, GET item 3 ms).

[0.1.17]: https://github.com/sys-foundry/tessagraph
[0.1.16]: https://github.com/sys-foundry/tessagraph
