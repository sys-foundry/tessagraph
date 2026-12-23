# Intégration continue — la CI se teste en local

## Le principe : une seule définition

Le pipeline est défini **une fois**, dans `scripts/ci.sh`. Le workflow GitHub
(`.github/workflows/ci.yml`) ne fait que l'appeler. Un pipeline qui n'existe que
chez le fournisseur ne peut pas être testé avant le push ; ici, la commande qui
tourne sur un runner est exactement celle qu'on lance sur son poste.

```bash
scripts/ci.sh --list            # liste les étages
scripts/ci.sh                   # tout
scripts/ci.sh unit integration  # seulement ceux-là
```

## Les étages, et ce qu'ils prouvent réellement

| Étage | Commande | Ce qu'il attrape |
|---|---|---|
| `fmt` | `cargo fmt --check` | style non normalisé (bruit dans les diffs de revue) |
| `clippy` | `cargo clippy --all-targets -- -D correctness -D suspicious` | erreurs logiques et motifs suspects, y compris dans les tests |
| `unit` | `cargo test --workspace --lib --bins` | règles métier isolées (39 tests sur `tessagraph-core`) |
| `integration` | `cargo test --workspace --test '*'` | le **binaire** piloté de bout en bout : init → new → list → check → status, refus propres, pas de panique |
| `fonctionnel` | `tests/fonctionnel.sh` | projet créé de zéro + serveur réel + suite API + suite UI Playwright |
| `securite` | `cargo audit`, `cargo deny check`, `grep unsafe` | dépendances vulnérables ou non conformes, code `unsafe` |
| `fuzz` | `cargo test -p tessagraph-core --test fuzz_md` | parseur Markdown : panics, non-déterminisme, croissance non bornée |
| `paquet` | `zip` | archive livrable, une seule fois, toujours au même endroit |

## Les trois niveaux de test, et leur frontière

- **Unitaire** (`#[cfg(test)]` dans chaque module) : une règle, aucun accès disque.
  Rapide, mais ne prouve rien sur l'assemblage.
- **Intégration** (`crates/tessagraph-cli/tests/cli_integration.rs`) : le vrai binaire,
  un vrai dépôt temporaire, de vrais fichiers. Prouve que la CLI, la configuration,
  le stockage et la validation fonctionnent **ensemble**. Rien n'est simulé.
- **Fonctionnel** (`tests/fonctionnel.sh`) : le produit tel qu'un utilisateur le voit —
  HTTP et interface. Part d'un projet **vierge** : si ce script passe, l'installation
  de base fonctionne.

Le harnais fonctionnel ne dépend d'aucune fixture préexistante : il crée le projet,
extrait le premier identifiant, démarre le serveur sur un port libre, attend qu'il
écoute, puis lance les suites. Le serveur est arrêté **par PID** (jamais `pkill -f`,
qui tuerait aussi les autres instances).

## Parité SQLite ↔ PostgreSQL

`tests/parite_pg.py` compare les identifiants renvoyés par les deux moteurs sur le
même corpus. Sans `DATABASE_URL`, il **s'ignore explicitement** (code 0 + `SKIP`) :
un test qui prétend passer sans avoir rien vérifié est pire qu'un test absent.

```bash
DATABASE_URL='postgres://u:p@host/db?sslmode=require' python3 tests/parite_pg.py --root .
```

En CI distante, le job déclare un service `postgres:16` et fixe `DATABASE_URL`.

## Ce qui n'est pas couvert, et pourquoi

- **La CI GitHub n'a jamais tourné ici** : il n'y a pas de dépôt distant. Le YAML et
  le script sont exécutés en local, pas par les runners GitHub.
- **Le fuzzing libFuzzer** (`fuzz/`) exige nightly : absent de ce poste. L'étage
  `fuzz` exécute la version stable, qui vérifie les mêmes invariants.
- **Les tests UI dépendent de Playwright** ; s'il est absent, l'étage le signale
  (`SKIP`) au lieu de faire croire à une réussite.

## Prérequis de la machine

```bash
rustup component add rustfmt clippy      # fmt et clippy ne sont pas dans la toolchain par défaut
curl -sSL .../cargo-audit-*.tgz | tar xz -C /tmp && sudo mv /tmp/cargo-audit-*/cargo-audit /usr/local/bin/
pip install playwright && python -m playwright install --with-deps chromium
```

Sans `rustfmt`, l'étage `fmt` échoue — c'est voulu : un étage qui ne peut pas
s'exécuter n'est pas un étage vert.
