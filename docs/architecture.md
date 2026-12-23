# Architecture — Tessagraph

Ce document explique *pourquoi* le code est ainsi fait, ce qu'il garantit, et où sont les
limites. Il est destiné à être relu avant toute contribution structurante.

---

## 1. Principe directeur

> Le dépôt est la base de données. Le VCS est l'historique. Rust tient les invariants.
> Typst tient la page.

Chaque décision ci-dessous découle de cette phrase. L'objectif n'est pas de « refaire Polarion
en plus petit », mais de rendre *inutile* une partie de ce que Polarion vend : l'entrepôt
propriétaire, le baseline opaque, le journal d'audit applicatif, l'export Word.

---

## 2. Modèle de données

### 2.1 Un artefact = un fichier

`items/<ID>.md` = front matter YAML (machine) + corps Markdown (humain).

```yaml
id: REQ-0002          # identité, unique, préfixée par type
kind: requirement     # requirement | arch | testcase | risk | defect | change | sop
title: "…"            # une ligne, impérative
status: approved      # état de workflow
revision: 4           # incrémenté à chaque mutation sémantique
owner: controls       # responsable (équipe ou rôle)
doc: SRS              # document de rattachement (optionnel)
section: 2.1 …        # titre de section dans le document rendu
attrs: {priority: must, verification: test, asil: B}   # attributs libres, typés par convention
links: [{rel: verified_by, to: TC-0002}]                # traçabilité sortante
```

**Pourquoi un fichier par item ?** Parce que le coût d'un conflit de fusion est proportionnel au
nombre d'auteurs qui touchent la même ligne. Un fichier par artefact rend les conflits
quasi inexistants et rend chaque changement relisible isolément dans une revue.

**Pourquoi Markdown plutôt qu'un éditeur intégré ?** Parce que le corps d'une exigence est de la
prose. Markdown est lisible dans le terminal, dans l'IDE, sur GitHub, et se diff correctement.
Le rendu final n'est pas Markdown : c'est Typst.

**Trade-off assumé** : pas de schéma imposé par le serveur. Un attribut mal orthographié n'est
pas rejeté à la saisie ; il est détecté par `check` si la configuration le déclare requis.

### 2.2 Identifiants

`PREFIX-NNNN` où le préfixe vient de `config.prefixes` et `NNNN` est `max(existants) + 1`.
Aucun compteur centralisé, donc aucune ligne unique à verrouiller : c'est ce qui permet de
travailler en branches parallèles. Deux branches peuvent allouer le même identifiant ; la
collision est alors *visible* à la fusion (deux fichiers du même nom) et se résout comme un
conflit ordinaire, pas comme une corruption silencieuse.

### 2.3 Configuration = processus

`.tessagraph/config.yaml` porte le processus : préfixes, machine à états, vocabulaire de liens,
attributs obligatoires, liste des documents. Changer le processus, c'est changer un fichier
versionné — donc une revue, un diff, un blâme.

```yaml
workflow:
  draft: [in_review]
  in_review: [draft, approved]
  approved: [implemented, draft, obsolete]
  implemented: [verified, approved, obsolete]
  verified: [obsolete]
  obsolete: [draft]

links:
  verified_by:  {from: requirement, to: testcase}
  covers:       {from: testcase, to: requirement}
  derived_from: {from: requirement, to: requirement}
  mitigates:    {from: requirement, to: risk}
  implemented_by: {from: requirement, to: arch}
```

Le vocabulaire est **typé aux deux bouts**. Un lien `verified_by` dont la cible n'est pas un cas
de test est une erreur de validation, pas un warning noyé dans une UI.

---

## 3. Traçabilité

### 3.1 Liens sortants, graphe reconstruit

Les liens sont stockés **une seule fois**, sur la source. Les liens entrants sont recalculés
(`graph::reverse_index`), ce qui évite la classe de bugs la plus fréquente des outils ALM :
le lien miroir qui n'est plus synchronisé avec son original.

### 3.2 Matrice

`matrix::build(from, to)` croise deux types via le vocabulaire déclaré, dans les deux sens
(`requirement --verified_by--> testcase` ou `testcase --covers--> requirement`). Une cellule a
quatre états : `verified` (test en état vérifié), `covered` (test approuvé/implémenté), `planned`
(test en cours), vide (aucune trace). L'état de la cellule est dérivé de l'état du **test**, pas
d'un champ « statut de couverture » saisi à la main — donc impossible à désynchroniser.

### 3.3 Couverture

