# Cible de fuzzing

Nécessite **nightly** et `cargo-fuzz` :

```bash
cargo install cargo-fuzz
cargo +nightly fuzz run md_to_typst -- -max_total_time=300
```

Cible : `md::to_typst`, `md::to_html`, `md::typst_str` — parseur Markdown maison sur
des fichiers fournis par l'utilisateur, la surface la plus exposée du projet.

Sans nightly, `crates/tessagraph-core/tests/fuzz_md.rs` couvre les mêmes invariants
avec des entrées pseudo-aléatoires déterministes, et tourne dans `cargo test`.
