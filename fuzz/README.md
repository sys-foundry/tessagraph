# Fuzzing

This target sends random texts to the Markdown converter, the part of Tessagraph
that reads the most text from users: `md::to_typst`, `md::to_html` and
`md::typst_str`. It needs the nightly compiler and `cargo-fuzz`:

```bash
rustup toolchain install nightly
cargo install cargo-fuzz
cargo +nightly fuzz run md_to_typst -- -max_total_time=300
```

Run it from the root of the repository. Starting texts are in
`fuzz/corpus/md_to_typst`.

On stable Rust,
[`fuzz_md.rs`](../crates/tessagraph-core/tests/fuzz_md.rs) checks the same
properties with generated inputs, each time `cargo test` runs.