Une exigence `priority: must` est « couverte » si au moins un cas de test y trace, « vérifiée »
si l'un de ces tests est en état `verified`. C'est la définition utilisée par `gate`, affichée
sur les pages de garde et dans la matrice. Elle est calculée, jamais stockée.

---

### Révision d'ADR-1 (v0.2)

*ADR-1 « pas de base de données » est **remplacé*** : la cible est 10⁶ artefacts.
Le dépôt reste la source de vérité ; un index SQLite dérivé porte la charge de
requête et de validation. Voir `docs/scale.md`. Les ADR-2, 3 et 4 restent
valides.

## 4. Rendu documentaire

### 4.1 Chaîne

```
items/*.md  ──(Rust)──▶  .tessagraph/build/<DOC>.json  ──(Typst)──▶  out/<KEY>-<DOC>.pdf
     │                          │
     │                          └── corps Markdown converti en markup Typst
     └── modèle, sections, liens, statistiques, matrice
```

Rust ne fait **aucune** mise en page. Il produit un *modèle de document* : la liste ordonnée des
items d'un document, leurs attributs, leurs liens, leur corps déjà converti en markup Typst.
Typst compose. Cette séparation est ce qui permet de changer l'identité visuelle d'un projet
sans recompiler Tessagraph : les gabarits sont des fichiers du dépôt (`templates/*.typ`).

### 4.2 Markdown → Typst

Convertisseur maison (`md.rs`, ~400 lignes, zéro dépendance) : échappement des caractères
spéciaux Typst, gras/italique, `code`, liens, listes, titres, blocs de code, citations.
Les renvois `[[REQ-0001]]` deviennent des puces cliquables si la cible est rendue dans le même
document, une puce inerte sinon — jamais une erreur de compilation.

**Pourquoi pas `cmarker` ou un package Typst ?** Parce qu'un renvoi `[[ID]]` doit se résoudre
contre le modèle du projet, pas contre une syntaxe générique. Un convertisseur de 400 lignes
contrôlé est plus prévisible qu'un pont générique à configurer.

### 4.3 Gabarits

| Gabarit | Usage | Spécificités |
|---|---|---|
| `spec.typ` | spécification (exigences + architecture) | sommaire, sections, cartes d'exigence |
| `testreport.typ` | plan et rapport de test | tableau de synthèse, pastilles PASS/READY/PENDING |
| `risk.typ` | dossier de risque | registre, sévérité, mitigations, change control |
| `traceability.typ` | matrice | paysage, matrice compacte, analyse des trous |

`tessagraph.typ` porte le système de design : typographie, palette, sémantique des états,
page de garde, carte d'item, puces de renvoi. C'est le seul fichier à modifier pour changer
l'identité visuelle.

---

## 5. Baseline et audit

Une baseline est un JSON :

```json
{"name": "v1.0", "created": "2026-11-29", "project": "ACME AEB (ACME)",
 "items": {"REQ-0001": {"revision": 3, "status": "approved", "hash": "9f2c…"}}}
```

Le hash est le SHA-256 de la représentation canonique de l'item (front matter sérialisé + corps).
`diff` compare l'arbre à ce JSON : ajouté, supprimé, modifié (révision ou contenu). `gate`
échoue si les règles ne passent pas, si la couverture `must` n'est pas complète, ou si l'arbre a
dérivé depuis la baseline.

**Ce que ça garantit** : une release est reproductible — on peut prouver que le PDF livré
correspond à un état de l'arbre, et que cet état n'a pas bougé.
**Ce que ça ne garantit pas** : la valeur probante réglementaire. Une signature électronique
qualifiée et un horodatage tiers restent à ajouter (voir §7).

---

## 6. Choix techniques

| Choix | Alternative écartée | Raison |
|---|---|---|
| Fichiers Markdown | SQLite embarqué | un binaire SQLite dans un dépôt git rend les diffs illisibles et la revue impossible |
| Rust | Go / TypeScript | unicité des binaires, typage fort des invariants, pas de runtime |
| Typst | LaTeX / HTML→PDF | compilation en dizaines de ms, police et gabarit versionnés, pas de distribution TeX de 4 Go |
| jj (optionnel) | git seul | `op log` comme journal d'audit, conflits matérialisés, pas de staging |
| CLI + PDF | serveur web | v0.1 : le cœur de valeur est le modèle, pas l'UI ; l'UI viendra après |

### Décisions structurantes (ADR courts)

- **ADR-1 — Pas de base de données en v0.1.** Le coût d'un serveur (transactions, migrations,
  sauvegardes) dépasse le bénéfice tant que l'échelle reste < 10 000 artefacts. Un index en
  mémoire reconstruit en < 100 ms suffit.
