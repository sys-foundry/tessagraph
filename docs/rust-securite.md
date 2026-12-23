# Sécurité du code Rust — application du guide ANSSI

Source de référence : *Règles de programmation pour le développement d'applications
sécurisées en Rust*, ANSSI — <https://anssi-fr.github.io/rust-guide/fr/> (dépôt
<https://github.com/ANSSI-FR/rust-guide>). Ce document dit ce que le projet applique,
où, et ce qui reste volontairement dehors.

**Public** : tout agent ou contributeur qui touche au code Rust d'Tessagraph. À lire avant
la première modification, à vérifier avant une livraison.

---

## 1. Chaîne d'outils et environnement (`devenv.md`)

| Règle ANSSI | Application dans Tessagraph |
|---|---|
| Développement en chaîne **stable** | `rust-toolchain.toml` absent volontairement : la version est celle de `rustup` stable (1.100.1 au moment de l'écriture). Aucun `override` de répertoire n'est utilisé. |
| `Cargo.lock` **versionné** | `Cargo.lock` est à la racine et inclus dans chaque archive livrée. Ne jamais l'exclure d'un dépôt ou d'un `.gitignore`. |
| Ne pas modifier `debug-assertions` ni `overflow-checks` dans `[profile.dev]` / `[profile.test]` | Ces profils ne sont **pas** redéfinis dans `Cargo.toml`. Leur comportement par défaut (vérifications actives) est conservé. |
| Ne pas modifier `RUSTC`, `RUSTC_WRAPPER`, `RUSTFLAGS` | Aucun script ne les définit. Les options de compilation vivent dans `Cargo.toml`. |
| `rustfmt` utilisé | `rustfmt.toml` à la racine ; `cargo fmt --check` doit passer avant livraison. |
| Cibles Tier 1 pour le critique | Cible `x86_64-unknown-linux-gnu` (Tier 1). Le serveur n'a pas de dépendance à une cible exotique. |

## 2. Dépendances (`libraries.md`)

| Règle ANSSI | Application |
|---|---|
| Chaque dépendance directe **validée et tracée** | Voir le tableau §7. Ajouter une dépendance impose une ligne dans ce tableau, avec justification et version. |
| `cargo audit` **obligatoire** | `cargo audit` avant chaque livraison ; toute alerte est traitée ou justifiée dans le journal. |
| `cargo outdated` **obligatoire** | `cargo outdated` à chaque revue de version ; une dépendance obsolète est mise à jour ou justifiée. |
| Pas de dépendance Git non épinglée | Toutes les dépendances viennent de `crates.io` et sont figées par `Cargo.lock`. |

## 3. Gestion des erreurs et des panics (`errors.md`)

| Règle ANSSI | Application |
|---|---|
| `Result` testé, jamais ignoré | Le lint `unused_must_use = "deny"` transforme un `Result` ignoré en erreur de compilation. |
| Types d'erreur contextualisés en bibliothèque | Les crates internes utilisent `anyhow::Result` **avec** `.context(...)` à chaque frontière (I/O, parsing, Typst). `anyhow` nu, sans contexte, est un défaut de revue. |
| Pas de `unwrap` / `expect` hors invariant | Clippy les signale (`unwrap_used`, `expect_used` en `warn`). Les usages restants sont des invariants de programme documentés (ex. une regex littérale compilée une fois). |
| Indexation de tableau vérifiée | Clippy `indexing_slicing = "warn"` ; dans le code de parsing (Markdown, CSV, YAML) on préfère `get()` et les itérateurs. |
| Un panic ne doit pas emporter le serveur | Les verrous sont pris via `.lock().unwrap_or_else(|e| e.into_inner())` : un thread paniqué n'empoisonne plus le service. |
| `panic = "abort"` réservé au fail-fast | **Non activé** : Tessagraph est un service documentaire, pas un calculateur de sécurité. Un panic doit dégrader une requête, pas arrêter le démon. Décision consignée ici, réévaluable. |

## 4. Entiers (`integer.md`)

| Règle ANSSI | Application |
|---|---|
| Comportement explicite en cas de dépassement | `[profile.release] overflow-checks = true`. Sans cela, un compteur d'identifiants ou une taille d'index pourrait se replier silencieusement. |
| Ne pas utiliser les opérateurs bruts quand un dépassement est possible | Les compteurs (`next_id`, `next_pid`) et les offsets de pagination utilisent des types assez larges et des opérations vérifiées ; toute nouvelle arithmétique sur une valeur externe (taille de fichier, offset de requête) doit être en `checked_*` / `saturating_*`. |

## 5. Garanties du langage et `unsafe` (`guarantees.md`, `unsafe.md`)

| Règle ANSSI | Application |
|---|---|
| Aucun `unsafe` non justifié | `unsafe_code = "forbid"` au niveau de l'espace de travail **et** `#![forbid(unsafe_code)]` en tête de chaque crate. Aucune ligne `unsafe` dans le dépôt. |
| Pas de FFI | Aucune. Typst est appelé comme **processus externe** (`Command`), pas lié en FFI : la frontière est un fichier et un code de sortie. |
| Aliasage et concurrence | Aucun `static mut`, aucun pointeur brut. L'état partagé passe par `Mutex`/`RwLock` ou par des valeurs immuables. |

## 6. Bibliothèque standard (`standard.md`)

| Règle ANSSI | Application |
|---|---|
| Chemins non fiables traités avant ouverture | Toute route qui accepte un chemin (`/api/template?path=`, cartes de présentation) applique un contrôle de confinement **avant** normalisation : refus des chemins absolus et de toute occurrence de `..`. Voir `present::check_card_path` et `safe_template_path`. |
| Pas de `tempfile` maison | Les intermédiaires de rendu vont sous `.tessagraph/build/`, jamais dans `/tmp` partagé, et sont supprimés après usage. |
| Secrets non lisibles par tous | La clé de signature est écrite par `seal::write_private` : permissions `0600` sur Unix. |
| Transport chiffré vers la base de gouvernance | `PgStore::connect` négocie TLS dès que `sslmode` n'est pas `disable`. `sslmode=disable` fonctionne mais émet un avertissement explicite (poste local uniquement). `TESSAGRAPH_PG_VERIFY=1` authentifie le certificat serveur (équivalent `verify-full`) : **obligatoire en déploiement d'équipe**. |
| Durcissement SQLite | `trusted_schema=OFF` (aucune fonction déclarée dans le schéma ne s'exécute), `foreign_keys=ON`, `cell_size_check=ON`. L'index lit des fichiers fournis par l'utilisateur : un fichier piégé ne doit pas pouvoir exécuter du SQL implicite. |

---

## 7. Dépendances directes validées

| Crate | Rôle | Justification |
|---|---|---|
| `anyhow` | erreurs contextualisées | erreurs d'application avec chaîne de contexte |
| `serde`, `serde_json`, `serde_yaml` | formats | lecture/écriture des fichiers du dépôt |
| `clap` | CLI | analyse d'arguments, pas de parsing maison |
| `tiny_http` | serveur HTTP | surface minimale, synchrone, sans runtime async |
| `rusqlite` | index local | SQLite éprouvé, requêtes paramétrées |
| `postgres` | index partagé | client officiel du protocole |
| `sha2`, `hmac`, `hex` | empreintes et sceau | primitives RustCrypto, pas de crypto maison |
| `chrono` | dates | calculs calendaires |
| `glob` | motifs | matching de chemins dans la configuration |
| `postgres`, `postgres-native-tls`, `native-tls` | client PostgreSQL et TLS | `postgres` n'offre pas de TLS : `postgres-native-tls` est la seule passerelle synchrone. **Coût assumé** : `native-tls` tire OpenSSL (C) — même limite FFI que SQLite, mais sur un canal où le C est inévitable côté serveur. |
| `libsqlite3-sys` (via `rusqlite`) | SQLite embarqué | **compile du C** (`bundled`). Conséquence : `forbid(unsafe_code)` s'arrête à la frontière FFI. Compensé par `cargo audit` bloquant (a attrapé CVE-2026-119375) et par le fait que la base ne contient qu'un index reconstructible. |

Toute nouvelle dépendance : ligne ajoutée ici **avant** le commit, avec la raison.

## 8. Ce que le guide ne couvre pas, et qui reste à faire

- **Fuzzing** : cible libFuzzer sur `md::to_typst` / `to_html` / `typst_str` (`fuzz/`, nightly). En CI stable, `crates/tessagraph-core/tests/fuzz_md.rs` vérifie les mêmes invariants (pas de panic, déterminisme, croissance bornée) sur un corpus de régression et 5 760 entrées pseudo-aléatoires.
- **Reste à couvrir** : `text::patch_preserving` et les parseurs YAML n'ont pas de cible. Le guide amont est muet sur le fuzzing : extension volontaire de notre part.
- **Audit de dépendances** : `cargo audit` et `cargo deny check` sont bloquants en CI (`.github/workflows/ci.yml`, job `securite`) ; `deny.toml` fixe la liste blanche de licences et interdit sources git inconnues et versions `*`.
- **Tests async** : non concerné, le serveur est synchrone.
- **Validation des dépendances transitives** : faite par `Cargo.lock` et `cargo audit`, pas par revue ligne à ligne.

## 9. Checklist avant livraison

```bash
cargo fmt --check
cargo build --release
cargo test --release
cargo clippy --release -- -D clippy::correctness -D clippy::suspicious
cargo audit
cargo deny check
grep -rn "unsafe" crates/ || echo "aucun unsafe"
```

Une livraison qui échoue à `cargo fmt --check` ou qui ajoute une dépendance non
documentée en §7 est refusée.
