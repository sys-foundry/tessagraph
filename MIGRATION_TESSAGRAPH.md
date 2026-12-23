# MIGRATION_TESSAGRAPH — état du noyau Rust (v1.70.0 → cible Tessagraph)

Ce document consigne la refonte du socle Rust d'Tessagraph en préparation de la
migration du frontend vers **Tessagraph** (Dioxus Fullstack, client WASM).
Le frontend JavaScript (`crates/tessagraph-server/assets/app.html`, 2 765 lignes)
est **gelé** : plus aucune nouvelle fonctionnalité UI/JS ; il doit continuer de
compiler et de consommer les mêmes réponses HTTP champ à champ.

## 1. Architecture cible

```
tessagraph-core    domaine pur (WorkItem, Project, docspec, markdown, rendu)
tessagraph-index   cache dérivé SQLite (+ Tantivy, voir §4)
tessagraph-dto     NOUVEAU — contrats d'échange partagés serveur <-> client WASM
tessagraph-typst   NOUVEAU — moteur Typst autonome (export PDF, zéro HTTP)
tessagraph-server  glue HTTP (tiny_http) + états partagés trace/search
tessagraph-cli     point d'entrée binaire
```

Règles appliquées (déferrables sur demande explicite) :

1. zéro patch par script Python/regex — toutes les modifications passent par
   l'outil d'édition, avec vérification de compilation après chaque étape ;
2. zéro warning — `cargo fmt --all -- --check`, `cargo clippy --all-targets
   -- -D warnings`, `cargo test --workspace` doivent passer verts ;