- **ADR-2 — Le rendu est un artefact de build, pas une source.** Aucun PDF n'est versionné.
  `out/` et `.tessagraph/build/` sont ignorés par git.
- **ADR-3 — Les règles sont dans le binaire, le processus dans la config.** Une règle nouvelle
  demande une release ; un seuil ou un état nouveau, non.
- **ADR-4 — Pas de lien miroir.** Une seule direction stockée, l'inverse est calculé.

---

## 7. Limites assumées et feuille de route

### v0.1 (fait)

Modèle, workflow, règles, matrice, baselines, gate, quatre documents Typst, CLI complète,
15 tests unitaires sur le modèle, le convertisseur Markdown, les règles et les baselines.

### v0.2 — Collaboration

- serveur de lecture (HTTP + JSON) et rendu à la volée, sans changer le format ;
- commentaires de revue stockés comme fichiers (`comments/<ID>.yaml`) pour rester dans le VCS ;
- `tessagraph import reqif` / `export reqif` (échange OEM) ;
- mapping tests automatiques : `#[test]` ↔ `TC-xxxx` via un fichier de correspondance.

### v0.3 — Conformité

- signature électronique (clé GPG/SSH sur les commits + scellement de baseline) ;
- piste d'audit exportable (dérivée de `jj op log` + baselines) ;
- RBAC au niveau du serveur, multi-projet ;
- rapports paramétrables.

### Non-objectifs

- éditeur WYSIWYG type Word : la source reste du texte ;
- portail fournisseur / gestion de projet : hors périmètre ;
- compatibilité binaire avec Polarion : l'import se fait par ReqIF ou export Excel/CSV.

---

## 8. Carte du code

```
crates/tessagraph-core/src/
  model.rs       WorkItem, Kind, Status, Link, parsing front matter
  config.rs      Config, workflow, vocabulaire de liens, documents
  store.rs       Project : chargement, écriture, allocation d'ids, sections
  graph.rs       index inverse, détection de cycles
  validate.rs    règles qualité + couverture
  matrix.rs      matrice bidirectionnelle, export CSV
  md.rs          Markdown → Typst
  render.rs      modèle de document JSON + invocation Typst
  baseline.rs    hachage SHA-256, diff, date ISO sans dépendance
crates/tessagraph-cli/src/main.rs   CLI clap (11 commandes)
templates/       système de design + 4 gabarits Typst
scripts/seed-demo.sh             projet de démonstration reproductible
```

---

## 12. Ce que la session du 29/11 a ajouté

Les sections précédentes décrivent le socle (modèle, index, écritures chirurgicales,
verrous, dossiers signés). Depuis, quatre couches se sont ajoutées, toutes dans la même
logique « fichier = vérité » :

- **Présentation à trois niveaux** (`present.rs`) : projet > type > document, résolue en
  Rust, exécutée en Typst. Le dispatcher est régénéré par document, car un import Typst
  doit rester littéral.
- **Gouvernance** : workflows par type (`config.workflows`), cycle de vie documentaire
  séparé (`DocState`), baselines (projet / document / collection), collections.
- **Qualité** : type `testrun`, verdicts propagés à la matrice et à la suspicion,
  `suspect.rs` pour les preuves en échec.
- **État du produit, défauts connus et commandes** : voir `journal.md`, tenu à jour à
  chaque session.

---

## État 0.1.16 — synthèse courante

Sept crates `tessagraph-*` : `core` (modèle Markdown/CSV-TOML, store, xlsx, seal), `dto` (contrats serde partagés), `index` (cache SQLite/Tantivy, dérivable, accès par identifiant O(log n)), `layout` + `typst` (folios ISO 5457/7200, PDF), `server` (tiny_http, `ProjectRegistry` multi-projets, cache `Arc<Project>` invalide après écriture, bundle front embarqué), `cli`. Le frontend est une application Vue 3 + Vite + TypeScript strict (Tailwind v4, TipTap 3, RevoGrid) dans `web/`, préconstruite par `scripts/build-web.sh` et embarquée dans le binaire. L'UI porte UN store réactif dont toute édition passe par la file `PENDING` dédoublonnée, vidée par `Ctrl+S` (rebase des révisions après envoi). Sécurité : `unsafe_code = "forbid"` partout, `overflow-checks = true` et `lto = "thin"` en release, `unwrap/expect/panic/indexing_slicing` en DENY clippy (exceptions localisées justifiées), `deny.toml` (licences MIT-compatibles, advisories bloquantes). Charge validée : 20 000 objets (grille exhaustive, recherche, redline, exports).
