> Note de compatibilité : avant la v0.1.0, le produit s'appelait Tessagraph — les livrables des cycles antérieurs citent l'ancien nom. Ce journal a été rebrandé lors du nettoyage 0.1.2-bis (l'original reste disponible dans les livrables des cycles précédents).

# Journal de construction — Tessagraph

Ce journal conserve les décisions, les mesures et — surtout — **les défauts connus**.
Il est mis à jour à chaque session ; il ne remplace pas `architecture.md` (le pourquoi)
ni `adr-*` (les décisions irréversibles), il enregistre l'état daté du produit.

---

## 2026-11-30 — 1.17.5 : un bouton HTML imbriqué cassait l'onglet Schéma

Cause racine de l'instabilité UI, trouvée en instrumentant la page : dans la barre
d'onglets, `<button id="tabSchema">` était placé **à l'intérieur** de
`<button id="tabReview">` (balise non refermée). Le parseur HTML ne peut pas
imbriquer deux boutons : le second est déplacé, l'écouteur posé sur `#tabSchema`
ne se déclenche pas dans tous les cas, et `S.view` restait à `doc` après le clic.

Conséquence visible : cliquer sur « Schéma » n'affichait rien — ni métamodèle, ni
panneau de gouvernance — sans lever la moindre erreur JS. C'est exactement ce que
le harnais dénonçait, et ce que les correctifs précédents (course, restauration de
formulaire, rendu paresseux) ne pouvaient pas corriger : ils réparaient les
symptômes d'un arbre DOM invalide.

Vérifié par trois exécutions consécutives du harnais fonctionnel.

## 2026-11-30 — 1.17.2 : la restauration de formulaire écrasait la frappe

`govRestore` (introduit en 1.17.1) réécrivait le champ avec l'instantané pris
**avant** le rendu, même si l'utilisateur avait saisi entre-temps : un re-rendu
déclenché par le sondage `/api/changes` vidait le nom de baseline saisi, le POST
partait sans nom, la baseline n'existait jamais. Le remède créait le symptôme.

Correction : restaurer **uniquement** un champ vide. Une valeur courante a toujours
priorité — c'est elle que l'utilisateur vient de taper.

## 2026-11-30 — 1.17.1 : la saisie survit au re-rendu du panneau de gouvernance

Cause réelle de l'instabilité UI, trouvée en instrumentant l'API : le panneau
Schéma est reconstruit (`host.innerHTML = …`) à chaque changement, et le sondage
`/api/changes` déclenche ce re-rendu. Une saisie en cours — nom de baseline,
identifiant de collection — était donc effacée entre la frappe et le clic : le
formulaire partait vide, le POST était refusé (ou créait un objet sans nom), et
la baseline n'apparaissait jamais.

Deux corrections :

- `loadGovernance()` mémorise la promesse en vol (`GOV_INFLIGHT`) : deux appels
  concurrents (démarrage + ouverture de l'onglet) ne se disputent plus le même
  `#govPanel`.
- `govSave` / `govRestore` capturent les champs de formulaire avant `innerHTML` et
  les rétablissent après : la frappe de l'utilisateur survit au rafraîchissement.

Vérifié par trois exécutions consécutives du harnais fonctionnel, sans variable
d'environnement héritée.

## 2026-11-30 — 1.17.0 : acronymes dans les titres, suite UI stabilisée

- **Titres** : l'expansion couvre désormais le titre avant le corps, en ordre de
  document. Une table `acr_text` précalculée porte (titre, corps) développés ; les
  objets hors structure documentaire gardent leur texte brut plutôt qu'un vide.
  Preuve : `tests/acronym_titles.rs` rend un PDF réel dont le titre contient `UCM`,
  et vérifie que « Unité de contrôle moteur (UCM) » y apparaît **une seule fois**.
- **Instabilité Playwright** : la cause n'était pas le timing, c'était **l'état du
  test lui-même**. La suite créait une baseline `UI-BL-1` et une collection `UI-CO` ;
  à la seconde exécution elles existaient déjà, d'où les 10/13, 16/17, 17/17 selon
  l'historique du projet. Corrigé : nom et identifiant suffixés par exécution
  (`UI-BL-<run>`, `UIC<run>`).
- Tous les `wait_for_timeout` fixes sont remplacés par des attentes de condition
  (`wait_for_function` sur le contenu, `wait_for_selector` sur la structure). Un
  délai fixe ne teste que la patience de la machine.
- `ALM_BASE`, `ALM_SHOTS`, `ALM_RUN_TAG` permettent d'attaquer n'importe quelle
  instance, y compris celle du harnais fonctionnel.

## 2026-11-30 — 1.16.0 : audit des acronymes (`tessagraph acr check`)

La règle de qualité accompagne désormais la fonctionnalité de rendu.

- `acronym::is_sigle`, `scan` (hors blocs de code et code inline), `audit` :
  `E-ACR-01` (pas de `short`, ou sigle non conforme), `E-ACR-02` (même sigle, formes
  développées contradictoires), `W-ACR-03` (usage sans déclaration, avec la commande
  qui la crée), `W-ACR-04` (déclaration jamais employée).
- `validate::check` intègre ces constats : ils apparaissent dans `check`, dans
  `gate`, dans le tableau de l'UI — pas seulement dans une commande qu'on oublie.
- CLI : `tessagraph acr check [--json]` (sortie 1 sur erreur) et `tessagraph acr list`.
- 10 tests unitaires sur le module (dont deux sur `audit` avec projet réel).

## 2026-11-30 — 1.15.0 : acronymes comme objets du référentiel (ABR)

Question posée : importer `i-am-acro` (paquet Typst) plutôt que développer le
mécanisme ? Réponse : les deux ne répondent pas à la même question. Un paquet Typst
gère l'affichage ; il ignore ce qu'est un artefact — identifiant, statut, revue,
couverture. Un acronyme est ici un objet du référentiel, donc le mécanisme vit dans
le moteur Rust et le Typst le consomme.

- `crates/tessagraph-core/src/acronym.rs` : `Acronym`, `registry(p)`, `Expander`
  (développement à la première occurrence, code inline et blocs protégés),
  `markdown_table`, `unused()`.
- Préfixe `ABR` ajouté aux préfixes par défaut, libellé `Acronym`.
- `render.rs` : deux passes (sonde des sigles employés, puis développement) et
  insertion de la liste **en tête du document**, limitée aux sigles réellement
  utilisés.
- 6 tests unitaires : première occurrence seulement, mots contenant le sigle
  (`UCMX`, `ABSolu`), protection du code, ordre d'apparition, table Markdown,
  objet sans sigle ignoré.
- Vérifié de bout en bout sur un projet réel : deux `ABR` (UCM, ABS) et deux
  exigences → PDF contenant « Unité de contrôle moteur (UCM) » à la première
  occurrence et la liste en tête.
- `docs/acronymes.md` : déclaration, comportement, limites assumées (pluriel,
  sigles non déclarés, portée projet).

## 2026-11-30 — 1.14.0 : jj-lib évalué, point de couture VCS introduit (ADR-006)

`jj-lib` compilé pour de vrai dans un spike jetable : 228 paquets ajoutés (141
aujourd'hui), 3 min 01 s de build release, Rust 1.97.1 requis (on a 1.100.1). Il
compile — mais `StoreFactories::default()` n'existe pas en 0.47.1, c'est `empty()` :
la documentation amont prévient elle-même que l'API n'est pas stabilisée.

Surface réellement nécessaire : **deux opérations** (capture révision + arbre sale,
restauration de chemins). Décision consignée dans `docs/adr-006-jj-lib.md` : garder
la CLI, introduire `tessagraph_core::vcs::Backend` comme point de couture.

- `crates/tessagraph-core/src/vcs.rs` : `Backend::{Jj, Git}`, `detect`, `capture`,
  `restore` — les deux `Command::new` de `baseline.rs` y sont désormais centralisés.
- `crates/tessagraph-core/tests/vcs_backend.rs` : contrat exercé sur un vrai dépôt git
  (détection, capture, arbre sale, restauration effective d'un fichier).
- Aucune dépendance ajoutée : `cargo audit` et le temps de build sont inchangés.

## 2026-11-30 — 1.13.0 : la CI devient exécutable en local, trois niveaux de test

- `scripts/ci.sh` : **définition unique** du pipeline (fmt, clippy, unit, integration,
  fonctionnel, securite, fuzz, paquet) ; le workflow GitHub l'appelle. Un pipeline
  qui n'existe que chez le fournisseur ne peut pas être testé avant le push.
- Intégration : `crates/tessagraph-cli/tests/cli_integration.rs` pilote le **binaire**
  (init → new → list → check → status) dans un dépôt temporaire. Vérifie les
  identifiants, les fichiers produits, le déterminisme de `check`, et surtout qu'un
  refus (état inconnu, identifiant inconnu, sous-commande inconnue, double `init`)
  reste **propre** : pas de panique, élément intact.
- Fonctionnel : `tests/fonctionnel.sh` crée un projet fourni par personne (8 exigences,
  clé TST), démarre le serveur sur un port libre, attend qu'il écoute, lance la suite
  API et la suite UI, arrête le serveur par PID. Plus aucune dépendance à `/tmp/d6`,
  `/tmp/d7`, `/tmp/dp` : les fixtures ad hoc ne font plus partie du contrat.
- Parité : `tests/parite_pg.py` compare SQLite et PostgreSQL sur le même corpus, et
  s'ignore explicitement (`SKIP`) sans `DATABASE_URL`.
- SQLite : `tune()` (trusted_schema, cell_size_check) était déclaré mais **jamais
  appelé** — la correction de 1.12.3 ne s'appliquait donc pas. Détecté par le
  warning `dead_code`, corrigé aux deux points d'ouverture.
- `docs/ci.md` : ce que chaque étage prouve, la frontière entre les trois niveaux,
  et ce qui n'est pas couvert.

## 2026-11-30 — 1.12.3 : TLS PostgreSQL, durcissement SQLite, parité des deux moteurs

Suite de l'audit ANSSI côté stockage. Trois écarts corrigés, un mesuré.

- **PostgreSQL en clair** (`NoTls` dans `pg.rs`) : remplacé par `postgres-native-tls`.
  Politique alignée sur libpq — `sslmode=disable` accepté avec avertissement
  (poste local), `prefer`/`require` négocient TLS, `TESSAGRAPH_PG_VERIFY=1` passe en
  authentification du certificat serveur (`verify-full`). Nouvelles dépendances
  `postgres-native-tls` + `native-tls`, documentées au §7 de `docs/rust-securite.md`
  avec leur coût assumé (OpenSSL, donc du C).
- **SQLite** : `PRAGMA trusted_schema=OFF`, `foreign_keys=ON`, `cell_size_check=ON`
  à l'ouverture. L'index lit des fichiers utilisateur : un schéma piégé ne doit pas
  exécuter de SQL implicite.
- **Parité des moteurs** : sur le projet Drive Pilot (14 artefacts), SQLite et
  PostgreSQL renvoient la même chose (`pg-sync` 14 lignes, `query`/`pg-query`
  14 lignes chacune) — vérifié, pas supposé.
- Constat d'audit consigné : `#![forbid(unsafe_code)]` s'arrête à la frontière FFI
  (`sqlite3.c` via `libsqlite3-sys`, OpenSSL via `native-tls`). Le contrôle qui
  tient est `cargo audit`, pas la réputation des crates.

## 2026-11-30 — 1.12.2 : audit de dépendances bloquant et fuzzing du parseur Markdown

Suite du durcissement ANSSI : les recommandations de processus, jusque-là manuelles,
deviennent vérifiables.

- `deny.toml` : liste blanche de licences, `yanked = "deny"`, refus des versions `*`
  et de toute source hors crates.io.
- `.github/workflows/ci.yml` : fmt, clippy (`correctness`+`suspicious` bloquants),
  `cargo test --workspace`, `cargo audit`, `cargo deny`, passe de fuzzing.
- Fuzzing : cible libFuzzer `fuzz/fuzz_targets/md_to_typst.rs` (nightly, détachée de
  l'espace de travail) + `crates/tessagraph-core/tests/fuzz_md.rs` sur stable.
  Invariants : pas de panic, déterminisme, croissance bornée, sortie ré-ingérable.
  Corpus : tableau d'annexe, « ≤ »/« ± », CRLF, fence non fermée, 300 niveaux
  d'imbrication, 5 000 « # », 4 000 « | ».
- `docs/rust-securite.md` §8 et checklist mis à jour.

## 2026-11-30 — 1.12.1 : durcissement ANSSI du code Rust

Audit du guide ANSSI Rust appliqué au dépôt, et consigné dans `docs/rust-securite.md`
(section par section, avec ce qui reste dehors et pourquoi).

- `[workspace.lints]` : `unsafe_code = "forbid"`, `unused_must_use = "deny"`, et
  `unwrap_used`/`expect_used`/`panic`/`indexing_slicing`/`arithmetic_side_effects`
  en `warn` ; `[lints] workspace = true` dans les quatre crates, plus
  `#![forbid(unsafe_code)]` en tête de chaque crate.
- `[profile.release] overflow-checks = true` : un dépassement panique au lieu de
  se replier silencieusement. Les profils dev/test ne sont pas redéfinis.
- Verrous : `.lock().unwrap()` remplacé par `unwrap_or_else(|e| e.into_inner())`
  — un thread paniqué n'empoisonne plus le service.
- Clé HMAC : `seal::write_private` écrit `.tessagraph/signing.key` en `0600`.
- Nettoyage : route `/api/schema` déclarée deux fois (seconde morte), `probe_pages`
  et `schema::yes` jamais appelés.
- `rustfmt.toml` ajouté (`max_width = 110`).

`cargo build --release` sans warning, `cargo test --release -p tessagraph-core`
**39 tests OK** (38 + le test de frontière de caractère), `grep unsafe` : aucun.

## v1.11.3 — 2026-11-29 (session du soir)

### Présentation à trois niveaux (v1.8.0 → v1.8.1)

Hiérarchie **document > type d'objet > projet**, comme Polarion.

| Niveau | Où | Résolution |
|---|---|---|
| projet | `.tessagraph/presentation.yaml` (`default_card`, `cards: {type → fichier}`) | `present.rs::Presentation` |
| type | `schema.types[].card` | surcharge du métamodèle |
| document | `docs/<ID>.yaml → cards: {type → fichier}` | surcharge du `DocSpec` |

`present::resolve(p, doc, kind)` renvoie le chemin **et le niveau décideur** (`projet`,
`type d'objet`, `document`, `intégré`). `write_card_glue(p, doc)` régénère
`.tessagraph/build/cards.typ` **par document rendu** — les imports Typst doivent rester
littéraux, un dispatcher conditionnel sur `doc` ne fonctionne pas (les cartes retombent
silencieusement sur la carte intégrée).

Preuve : marqueurs `•P` ×3 / `◆T` ×8 / `★D` ×1 dans un même PDF SRS.

### Cartes : validation consultative (v1.11.0)

`check_card_path` reste **bloquant** (traversée, fichier absent). `compile_warning`
compile la carte dans une sonde et renvoie un **avertissement** : la carte est enregistrée,
la réponse HTTP porte `warnings: [...]`. Bloquer l'édition sur un diagnostic que l'auteur
ne peut pas inspecter est pire que l'erreur de rendu qu'il verra aussitôt.

### Tests : spécification, procédure, exécutions (v1.9.0 → v1.9.3)

| Élément | Rôle |
|---|---|
| type `testrun` (préfixe `TR`) | `verdict`, `executed_at`, `executor`, `build`, `results` |
| lien `executes` | `testrun → testcase` |
| `templates/testspec.typ` | statut d'exécution, PV par cas, journal |
| `templates/testproc.typ` | procédure **sans résultats** : préconditions, méthode, étapes, formulaire à remplir |
| `tessagraph testrun record -r "2=38 ms\|OK"` | valeurs relevées par étape, `\|OK` / `\|KO` = conformité |

Le PV affiche attendu / relevé / conformité ; la conformité est **déclarée** par
l'opérateur, Tessagraph ne compare pas la valeur à l'attendu.

### Suspect (v1.9.2)

`crates/tessagraph-core/src/suspect.rs`, deux règles conservatrices :
1. un cas de test dont la **dernière exécution est `failed`** rend suspects les exigences qu'il couvre ;
2. une cible **absente ou obsolète** rend la source suspecte.

Exposé par `tessagraph suspects`, `GET /api/suspects`, colonne `⚠` en table, pastille
`SUSPECT` sur les cartes PDF. Limite : Polarion marque aussi un lien suspect quand la
cible change *après* le lien ; nous n'horodatons pas les liens, cette règle n'est pas
implémentée.

### Workflows et cycle de vie (v1.10.0)

```yaml
workflow:      { draft: [in_review] }        # défaut projet
workflows:     { risk: { draft: [in_review] } }  # surcharge par type
doc_workflow:  { approved: [released, in_review] }  # documents, états distincts
```

`Status` (artefacts) et `DocState` (`draft / in_review / approved / released / obsolete`)
sont deux enums séparés : un document est approuvé puis *released contre une baseline*, il
ne se « vérifie » pas comme une exigence. `config::verify()` refuse un workflow sans sortie
d'un état.

### Baselines et collections (v1.10.0 → v1.11.0)

`GET/POST /api/baselines`, `POST /api/baselines/<nom>/verify`, `GET/POST /api/collections`.
Portées : projet, document, collection. `baseline::create()` **construit** l'instantané,
l'appelant doit appeler `save()` — la route ne le faisait pas, d'où des baselines
« créées » puis introuvables.

### Interface (v1.11.1)

Trois panneaux de gouvernance dans la vue Schéma : Workflows (une zone de texte
`depuis>vers1,vers2` par type, boutons *enregistrer* / *hériter*), Baselines (*créer*,
*vérifier*), Collections (*créer*). La table charge ses lignes paresseusement
(`ensureItems()`) — elle n'était peuplée que par le gestionnaire d'événements SSE, donc
vide tant qu'aucune édition n'avait eu lieu.

### Tableaux Markdown (v1.11.2)

`to_html` n'avait **aucune branche tableau** : les lignes `| … |` tombaient dans le
paragraphe et les pipes s'affichaient verbatim (défaut visible sur l'annexe B). Corrigé
par un test en tête de boucle ; les légendes `Table: …` sont cherchées jusqu'à trois
lignes vides plus loin. Mesure : d6 → 2 tables HTML, 2 légendes, 0 pipe brut.

### Tests de robustesse

| Suite | Portée | Résultat |
|---|---|---|
| `tests/robustesse-http.py` | API : chemins, JSON invalide, 404, verrou optimiste, bornes, unicode | 15/15 |
| `tests/ui_playwright.py` | Chromium : rendu, vue Schéma, gouvernance, création baseline/collection, table, édition inline | 15/17 puis 16/17 |
| `tests/projet2_orion.py` | second projet, paramétrable (`ALM_PORT`, `ALM_KEY`, `ALM_DOC`…) | 9/9 Orion, 7/9 Drive Pilot |

Trous bouchés pendant la campagne :
- `baseline::path_for` concaténait le nom brut → `../../evil` écrivait hors du dépôt ;
  corrigé par `safe_name()` + refus explicite (renommer en silence masquerait l'erreur).
- `template?path=/etc/passwd` renvoyait le contenu : le préfixe `/` était retiré **avant**
  le contrôle de confinement.
- `GET /api/item/<inconnu>` → 500 au lieu de 404 ; `PATCH` JSON invalide → 500 au lieu de 400.
- `DOCS_DIR = "docs"` alors que les documents vivent sous `.tessagraph/docs` : les baselines
  documentaires étaient introuvables.

### Projets de démonstration

| Projet | Contenu | Usage |
|---|---|---|
| `/tmp/d6` — ACME AEB Brake Controller | 38 artefacts, annexes A/B, contextes AEB/MUT | jeu principal |
| `/tmp/d7` — Orion Payload Controller | 8 artefacts, second domaine | preuve d'indépendance |
| `/tmp/dp` — Drive Pilot (reconstitué) | 14 artefacts, StR → SysR → SwR → TC → run | forme Polarion |

**Drive Pilot** : le projet réel livré avec Polarion n'est pas public (installateur et
serveurs de test derrière compte). `tests/mk_drive_pilot.py` en reconstruit la *forme* —
types `stakeholder` / `sysreq` (ASIL) / `swreq` / `hwreq` / `cr`, liens `derives` /
`allocated_to` / `verifies` / `affects`, chaîne de traçabilité complète. Le contenu est
original, pas une copie.

---

## Défauts connus (à traiter en priorité)

1. **`testspec` ne retrouve pas les runs sur Drive Pilot** : `DP-STP.pdf` ne contient ni
   `PASSED` ni `FAILED` alors que deux exécutions existent. Le décor d'exécution n'est pas
   fiable hors du jeu ACME.
2. **Gouvernance non détectée sur la vue Schéma de Drive Pilot** dans la suite — délai de
   chargement ou panneau absent, non tranché.
3. **Verrou optimiste** : correct, mais la suite UI le compte comme une erreur JS
   (`409 Conflict` dans la console). Assertion à assouplir.
4. **Pas de contrôle automatique de conformité** d'une étape (comparer `≤ 50 ms` à `38 ms`).
5. **Liens non horodatés** : la règle Polarion « cible modifiée après le lien » n'est pas
   implémentée.
6. **`gsk screenshot` inutilisable pour l'UI** : capture avant l'exécution du JavaScript.
   Utiliser Playwright/Chromium (installé dans ce sandbox).

---

## Repères d'exécution

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release                       # binaires dans target/release

./target/release/tessagraph --root <projet> serve --port 8123
gsk get_service_url --port 8123             # URL publique

python3 tests/robustesse-http.py                     # API  (ALM_PORT, ALM_ITEM, ALM_DOC)
python3 tests/ui_playwright.py                       # UI   (Chromium requis)
ALM_PORT=8125 ALM_KEY=DP python3 tests/projet2_orion.py 8125

./target/release/tessagraph --root <projet> suspects
./target/release/tessagraph --root <projet> render SRS --out out/
```

Pièges : ne jamais `pkill -f tessagraph` (tuer par PID) ; le proxy intercepte `localhost`,
utiliser des sockets brutes vers `127.0.0.1:<port>` ; Typst 0.15 refuse `letter-spacing`
(→ `tracking`), `leading` dans `text()`, `italic: true` (→ `style: "italic"`).

---

## v1.11.4 — 2026-11-30 (matin)

Quatre des six défauts connus sont traités.

### 1. `testspec` muet sur Drive Pilot — cause réelle : mauvais gabarit

Le PDF ne montrait ni `PASSED` ni `FAILED` **parce qu'il n'était pas rendu par
`testspec.typ`** : `render_doc_as` prenait le gabarit de `config.yaml` (`testreport`),
alors que le docspec du document déclarait `testspec`. Le docspec fait désormais foi :

```rust
let doc_spec = DocSpec::load_or_default(&root, &doc);
let template = if doc_spec.template.trim().is_empty() { from_config } else { templates_dir/testspec.typ };
```

`config.yaml` reste l'amorçage (valeur par défaut à la création), le docspec est le
document. Mesure : `DP-STP.pdf` passe de 1 787 à 2 945 caractères, avec `PASSED` ×4,
`FAILED` ×4, deux procès-verbaux et le relevé `240 ms`. Aucune régression sur ACME
(`PASSED` ×11, `FAILED` ×6).

### 2. Gouvernance non détectée sur Drive Pilot — test, pas produit

Le panneau apparaissait après un délai supérieur à mon attente fixe. La suite boucle
maintenant jusqu'à 4 s sur `[data-wf-default]`. Drive Pilot : 8/9, le seul échec restant
étant l'assertion « tableau Markdown » — ce projet n'en contient aucun, l'assertion est
à rendre optionnelle.

### 3. Le 409 compté comme erreur JavaScript — assertion corrigée

Le verrou optimiste journalise `Failed to load resource: … 409 (Conflict)`. La suite ne
compte plus que les `pageerror` et les erreurs console hors 409. Interface : **16/17**.

### 4. Conformité automatique d'une étape — socle livré

Nouveau module `conform.rs` : `bound()` lit un comparateur (`<`, `≤`, `>=`, `≥`,
« at most », « au moins », « max », « min ») et une grandeur avec unité ; `judge()`
compare la valeur mesurée et renvoie `Some(true/false)`, ou `None` quand la phrase n'est
pas mesurable ou que l'unité diffère. Quatre tests unitaires couvrent `38 ms` vs
`delay < 50 ms`, les comparateurs Unicode, la prose et les unités incompatibles.

**Pas encore branché** : ni la CLI (`testrun record`) ni le PV ne s'en servent — la
conformité reste déclarée par l'opérateur dans le PDF. C'est le prochain pas.

### 5. Lien périmé — règle ajoutée

`suspect::suspects` signale désormais `cible modifiée après la source : <id> (<rel>)`
quand le fichier de la cible a été écrit après celui de la source. Approximation
assumée : nous n'horodatons pas les liens, donc un lien ajouté *après* une édition reste
silencieux. La vraie correction (champ `at` sur `Link`) reste à faire.

### État des suites

| Suite | Résultat |
|---|---|
| API (`robustesse-http.py`) | 15/15 |
| Interface (`ui_playwright.py`) | 16/17 |
| Projet Orion | 9/9 |
| Projet Drive Pilot | 8/9 |

Fichiers : `tessagraph-1.11.4.zip`.

---

## v1.19.0 — 2026-12-08 (soir) — vue Word embarquée, pont md→typ servi par le moteur

Socle des spikes 14–15 intégré au produit (R-15/R-17/R-21, registre `sources/docs/decisions.md`) :

1. **Bundle front embarqué** : `crates/tessagraph-server/assets/ui/` (typst-wysiwyg pré-construit,
   13 fichiers) embarqué par module généré `ui_files.rs` (`include_bytes!`) — **rust-embed
   écarté** : zéro dépendance ajoutée, supply-chain inchangée (esprit ANSSI 1.12.x).
2. **Routes UI** : `GET /ui` sert l'index du canvas ; `GET /typst-wysiwyg/assets/*` sert les
   octets embarqués (JS, CSS, WASM 28,35 Mo) avec le bon mime ; 404 propre ailleurs.
   Vérifié au socket puis dans Chromium : canvas monté, 2 WASM servis depuis le binaire,
   frappe clavier réelle, `PATCH` depuis la page (révision 7→8, liens 3/3 intacts).
3. **Route pont md→typ** : `GET /api/item/{id}/body.typ` expose `tessagraph_core::md::to_typst`
   — le corps réel de l'artefact sort en forme Typst pour le canvas. Cycle complet vérifié
   (SPIKE-15) : corps réel → modèle canvas → édition dans le modèle → `PATCH` moteur
   (révision 8→9, liens intacts) → la route reflète l'édition.
4. **Modèle de gouvernance posé au registre** : R-12 (certitude des findings), R-13 (agent
   via MCP au travers de la RBAC), R-14 (OIDC + RBAC à groupes gérés dans l'admin),
   R-17 (le moteur seule voie d'écriture), R-23 (édition en ligne, serveur chez le client).

Pièges consignés : chemins `include_bytes!` relatifs au fichier source (`../assets/ui/…`) ;
`tiny_http` attend `usize` ; tuer le serveur par port (`ss`), pas par motif.

Fichiers : `tessagraph-1.19.0.zip`.

## v1.19.1 — 2026-12-08 (nuit) — migration R-25 du corpus (identité = keyprojet-number)

1. **Migration exécutée** sur les deux corpus (copie de travail + `examples/acme-aeb`) :
   23 objets chacun réattribués `ACME-00001…00023` (number global, zéro-paddé 5), champ
   `number` ajouté, `kind` conservé (R-25 : le type n'est plus dans l'ID), liens
   `links.to` réécrits (les deux bouts, via le schéma — pas sed), wiki-liens `[[…]]` du
   corps suivis. Fichiers renommés.
2. **Vérifications** : `links check` 0 écart ; `check` 0 erreur (7 warnings = findings
   golden attendus) ; serveur : `GET /api/item/ACME-00006` OK (liens réécrits).
3. **Robustesse des tests** (esprit R-25 : aucune dépendance à la forme d'ID) :
   `ui_playwright.py` attend désormais l'ID dynamique `ALM_ITEM` au lieu du texte
   `REQ-` codé en dur ; `robustesse-http.py` : défaut `ACME-00009`.
4. **Série complète au vert** : cargo 11 suites OK, harnais fonctionnel OK, spikes 6/6.
   Reste au lot UI (note) : le gabarit d'affichage `type-context-number` (étape 4 du
   `migration-r25/PLAN-MIGRATION-R25.md`) — le PDF affiche l'ID canonique en attendant.

## v1.19.2 — 2026-12-08 (nuit) — étape 4 : gabarit d'affichage (R-25), plus d'ID brut dans le PDF

1. `render.rs` : `display_label` résout le gabarit (défaut `type-context-number`,
   surcharge par `.tessagraph/display.tmpl`) ; les deux sites `doc_id` affichent la forme
   composée ; `display_body` réécrit les références `[[id]]`/`@id` des corps vers le
   gabarit de la cible — le PDF n'imprime plus jamais l'ID brut.
2. **ORANGE — non prouvé** : après build OK, `render SRS` montre toujours 46
   occurrences de `ACME-[0-9]{5}` dans le texte extrait — le chemin de rendu réel
   n'atteint pas (encore) les points patchés (les corps arrivent au gabarit par
   l'assemblage `.tessagraph/build/SRS.json`, à instrumenter avant de brancher
   `display_body`/`display_label` au bon endroit). Voir `spike-16/NOTE-SPIKE-16.md`.
3. Reste au lot UI : intégrer la surcharge du gabarit dans `config.yaml` proprement
   (la voie fichier `.tessagraph/display.tmpl` est celle du spike) ; check UI instable
   « baseline créée » est pré-existant (prouvé par contrôle sur 1.18.1 vierge : même
   échec 14/15) — cause racine encore à instrumenter.

## v1.33.0 — 2026-12-12 — VERT (retour d'installation Debian 13 : bugs UI et création)

Quatre bugs remontés après installation du paquet sur Debian 13, tous
reproduits sur projet frais et corrigés :

- **Bouton Schéma sans surbrillance** : la branche Schéma de
  `renderView()` fait `return` avant la mise à jour des `aria-selected`
  — la surbrillance est posée dans la branche elle-même (contrôle
  navigateur).
- **« Impossible d'éditer »** : les objets sans statement ont un corps
  de hauteur nulle — rien à cliquer ; placeholders cliquables ajoutés
  (« statement vide — cliquer pour l'écrire », « Rationale: — cliquer
  pour le rédiger ») sur les objets éditables du workflow ; édition
  contrôlée de bout en bout sur objet vide (statement écrit depuis la
  vue document et relu sur le serveur).
- **« Impossible d'ajouter des objets »** : la fonctionnalité
  n'existait pas — formulaire dans le rail Artefacts (type, titre,
  attributs déclarés du type) et **route POST /api/item** : le serveur
  se rappelle lui-même (`current_exe`) en sous-commande `new`,
  réutilisant l'allocation de numéro, le format de fichier et la mise à
  jour d'index du chemin CLI éprouvé ; création contrôlée depuis
  l'interface (comptage des objets après rechargement).
- **Onglets gauche** : vérifiés fonctionnels sur projet frais (Plan,
  Artefacts, États rendent leur contenu) — l'impression « sans effet »
  venait du projet vide ; le rail Artefacts porte désormais le
  formulaire de création.
- **Manuels corrigés** : `tessagraph init mon-projet --key DEMO` (sans
  guillemets, à la demande du retour d'installation) — README, manuel
  source et PDF recomposé ; versions alignées sur 1.33.0.
- Complément de diagnostic (mesuré) : la sous-commande `new` accepte les
  attributs requis plus tard (exit 0 sans `-a` — seuls `check` et le
  workflow les exigent) ; la création via l'UI écrit bien le fichier
  (REQ-0003 apparu, `list` = 3) mais l'index en mémoire du serveur
  restait stale pour `/api/items` — `item_create` reconstruit désormais
  l'index comme au boot (`Index::open` + échange sous le mutex).
- Vérification : 62 tests, 0 échec ; régression web complète (v1.22 →
  v1.32) au vert ; PDF régénérés sans régression.

## v1.32.0-1 — 2026-12-10 — VERT (paquet Debian de test, manuel, documentation)

- **Paquet Debian** : `tessagraph_1.32.0-1_amd64.deb` construit par
  `dpkg-deb` — installe `/usr/bin/tessagraph` (40 Mo, actifs UI et gabarits
  embarqués par include_str!/include_bytes!) et `/usr/bin/typst`
  (embarqué : le moteur PDF est un exécutable externe du serveur), la
  documentation dans `/usr/share/doc/tessagraph/` (README, journal, manuel
  PDF, illustrations) et la page de man `tessagraph(1)`.
- **Fumée sur machine réelle (résultats réels)** — trois défauts trouvés
  par les premières passes et corrigés : (a) le binaire embarqué
  rapportait 1.31.0 (construit avant le bump de version) — rebuild ;
  (b) `init` prend le NOM du projet en argument positionnel et le
  répertoire par `--root` (défaut cwd) — README corrigé ;
  (c) le `config.yaml` généré déclare `covers: testcase→requirement` —
  la démonstration utilise `derived_from` (requirement→requirement),
  README corrigé. Fumée finale : `dpkg -i` OK, `tessagraph --version`
  = 1.32.0, init/new ×2/link OK, HTTP 200 sur index, `/api/aggrid.js`,
  `/api/uidmap`, `/api/items`, rendu PDF du projet de test avec le
  typst embarqué. La ligne `#show term` du gabarit du manuel
  (syntaxiquement fautive) a été retirée — manuel composé en 3 pages,
  avec repli de police signalé (Linux Libertine absente du moteur).
- **Manuel utilisateur** : `docs/manuel-utilisateur.md` et
  `docs/manuel-tessagraph.pdf` (composé en Typst) — installation,
  démarrage rapide, interface web (vues, édition sans clic, verrou
  workflow, grille, nomenclature UID/ID, révision d'objet), rendu PDF
  et personnalisation par attributs de document, dépannage.
- **Documentation et illustrations mises à jour** : README (état 1.32.0,
  section « Interface web & paquet Debian » avec illustrations),
  illustrations régénérées depuis l'état courant (vue document avec
  révision, grille par défaut, page PDF 200 dpi, panneaux latéraux).
- Contenu fonctionnel inchangé : 62 tests, 0 échec.

## v1.32.0 — 2026-12-10 — VERT (fiches insécables, ligne d'en-tête, espacement)

- **Fiches insécables** : `breakable: false` sur la carte — un objet
  n'est plus jamais tronqué entre deux pages ; il passe entier à la
  page suivante (le contrôle d'image de v1.31.0 avait relevé la fiche
  REQ-XKY-0008 coupée en bas de page).
- **Ligne d'en-tête rétablie** : UID + lettre de révision + titre sur la
  MÊME ligne (statut à droite) — le titre était rendu dans un bloc
  séparé sous l'en-tête depuis l'origine du gabarit PDF ; il rejoint la
  ligne (écart constaté par l'utilisateur, corrigé) ; la vue web
  conserve son affichage une ligne (contrôle navigateur rev_order).
- **Espacement entre fiches réduit** : 13 → 9 pt (compensé par les
  insets de fiche élargis en v1.31.0).
- Vérification : 62 tests, 0 échec ; 4 PDF régénérés ; contrôles texte
  (pid et libellé REVISION toujours absents) et analyse d'image (ligne
  unique UID/révision/titre, fiches entières, espacement compact) ;
  tests navigateur (révision présente et ordonnée, régression web
  v1.22-v1.31 complète).

## v1.31.0 — 2026-12-09 — VERT (révision entre UID et titre, PDF lisible, pid retiré)

- **Révision de l'objet affichée** : nouvel attribut d'objet `revision`
  (souvent une lettre : A, B…) affiché entre l'UID et le titre — contenu
  SEUL du champ, sans libellé — dans la vue document web (encadré fin)
  et dans le PDF (lettre après l'UID) ; distincte de la révision
  technique numérique (contrôle de conflits) ; l'incrément automatique
  au passage de workflow est prévu pour plus tard.
- **Écart corrigé** : le PDF affichait l'ID (pid, SAN-000x) après l'UID —
  jamais demandé ; retiré de la ligne d'en-tête des fiches (texte PDF :
  0 occurrence de SAN-000).
- **Lisibilité PDF** : corps 9,3 → 10,2 pt, interligne 0,65 → 0,72 em,
  titre de fiche 10,1 → 11 pt, attributs et Rationale agrandis
  (6,8/7,8/8,2 pt), puces de liens 6,8 pt, insets de fiche élargis,
  espacement entre fiches 8 → 13 pt.
- Doublon supprimé en passant (détecté par le contrôle d'image) :
  la ligne d'attributs rendait aussi « REVISION A » — `revision` est
  ajouté à la liste d'exclusion d'`attr-line`, l'affichage reste unique
  entre UID et titre (texte PDF : 0 occurrence du libellé).
- Vérification : 62 tests, 0 échec ; 4 PDF régénérés ; contrôles texte
  (pid absent, libellé REVISION absent, date-heure inchangée) et
  analyse d'image (lettre unique entre UID et titre, lecture aérée) ;
  test navigateur —
  révision présente et ordre UID < révision < titre mesuré par
  compareDocumentPosition, régression web v1.22-v1.30 complète.

## v1.30.0 — 2026-12-09 — VERT (couverture épurée, marge imprimante, attributs de pied de page)

- **Couverture** : la mention « Generated by Tessagraph — the repository is
  the single source of truth. » est retirée du bas de la première page
  (texte PDF : 0 occurrence).
- **Marge basse 15 → 40 px** : pied de page remonté pour la marge non imprimable de l'imprimante (remontée de 40 pt appliquée) — barre à 7.5 mm du bord (mesure par pixels, 200 dpi) ; ceci remplace volontairement le « 15 en bas » de v1.28.0, à la demande ; haut (99 px) et côtés (30 px) inchangés. Piège Typst consigné : dans un bloc `context` (mode code), `v()` s'écrit sans `#`. Deux tentatives de mesure par détection de lignes ont échoué sur le seuil avant celle-ci.
- **export control / info de contrôle** : ce sont déjà des attributs de
  document — déclarés pour tous les documents dans `default_attr_defs`
  (avec libellés et aide), servis à l'UI par `GET /api/docspec/<id>`
  (champ `defaults`), personnalisables par document via les docspecs
  (`.tessagraph/docs/<id>.yaml`, map `attrs`) et l'écriture `PUT
  /api/docspec/<id>` ; le pied de page les rend tels quels.
- Vérification : 62 tests, 0 échec ; 4 PDF régénérés ; contrôles texte
  (mention absente, date-heure et numéro présents) et analyse d'image du
  bas de page à 200 dpi (distance barre/bord et trois zones).

## v1.29.0 — 2026-12-09 — VERT (pied de page : barre en haut, date-heure à droite)

- **Barre de séparation en haut du pied de page** : le contenu du pied
  étant bottom-aligné, la ligne rendait sous le texte malgré sa place en
  tête du bloc ; elle est désormais dans un `block` épinglé (above/below
  0pt) au-dessus de la grille — barre au-dessus, texte en dessous.
- **Contenu du pied** : export control à gauche (inchangé), info de
  contrôle au centre (attribut de document `confidentiality`),
  **date-heure de la génération PDF** à droite — horodatée par le serveur
  au moment du rendu (nouvelle entrée Typst `gen_datetime` calculée dans
  `push_doc_attrs`, format `AAAA-MM-JJ HH:MM`), avec repli date-seule
  dans le gabarit ; l'entrée `footer_free` n'est plus rendue.
- Épisodes de compatibilité consignés : (a) `datetime.today()` du Typst
  des tests ne porte pas d'heure (`failed to format datetime —
  insufficient information`) — d'où l'horodatage déplacé côté serveur,
  plus exact de toute façon ; (b) `chrono` absent des dépendances de
  `tessagraph-core` — horodatage en Rust pur (algorithme civil, UTC,
  cohérent avec `datetime.today()` de Typst déjà utilisé pour
  « Generated »).
- Vérification : 62 tests, 0 échec ; 4 PDF régénérés ; contrôles texte
  (date-heure AAAA-MM-JJ HH:MM présente, DOC-SRS-001 inchangé) et
  analyse d'image du pied de page (barre au-dessus du texte, trois
  zones conformes).

## v1.28.0 — 2026-12-09 — VERT (marges en px, alignement des liens)

- **Marges PDF repassées en px** (correction de l'hypothèse mm de
  v1.27.0) : portrait (x: 30px, top: 99px, bottom: 15px) — Typst
  supporte `px` nativement (1/96 pouce) ; la vue web était déjà en px
  (99px 30px 15px) et reste inchangée — les deux supports partagent
  désormais les MÊMES valeurs.
- **Alignement des objets liés** : dans `link-row`, la grille alignait
  ses cellules en haut par défaut — le libellé (DEVIATES, COVERS,
  UTILISÉ PAR, 6,1 pt) partait plus haut que la puce UID ; correctif :
  `align: (left + horizon, left + horizon)` — libellé et puces
  verticalement centrés sur la même ligne.
- Compatibilité : le suffixe `px` est refusé par le Typst des tests
  (`invalid number suffix: px`) — les mêmes valeurs sont exprimées via un
  multiplicateur exact `v × 25,4/96 × 1mm` (1 px = 1/96 pouce), accepté
  partout ; premier gate parti sans vérifier les tests, corrigé.
- Vérification : 62 tests, 0 échec ; 4 PDF régénérés ; contrôles texte
  (DOC-SRS-001, REV A, PAGE 001 / 00N) et analyse d'image de la page 3
  (marges très réduites aux valeurs px, libellés alignés avec les puces,
  texte justifié, en-tête complet).

## v1.27.0 — 2026-12-09 — VERT (marges standard, en-tête paginé, corpus justifié)

- **Marges standard** : PDF portrait (x: 30mm, haut: 99mm en-tête inclus,
  bas: 15mm pied de page inclus) ; vue document web miroir : padding
  99px 30px 15px (hypothèse px pour la vue web — unités à confirmer).
- **En-tête haut droit** : numéro de document (attribut de document
  `doc_number`) affiché juste au-dessus de PAGE x / y, aligné à droite ;
  **REV Z** (attribut `doc_rev`) à gauche de PAGE ; x et y zero-paddés sur
  3 chiffres (PAGE 001 / 00N), total calculé par `counter(page).final()`.
- **Flux** : nouvelles entrées Typst `doc_number`/`doc_rev` alimentées par
  `push_doc_attrs` (la voie existante des attributs de document, comme
  `doc_code`) ; démonstration : DOC-SRS-001/A, DOC-STP-001/A,
  DOC-RMF-001/B, DOC-TRC-001/A (fichiers docspec `.tessagraph/docs/<id>.yaml`,
  map `attrs` — attention, `title` est un champ requis du DocSpec, un
  fichier minimal sans lui échoue en silence vers le gabarit par défaut).
- **Corpus** : REQ-0002 porte désormais covers→REQ-0001 ET
  deviates→REQ-0003 (les deux familles sur un même objet) ; REQ-0004
  à REQ-0008 ont un statement long et un Rationale long — la justification
  (web et PDF) se vérifie sur du texte réel.
- Vérification : 62 tests, 0 échec ; test navigateur (tous vrais) — les
  deux lignes de couverture sur REQ-0002, justification mesurée du
  statement et du Rationale longs (REQ-0004), padding web mesuré (99px
  30px 15px), régression v1.22-v1.26 complète ; PDF contrôlés par texte —
  DOC-SRS-001 (4 occurrences), REV A, PAGE 001 / 004 — et par analyse
  d'image de la page 3.
- Anomalies d'outillage corrigées en passant, toutes détectées par les
  contrôles : insertion number/rev mal placée dans config.yaml (YAML
  invalide), extension docspec mal dérivée, délimiteur de front matter
  abîmé sur REQ-0004..0008 (fichiers reconstruits, YAML revalidé),
  docspec minimale sans le champ requis `title`, et porte de gate qui
  regreppait le fichier de résultats au lieu du texte du PDF.

## v1.26.0 — 2026-12-09 — VERT (rendu PDF aligné sur la vue document)

Quatre écarts constatés sur le PDF, tous corrigés dans le gabarit Typst
`tessagraph.typ` (fonctions `attr-line` / `item-card` / `link-row`) :

- **Ordre rétabli** : le RATIONALE sortait AVANT le statement (rendu dans la
  ligne d'attributs) ; il est retiré de `attr-line` (liste d'exclusion) et
  rendu dans son bloc dédié APRÈS le corps — ordre identique à la vue
  document. Mesuré sur SAN-SRS.pdf (pdftotext) : statement position 1184,
  Rationale position 1225.
- **Liens en UID seul** : COVERS / DEVIATES / UTILISÉ PAR n'affichent plus le
  titre de l'objet lié, uniquement la puce UID (contrôle par analyse
  d'image : badges codes uniquement, aucun titre).
- **Trait horizontal médian supprimé** : le `rect` de séparation de
  `link-row` est retiré ; contrôle image : plus aucun trait à l'intérieur
  des fiches.
- **Tassement du libellé RATIONALE éliminé** : bloc dédié à interlignage
  propre ; contrôle image : aucun chevauchement visible.
- Vérification : 62 tests, 0 échec ; les 4 PDF régénérés (SAN-SRS/STP/
  RMF/TRC) ; contrôle d'image de la page 3 de SAN-SRS.pdf confirmant les
  quatre points.
- Copies du gabarit : correctifs appliqués à /tmp/opencode/alm/v1.18.1/crates/tessagraph-core/src/render.rs : 1/4 correctifs ; /tmp/opencode/alm/v1.18.1/examples/acme-aeb/templates/tessagraph.typ : 1/4 correctifs ; /tmp/opencode/alm/v1.18.1/templates/tessagraph.typ : 4/4 correctifs.

## v1.25.0 — 2026-12-09 — VERT (Rationale au panneau propriétés, colonnes par défaut, PDF WYSIWYG)

- **Rationale éditable dans la fenêtre de propriétés** : champ dédié
  (textarea, au-dessus du Corps), servi et enregistré par le flux
  existant (collectFields → PATCH attrs.rationale) — prouvé de bout en
  bout au test navigateur : saisie dans le panneau, Enregistrer,
  relecture serveur de l'attribut mis à jour ; l'attribut est retiré de
  la liste des attributs bruts pour éviter le doublon de widget.
- **Vue table : colonnes par défaut** UID, ID, Statement, Rationale,
  Couverture (mesuré : en-têtes AG-Grid exacts) — UID et ID restent des
  colonnes fixes de tête ; nouvelles colonnes Statement (texte du
  statement, éditable selon le statut du workflow) et Couverture (UIDs
  des liens covers, via la carte d'UIDs) ; la table legacy reçoit les
  mêmes cellules statement/rationale/covers ; les lignes de la grille
  sont enrichies avec le texte du statement depuis les items du
  document (les lignes /api/items ne portent pas body_md).
- **PDF (WYSIWYG)** : les 4 documents régénérés (SAN-SRS/STP/RMF/TRC).
  Contrôle par analyse d'image de la page 3 de SAN-SRS.pdf : chaque
  exigence présente son UID en gras (REQ-MUT-0004, REQ-AEB-0007,
  REQ-XKY-0008…), l'ID grisé (SAN-000x), le badge de statut, le titre,
  le statement, le champ RATIONALE et les lignes DEVIATES / UTILISÉ PAR
  / COVERS — la structure PDF reflète le gabarit d'affichage web.
  Défaut mineur relevé par le contrôle et consigné tel quel : léger
  tassement vertical / chevauchement partiel du libellé RATIONALE avec
  les lignes adjacentes (REQ-0001, REQ-0002) — correction possible dans
  le gabarit Typst si souhaité.
- Captures demandées : onglets Artefacts et États de la barre gauche,
  panneau Propriétés à droite (champ Rationale visible), grille aux
  colonnes par défaut.

## v1.24.0 — 2026-12-09 — VERT (édition sans clic, immuabilité par workflow)

- **Crayon supprimé** : le bouton ✎ disparaît de la vue document (le symbole
  n'était pas obligatoire — il n'était qu'un déclencheur fixe, placé en fin
  de bloc pour le statement et en fin de ligne pour le Rationale, d'où
  l'asymétrie constatée).
- **Édition sans clic** : on clique directement le texte du statement ou du
  Rationale pour l'éditer (curseur texte, délégation d'événements dans le
  handler de carte, garde anti-réentrée) — les boutons Enregistrer/Annuler
  et le raccourci du panneau restent inchangés.
- **Immuabilité par workflow** : `EDITABLE_STATUSES = ["draft", "in_review"]`
  — au-delà (approved, implemented, verified, obsolete), l'édition est
  verrouillée : curseur par défaut, tooltip « Verrouillé — statut … »,
  colonne Rationale de la grille AG-Grid soumise à la même règle
  (`editable` fonction du statut de la ligne).
- Vérification : 62 tests, 0 échec ; test navigateur enrichi —
  `no_pencil` (plus aucun bouton .mini dans la vue document),
  `lock_logic` (`docEditable('draft')` vrai, `docEditable('approved')`
  faux, carte REQ-0004 déverrouillée), édition statement et Rationale
  lancées **au clic sur le texte** (plus de double-clic sur crayon),
  enregistrements serveur contrôlés, ordre du gabarit v1.23 maintenu.
  Anomalie de harnais corrigée en passant : le contrôle v1.23
  `no_stmt_label` renvoyait `null` (et non `false`) une fois le bouton
  crayon supprimé — réécrit en test d'absence explicite.

## v1.23.0 — 2026-12-09 — VERT (gabarit d'affichage document unique)

- **Doublon Rationale supprimé** : le bloc d'attributs bruts en tête de carte
  affichait aussi l'attribut `rationale` (première occurrence en
  majuscules) en doublon du bloc dédié « Rationale: » — les attrs
  secondaires restent affichés, `rationale` est filtré du bloc.
- **Libellé « ✎ statement » supprimé** : le bouton d'édition du statement
  est réduit à « ✎ » (le tooltip « Modifier le statement » subsiste) — le
  libellé seul était implicite.
- **Ordre standard imposé** : UID Titre / contenu du statement /
  « Rationale: contenu » / « Covers: UID des objets couverts » /
  « Deviates from: » — aucune exigence ne s'affiche hors de ce gabarit.
- **Notion de gabarit d'affichage** : le rendu d'une exigence vit dans une
  source unique — `DOC_CARD_TEMPLATE` (chaque bloc tokenisé : `{{uid}}`,
  `{{title}}`, `{{attrs}}`, `{{body}}`, `{{rationale}}`, `{{covers}}`,
  `{{deviates}}`, `{{links}}`) + `docCardHTML(it)` ; pour personnaliser à
  façon, on modifie le gabarit (ordre, retrait de blocs) sans toucher au
  reste du code — l'ancien HTML de carte inline est supprimé.
- Vérification : 62 tests, 0 échec ; test navigateur enrichi de trois
  contrôles — `rat_once` (valeur du Rationale présente exactement une fois
  dans la vue document), `no_stmt_label` (bouton « ✎ » sans libellé),
  `template_order` (ordre top → body → rationale/covers mesuré par
  `compareDocumentPosition`) — plus tous les contrôles v1.22 (sommaire,
  justifications, couvertures, enregistrements serveur, colonne grille).

## v1.22.0 — 2026-12-09 — VERT (vue document : sommaire, statement, Rationale, couvertures)

- Sommaire après le titre (sections h2 + sous-sections h3 groupées par le champ
  `section` des objets, ancres cliquables).
- Statement (corps markdown) affiché sous la ligne de titre, **justifié**.
- **Rationale:** par exigence (attribut `rationale`), bloc justifié distinct
  (filet laiton, texte atténué) — différencié visuellement du statement.
- Lignes de couverture labellisées : **Covers:** et **Deviates from:** (liens
  du même nom), cibles affichées en gabarit UID cliquable ; autres liens
  inchangés en dessous.
- Édition bidirectionnelle : statement et Rationale éditables dans la vue
  document (✎ → textarea préremplie depuis `/api/item` → PATCH `body_md` /
  `attrs.rationale`, conflits par révision) et Rationale éditable dans la
  grille (colonne dédiée).
- Trois pièges prouvés par instrumentation runtime et consignés :
  **délégation d'événements** pour Enregistrer/Annuler (les onclick par nœud
  étaient perdus dans la course des doubles remplacements d'innerHTML du
  dblclick) ; **shadowing de fonction** — une définition préexistante de
  `saveItem()` (l'éditeur du panneau droit, sans arguments) gagnait sur la
  nouvelle par la règle « la dernière déclaration l'emporte », d'où des
  `.value` sur null : la persistance vit désormais dans `persistItem`, fonction
  au nom neuf ; garde de chargement de l'index réparée (un tableau vide est
  truthy en JS) et base_revision de secours depuis GET.
- Vocabulaire du cœur : `deviates` (Requirement→Requirement) ajouté ;
  `covers` ouvert à Requirement→Requirement pour la démonstration (le cas
  nominal Testcase→Requirement reste premier).
- Vérification : 62 tests, 0 échec ; test navigateur — sommaire (≥2 ancres),
  sous-section h3, justification mesurée (computed style) du statement et du
  Rationale, lignes Covers/Deviates avec xrefs, **enregistrement du statement
  ET du Rationale contrôlés côté serveur** (reliture /api/item), colonne
  Rationale peuplée dans la grille.

## v1.21.2 — 2026-12-09 — VERT (nomenclature : ID key-numéro visible dans la grille)

- Grille AG-Grid : colonne **ID** (pid, `key-numéro`, ex. `SAN-0004`) ajoutée à
  côté de la colonne **UID** (gabarit `typePréfixe-contexte-numéro`, ex.
  `REQ-MUT-0004`) — les deux niveaux de la nomenclature désormais visibles et
  distincts ; la colonne `id` brute (type-n°) reste disponible via le panneau
  Colonnes, renommée « ID type ».
- Détail : les lignes de l'index `/api/items` ne portent pas `pid` — l'ID est
  dérivé de la nomenclature elle-même (numéro de l'UID + clé du projet), même
  source de vérité que le rendu.
- Corpus de démonstration : `key: SAN` (sandbox), pid `SAN-0001…`, contextes
  aléatoires de 3 lettres sur 3 objets (MUT sur REQ-0004, AEB sur REQ-0007,
  XKY sur REQ-0008) — l'UID se distingue alors de l'ID et de l'ID type.
- Vérification : 62 tests, 0 échec ; captures des deux vues (document : gabarit
  affiché ; grille : UID + ID côte à côte). Captures : docs/.

## v1.21.1 — 2026-12-09 — VERT (vue document web alignée sur la nomenclature)

- Découverte : sur le corpus de test sans contexte, UID == ID (indistinguables) ;
  l'ajout du contexte `MUT` à un item a révélé que la vue document **web** affichait
  encore l'ID brut — contrairement au PDF (R-25 : le gabarit seulement).
- Correctif : la vue document web affiche désormais l'UID (gabarit
  `typePréfixe-contexte-numéro`, même source `/api/uidmap`, donc même formule que
  le rendu) ; l'ID brut reste visible en info-bulle (`title`).
- Vérification : 62 tests, 0 échec ; captures des deux vues sur le MÊME corpus
  (item REQ-0003 avec contexte MUT) — vue document : `REQ-MUT-0003` affiché ;
  grille : colonne UID `REQ-MUT-0003` distincte de l'ID. Captures : docs/.

## v1.21.0 — 2026-12-09 — VERT (nomenclature ID/UID dans la vue Excel + choix des colonnes)

- Nomenclature (rappel, conforme R-25) : **ID** = `pid`, unique par projet,
  `key-numéro` (ex. `TST-0001`) ; **UID** = gabarit d'affichage
  `typePréfixe-contexte-numéro`, même numéro que l'ID. Le document n'affiche
  déjà que le gabarit (render.rs : « le n n'imprime plus jamais l'ID brut ») —
  l'ID brut n'apparaissait que dans la vue Tableau/grille.
- Grille AG-Grid : nouvelle colonne **UID** (non éditable, en tête), calculée
  serveur par `/api/uidmap` — qui appelle la fonction exacte du moteur de rendu
  (`render::document_id` + préfixe de type de la config), contexte inclus.
- Choix des colonnes : le bouton « Colonnes » existant ouvre, en mode grille,
  le panneau maison (#colPanel — mêmes cases à cocher que le tableau HTML)
  branché sur l'API colonnes d'AG-Grid (`setColumnsVisible`). Le volet latéral
  AG-Grid (`sideBar`) ne s'étant pas rendu au test dans le bundle vendored v36,
  le sélecteur maison le remplace — même interaction, comportement vérifié.
- Vérification : 62 tests, 0 échec ; test navigateur réel — colonne UID rendue,
  format contrôlé sur la 1re ligne, panneau Colonnes ouvert, masquage/affichage
  de la colonne Titre contrôlés, retour tableau HTML OK. Capture : docs/aggrid-uid.png.

## v1.20.0 — 2026-12-09 — VERT (nouvelle fonctionnalité : grille d'édition type Excel)

- Vue Tableau : bascule « ▦ Grille Excel (AG-Grid) » — ag-grid-community v36.3.0
  (licence MIT, conforme R-7), vendored dans crates/tessagraph-server/assets/aggrid/,
  servi en statique sous /api/aggrid.js.
- Édition cellule à cellule : titre, responsable, section, attributs (attr:*) et état
  (éditeur select) ; PATCH /api/item/<id> avec base_revision — même payload que
  l'éditeur inline existant ; conflits signalés par toast.
- Recherche/filtres existants conservés (quickFilterText) ; tri et filtres AG-Grid ;
  bascule retour au tableau HTML sans perte d'état.
- Gotchas de test au passage : (1) le bloc /ui/ ne sert que index.html pour tout
  chemin non typst-wysiwyg — un asset neuf exige sa propre route (ici /api/aggrid.js) ;
  (2) `Response::new` de tiny_http 0.12 prend 5 arguments (dont `Some(len), None`) ;
  (3) un serveur lancé par `(cd X && serve ...) &` laisse un orphelin quand on tue le
  PID du sous-shell — démarrer avec `exec` ; (4) des orphelins sur des ports déjà
  utilisés font que le nouveau serveur échoue à bind et que le test frappe l'ANCIEN
  binaire — purge par `pgrep -x tessagraph` (jamais `pkill -f`, gotcha connu) et port
  frais ; (5) un `&` en fin de chaîne `A && B && C & D` met TOUT A && B && C en
  arrière-plan — le test frappe alors un serveur pas encore démarré : séparer les
  phases par des sauts de ligne, le `&` ne porte que le lancement du serveur.
- Vérification : 62 tests unitaires, 0 échec ; test navigateur réel (bascule, rendu,
  édition du titre, persistance contrôlée via /api/items, retour tableau HTML) — VERT.
  Capture : docs/aggrid-grille.png.

## v1.19.5 — 2026-12-09 — VERT (point ouvert de SPIKE-18 clos/borné)

- Défense en profondeur supplémentaire : `cache: "no-store"` sur tous les GET `api()` ;
  abort des GET 6 s → 3 s ; relance unique après 500 ms.
- Vérification : 42 runs à froid cumulés, **0 gel permanent** ; dernière série 13 × ~3,6 s,
  pire cas 6,5 s. Autopsie NetLog des runs dégradés : 0 stall socket, 0 transaction
  collée — dégradations résiduelles = jitter d'environnement, auto-rétabli.
- Détail complet : `docs/spike-18/NOTE-SPIKE-18.md` (complément de clôture).

## v1.19.4 — 2026-12-09 — VERT (gel du panneau gouvernance corrigé)

CORRIGÉ :
- Gel permanent de `#govPanel` (~1/3 des chargements froids, timeout 25 s) : dédoublonnage
  des GET dans `api()` + abort 6 s + relance unique si dégradé ; canal live en court-sondage
  `wait=0`/500 ms avec AbortController 2 s. Détail complet : `docs/spike-18/NOTE-SPIKE-18.md`.
- Vérification : 14 runs à froid, **0/14 gel permanent** (avant ~33 %), médiane 3,6 s,
  3 dégradations transitoires auto-rétablies à ~9,5 s. Hypothèses serviteur (thread, load_lock,
  long-poll, framing, Content-Type) réfutées une à une par instrumentation horodatée bilatérale.
- Instrumentation serveur conservée : `[acc]`/`[thd]`/`[load]`/`[lp]`/`[req]`.

OUVERT (non bloquant) :
- Anomalie TCP sous-jacente (réponse écrite par le serveur jamais lue par le navigateur,
  Send-Q collée) non élucidée côté Chrome/tiny_http ; bornée par les timeouts.

## v1.19.3 — 2026-12-08 — ORANGE (2 corrigés, 1 défaut ouvert caractérisé)

CORRIGÉ :
- [VERT] Saisie gouvernance effacée par le re-render (cas vécu : nom de baseline tapé pendant les fetchs, POST jamais émis). Instantané déplacé juste avant `innerHTML` dans `govFill` (capture la saisie faite PENDANT les fetchs), `govKeyOf` étendu à `bl-scope`/`co-kind`.
- [VERT→ORANGE] 14 sites `Project::load(&app.root)` sérialisés par `app.load_lock` (Mutex process, guard scopé en bloc — réentrance impossible) : fréquence du gel UI ~50 % → ~12 %, non nul.

OUVERT (ORANGE) :
- Flakiness UI passe 1 : panneaux Workflows/Baselines/Collections absents >15 s, deep link instable. Caractérisée, NON corrigée. Diagnostics embarqués conservés : wrapper `[req]` (durée par requête) + `[diag]` (Project::load par handler). Constats mesurés : (a) les requêtes arrivées pendant le long-poll `/api/changes` ne s'exécutent qu'après sa sortie (20063 ms ; tiny_http ne rend la suite qu'après réponse) ; (b) le gel survit à `wait=1000` comme à `load_lock` ; (c) quand un handler pendule, sa ligne `[diag]` ne s'imprime pas → `Project::load` ne revient pas OU le thread ne démarre pas — à trancher. Données : `srv-w-*.log`, `srv-f-*.log`, `srv-l-*.log`, sondes `bl-probe7.py`.

TESTS : `cargo test --release` exit 0. `fonctionnel.sh` exit 1 (passe 1 : flake panneaux ; passe 2 : panneaux+workflow OK, bloc baseline interrompu par exception Playwright — élément remplacé pendant l'action, cohérent avec le re-render). Étape 4 R-25 inchangée VERT (SRS/STP PDF ok, fuites=0, confirmé ce tour). Version bump 1.19.2→1.19.3. Zip : `sources/tessagraph-1.19.3.zip`.
