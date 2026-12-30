# Fuzzing target

Requires **nightly** and `cargo-fuzz`:

```bash
cargo install cargo-fuzz
cargo +nightly fuzz run md_to_typst -- -max_total_time=300
```

Target: `md::to_typst`, `md::to_html`, `md::typst_str` — the in-house Markdown
parser over user-supplied files, the project's most exposed surface.

Without nightly, `crates/tessagraph-core/tests/fuzz_md.rs` covers the same
invariants with deterministic pseudo-random inputs, and runs in `cargo test`.