3. découplage strict Domaine/UI — aucun HTML/CSS/JS dans les crates métier
   (`tessagraph-core` et `tessagraph-dto` n'importent rien HTTP).

## 2. Crate `tessagraph-dto` — contrats partagés

Chaque DTO sérialise EXACTEMENT les champs que le frontend gelé consomme
(tests de parité des noms de champs inclus dans le crate) :

| DTO | Champs |
|---|---|
| `LinkDto` | `rel`, `to` |
| `ItemDto` | `id`, `kind`, `kind_label`, `title`, `status`, `revision`, `uid`, `context`, `owner`, `attrs` (BTreeMap ordonné), `links`, `body_html`, `body_md` |
| `SectionDto` | `name`, `items` |
| `DocRefDto` | liste des documents (`doc_view`) |
| `DocViewDto` | `doc` (`DocRefDto`), `sections`, artefacts/collections annexes |
| `TraceAnalysisDto` / `ImpactDto` / `ImpactRowDto` | analyse de trace et impact (`rel`, `to`, lignes d'impact) |
| `SearchHitDto` / `SearchResultsDto` | résultats Tantivy (`id`, `uid`, `title`, `score`, extrait) |
| `PatchOutcomeDto` | réponse du PATCH objet |
| `ApprovalRequestDto` | `item`, `meaning`, `actor`, `revision` |
| `BaselineDto` / `BaselinesDto` | `name`, `created`, `scope`, `items`, `docs`, `collections`, `vcs` |
| `DocAttrDto` | `id`, `label`, `type`, `options`, `default`, `help` |
| `SectionSpecDto` | `level`, `label`, `match` |
| `PartSpecDto`, `DocSpecDto` | structure docspec renvoyée au client |

Notes : `attrs` est un `BTreeMap` (ordre stable, sérialisé en JSON objet) ;
le renommage serde `type`/`match` conserve les clés JSON historiques ;
`PatchOutcomeDto` et `ApprovalRequestDto` sont définis mais pas encore
branchés sur leurs handlers (voir §5).

## 3. Crate `tessagraph-typst` — moteur PDF autonome

- `Chrome` : les six textes de page résolus (branding du schéma + attributs
  docspec), échappés par l'appelant ;
- `esc_typst` (échappement élargi SPIKE-55), `iso_stamp` (horodatage UTC,
  Rust pur), `badge` ;
- `item_typ` : corps Typst d'un objet — pastilles statut/révision à droite
  (SPIKE-65), nom composé uid+contexte (SPIKE-78), rationale/attributs
  (hors `rationale`/`revision`/`ord`, SPIKE-79), owner, couvre/écarte,
  marqueur « ⚠ image manquante » (SPIKE-61) ;
- `export_document_pdf(root, build_dir, doc_id, view, chrome, typst_bin) ->
  Result<PathBuf>` : sommaire `depth: 2` (SPIKE-70), polices embarquées
  Carlito + DejaVu Sans Mono, compilation `--root` (SPIKE-55), 500 explicite
  portant stderr Typst.

Le serveur ne fait plus que résoudre le chrome et servir le fichier :
`doc_export_pdf` est passé de ~250 lignes de génération `json!`/`Value` à
~50 lignes de glue. Les pieds de page `export_control`/`confidentiality`
(WIN SPIKE-81/82) restent lus dans `spec.attrs` côté serveur.

## 4. États partagés serveur (fin des reconstructions par requête)

- `App.trace: Mutex<TraceState>` (`trace.rs`) : `petgraph::DiGraph` + nœuds
  construits une fois depuis le `Project`, rafraîchis **incrémentalement**
  (`refresh_item`) après POST (helper `caches_after_create`) et PATCH.
  Avant : `DiGraph::new()` reconstruit à chaque appel d'analyse/impact.
- `App.search: Mutex<SearchState>` (`search.rs`) : index Tantivy
  **en RAM** (choix validé — `create_in_ram`, version 0.22.1) avec
  `IndexWriter` persistant, réindexation incrémentale (`reindex_item` :
  delete_term + add + commit). Avant : index reconstruit à chaque requête.

## 5. Points restants (connus, assumés)

- **Routes typées (v1.72.0 et v1.73.0)** : `GET /api/baselines` renvoie
  `BaselinesDto` ; `POST /api/approvals` lit `ApprovalRequestDto` (actor
  vide → `ACTOR_DEFAULT`, révision absente → 0 — comportement historique
  conservé) ; `PATCH /api/item/{id}` répond `PatchOutcomeDto` (champ
  `status` avec `skip_serializing_if` reproduisant les deux formes
  historiques) ; `GET /api/bootstrap` renvoie `BootstrapDto` (les agrégats
  d'index `attr_keys`/`total`/`kind_counts`/`by_status` restent des valeurs
  JSON opaques) ; `GET /api/items` → `GridItemsDto` ; `GET /api/item/{id}`
  → `ItemFullDto` ; `GET /api/docspec/{id}` → `DocSpecViewDto` (conversion
  vérifiée : toute divergence de forme est une erreur explicite, jamais un
  champ perdu) ; `GET /api/collections` → `CollectionsDto` ; `GET
  /api/comments` → `CommentsDto` (Comment/Approval convertis avec
  vérification) ; réponses typées aussi pour `POST /api/item`,
  `PUT /api/docspec/{id}`, `POST /api/bulk-status`, `POST /api/baselines`,
  `POST /api/baselines/{name}/verify`, `POST /api/comments`.
- **Restent en `json!` ad hoc (volontairement)** : `history_json` /
  `history_diff_json`, le dossier de revue (`dossier_json`), le payload
  interne d'`export_static`, les messages du hub SSE et `error_json` —
  vues internes stables, typage sans valeur ajoutée immédiate.
- **Search RAM vs disque** : l'index Tantivy est reconstruit à chaque
  démarrage du serveur. Le passage à un index disque (`create_in_dir` +
  réouverture) reste ouvert — décision volontairement différée.
- **Self-heal** : le resynchroniseur d'index SQLite (`item_path`, SPIKE-76)
  ne rafraîchit pas trace/search après réparation — un objet réparé par ce
  chemin n'est pas reflété dans les états partagés.
- **Dette de lints ANSSI (code historique)** : les cinq lints pédantiques
  (`arithmetic_side_effects`, `indexing_slicing`, `unwrap_used`,
  `expect_used`, `panic`) restent interdits dans les crates nouveaux
  (`tessagraph-dto`, `tessagraph-typst`, où seuls les calculs d'indices bornés
  dérivés de `str::find` et la formule calendaire sont exemptés avec
  justification) mais sont tolérés par `#![allow(...)]` documenté aux
  racines des crates historiques (`core`, `index`, `server`, `cli`).
  La remise à niveau progressive de ce code est une étape ultérieure ;
  en revanche les lints classiques (unused, dead code avec justification,
  dérivables, lifetimes, formats inutiles…) ont été **corrigés** et non
  masqués.

## 6. Preuve de parité à l'exécution (v1.73.0)

Harnais : le binaire **pré-migration** (1.70.0, extrait du `.deb` livré) et
le binaire courant servent chacun une copie du corpus SPIKE-22
(`sp22-run`) ; chaque réponse est comparée champ à champ (JSON sémantique ;
orphelins/cycles triés — l'ordre d'itération du `HashMap` diffère entre
processus ; scores de recherche arrondis à 3 décimales).

Résultat v1.73.0 : **15/15 PASS** — bootstrap, items, item, doc/SRS,
docspec/SRS, search (2 requêtes), trace analysis + impact, baselines,
collections, PATCH titre, POST commentaire, POST baseline, POST verify.
Complément comments/history (routes en paramètre de requête) : le premier
passage signalait `DIFF /api/comments` — le diff cible montre
`.threads[0].at` = `…283` vs `…285`, l'horodatage du commentaire créé par
le harnais lui-même (2 ms d'écart entre les deux copies : bruit d'horloge
des mutations, pas une divergence de contrat). Harnais relancé avec
normalisation des champs `at` : **PARITY2=OK** (comments et history
identiques champ à champ).

## 7. Commandes de vérification

```bash
cargo fmt --all -- --check        # formatage (zéro diff)
cargo clippy --all-targets -- -D warnings   # zéro warning, gate stricte
cargo test --workspace            # suite complète (incl. parité DTO)
```

## 8. Étape 2 — module Redline Typst & ingestion tabulaire (v1.74.0)

### 8.1 Redline (deux états d'un document)
- `tessagraph-core::redline` : `Snapshot` (objets + placement en sections), `snapshot_for` (worktree / nom de baseline relu à sa révision VCS / révision jj-git brute ; relecture lecture seule via `vcs::Backend::show`/`list_dir` — jamais de checkout), `diff_snapshots` pur : ajoutés, supprimés, déplacements de section, champs (`history::deltas` + `revision`/`context`), corps avant/après.
- `tessagraph-typst::redline` : `word_spans` (crate `similar`), `redline_typ` (ajout vert souligné, suppression rouge barré, barre de révision en bordure gauche), `export_redline_pdf` (compilation Typst, racine = dossier de sortie).
- CLI : `render-redline <doc> --from <refA> --to <refB> -o <out.pdf>` ; fonction pure exposée pour le futur serveur Dioxus.
- Preuve e2e : copie git de `examples/acme-aeb`, deux états (`--from <révision>` `--to worktree`) après modification simulée → PDF vérifié (1 ajouté, 1 supprimé, 1 modifié).

### 8.2 Ingestion tabulaire CSV/TOML
- `tessagraph-core::tables` : `tables/*.csv` et `tables/*.toml` chargés comme `WorkItem` dans `Project::load` (colonnes réservées, `attr.*`, colonnes de relations avec valeurs `;`, TOML `[[item]]` + `[item.attrs]`/`[item.links]`).
- Injectés de fait dans petgraph (traçabilité, orphelins, impact) et tantivy (recherche) : prouvé par les tests serveur (`impact id=SIG-0001` → exigence `.md` ; `q=Vitesse` → signal CSV).
- Volontairement non fait : ingestion dans l'index SQLite (`Index::sync` ne scanne que les `.md`).

## 9. Étape 3 — crate `tessagraph-layout` : folios ISO 7200 (v1.75.0)

- `crates/tessagraph-layout` autonome : `DiagramGraph` (ports W/E/N/S, groupes par `unit`, arêtes typées), trait `LayoutEngine`, partitionnement multi-folios avec connecteurs hors page et renvois croisés A–H/1–8, rendu SVG déterministe.
- Écart assumé : l'adaptateur `elkrs` (API registres ELK) n'est pas branché dans ce cycle — première implémentation `OrthogonalLayeredEngine` (couches + routage Manhattan) derrière le trait `LayoutEngine` ; la dépendance `elkrs` a été retirée du manifeste (zéro warning), l'adaptateur se rebranchera sans toucher partition ni SVG.
- `tessagraph-typst::folio` : cadre normé + quadrillage + cartouche ISO 7200 + SVG intégré + liste des renvois ; CLI `render-diagram <doc> -o <out.pdf> [--svg-dir <dir>]`.
- Prêt pour Dioxus : API pure, sans couplage HTTP/HTML.

### 9.1 Mise en conformité ISO 5457 / ISO 7200 (v1.76.0)

- `folio.rs` : cadre extérieur aux marges normées (reliure 20 mm à gauche, 10 mm ailleurs), cadre intérieur décalé de 5 mm (bande de zonage), quadrillage colonnes `1`–`8` / lignes `A`–`F`, 4 repères de centrage `0.7 pt`, cartouche ISO 7200 de 180 mm ancré en bas à droite (organisation, titre + sous-titre, n° d'identification, type, révision, date, auteur/vérif., `Folio n / N`).
- `tessagraph-layout` : cellule de grille ISO 5457 ligne `A`–`F` + colonne `1`–`8` ; ligne de texte brut des renvois supprimée.

### 9.2 Correctif folio (v1.77.0)

- Artefact `)` (parenthèse excédentaire du cartouche) supprimé + test d'équilibre des parenthèses ligne à ligne sur le `.typ` généré.
- `PaperFormat { A3, A4 }` (défaut A3 paysage), cotes ISO 5457 calculées depuis `(page_w, page_h)`, CLI `--format a3|a4` ; zone SVG contrainte au-dessus du cartouche (sécurité 4 mm, `fit: "contain"`).
- `tessagraph-layout::wrap_text` : titre enveloppé (mots, ellipse), hauteur de bloc adaptée avant layout, `clipPath` par bloc ; lignes rendues en `<text x y>` (le crate `svg` 0.18 n'expose pas `<tspan>` — équivalent, écart documenté).

### 9.3 Correctif folio (v1.78.0)

- Page en mm explicites (`width`/`height`, `margin: 0mm`), tous les éléments placés en absolu depuis `Dims` ; A3 prouvé par `pdfinfo` (`1190.55 x 841.89 pts (A3)`).
- `tessagraph-layout::cell_at` : cellule ISO 5457 depuis les coordonnées réelles des connecteurs (sortie à droite → colonne 7–8), boîtes dimensionnées sur le texte (2 lignes, `clipPath`, espacement 38 px), tests colonne ≥ 7 + zéro chevauchement.

### 9.4 Correctif renvois (v1.79.0)

- `tessagraph-layout::match_connectors` : passe post-layout qui échange les cellules entre connecteurs jumeaux (sortie sur Fi affiche la cellule d'arrivée sur Fj — colonnes 1–2 ; entrée sur Fj affiche l'origine sur Fi — colonnes 7–8) ; `Connector.peer_cell` + `ref_text` ; textes rendus après appariement (`ConnBox` sans texte, CLI en deux phases).
- Test : sortie F1 → colonne <= 2, entrée F2 → colonne >= 7, zéro chevauchement.

### 9.5 Libellés et alignement des renvois (v1.80.0)

- `tessagraph-layout` : `Connector.remote_id` + `remote_label()` — ligne 2 de l'étiquette = identifiant de l'objet distant + abréviation de relation (`rel_short`, ex. `ACME-00001 (impl)`) ; largeur de boîte dimensionnée sur la plus longue des deux lignes (plus de troncature `…`) ; alignement vertical des renvois sur le centre de leur bloc porteur (passe glissante anti-collision par côté).
- `tessagraph-typst::folio` : étiquettes de zonage centrées dans chaque case (chiffres 1–8 et lettres A–F), cotes ISO 5457/7200 prouvées par tests (cadre 20/10 mm, bande 5 mm, séparateurs entre les deux cadres, cartouche 180 mm sur les bords intérieurs, zone SVG sans chevauchement).

### 10 Interface Web Dioxus (étape 4, v1.81.0)

- `crates/tessagraph-web` : Dioxus 0.7 web/WASM, client `gloo-net` typé par `tessagraph-dto` (zéro `serde_json::Value`), état unique `Signal<AppState>` + file `PENDING` pure (`state.rs`, testée nativement : dédoublonnage, `coalesce` en `PatchBody`, vidage).
- Coquille 3 panneaux + 3 vues synchronisées (Document, Grille, Schémas) sur le même `Signal` ; un `Ctrl+S` pousse les PATCH regroupés (`PATCH /api/item/{id}`) puis recharge le document.
- Serveur : `GET /api/doc/{id}/diagram.svg?folio=N` (via `tessagraph-layout`, `data-folios` en racine) et bundle Dioxus embarqué servi sur `/next` (`next_files.rs` : html + js + wasm + snippets) — `app.html` intact.
- Builds WASM vérifiés : `cargo check/clippy --target wasm32-unknown-unknown -p tessagraph-web -D warnings` verts ; bundle produit sans `dx` (`wasm-bindgen --target web`).

### 10.1 Widgets feuilles MIT (étape 5, v1.82.0)

- TipTap 3.x + @tiptap/markdown (GFM strict, `transformPastedHTML` anti-parasites Excel/Word) et RevoGrid (@revolist/revogrid 4.34, web component `<revo-grid>`) : bundles IIFE produits localement (esbuild), embarqués dans le serveur (`next_files.rs`, `vendor/`) — zéro CDN à l'exécution.
- `tessagraph-web/src/widgets.rs` : `TiptapEditor` + `RevoGridView` — props depuis Rust, événements vers la file PENDING (poller 200 ms sur `window.__almq`, guards anti-boucle) ; synchronisation instantanée des deux vues via le même `Signal`.
