# Rust code security — application of the ANSSI guide

Reference source: *Programming rules for the development of secure
Rust applications*, ANSSI —
<https://anssi-fr.github.io/rust-guide/fr/> (repo
<https://github.com/ANSSI-FR/rust-guide>). This document states what the
project applies, where, and what is deliberately left out.

**Audience**: every agent or contributor touching Tessagraph's Rust code. Read
before the first change, re-checked before a delivery.

---

## 1. Toolchain and environment (`devenv.md`)

| ANSSI rule | Application in Tessagraph |
|---|---|
| **Stable** toolchain development | `rust-toolchain.toml` deliberately absent: the version is stable `rustup` (1.100.1 at writing). No directory `override` is used. |
| `Cargo.lock` **versioned** | `Cargo.lock` is at the root and included in every shipped archive. Never exclude it from a repo or `.gitignore`. |
| Do not alter `debug-assertions` / `overflow-checks` in `[profile.dev]` / `[profile.test]` | These profiles are **not** overridden in `Cargo.toml`. Default behavior (checks on) is kept. |
| Do not alter `RUSTC`, `RUSTC_WRAPPER`, `RUSTFLAGS` | No script defines them. Compile options live in `Cargo.toml`. |
| `rustfmt` used | `rustfmt.toml` at the root; `cargo fmt --check` must pass before delivery. |
| Tier 1 targets for critical code | Target `x86_64-unknown-linux-gnu` (Tier 1). The server has no exotic-target dependency. |

## 2. Dependencies (`libraries.md`)

| ANSSI rule | Application |
|---|---|
| Each direct dependency **validated and traced** | See §7 table. Adding a dependency requires a row here, with justification and version. |
| `cargo audit` **mandatory** | `cargo audit` before every delivery; every alert is handled or justified in the journal. |
| `cargo outdated` **mandatory** | `cargo outdated` at every release review; an outdated dependency is updated or justified. |
| No unpinned Git dependency | All dependencies come from `crates.io` and are frozen by `Cargo.lock`. |

## 3. Error handling and panics (`errors.md`)

| ANSSI rule | Application |
|---|---|
| `Result` checked, never ignored | The `unused_must_use = "deny"` lint turns an ignored `Result` into a compile error. |
| Contextualized error types in libraries | Internal crates use `anyhow::Result` **with** `.context(...)` at every boundary (I/O, parsing, Typst). Bare `anyhow` without context is a review defect. |
| No `unwrap` / `expect` outside invariants | Clippy flags them (`unwrap_used`, `expect_used` as `warn`). Remaining uses are documented program invariants (e.g. a literal regex compiled once). |
| Checked array indexing | Clippy `indexing_slicing = "warn"`; in parsing code (Markdown, CSV, YAML) we prefer `get()` and iterators. |
| A panic must not take down the server | Locks are taken via `.lock().unwrap_or_else(\|e\| e.into_inner())`: a panicked thread no longer poisons the service. |
| `panic = "abort"` reserved for fail-fast | **Not enabled**: Tessagraph is a documentary service, not a safety calculator. A panic must degrade one request, not stop the daemon. Decision recorded here, re-evaluable. |

## 4. Integers (`integer.md`)

| ANSSI rule | Application |
|---|---|
| Explicit overflow behavior | `[profile.release] overflow-checks = true`. Without it, an id counter or index size could silently wrap. |
| No raw operators when overflow is possible | Counters (`next_id`, `next_pid`) and pagination offsets use wide-enough types and checked operations; any new arithmetic on an external value (file size, query offset) must be `checked_*` / `saturating_*`. |

## 5. Language guarantees and `unsafe` (`guarantees.md`, `unsafe.md`)

| ANSSI rule | Application |
|---|---|
| No unjustified `unsafe` | `unsafe_code = "forbid"` at workspace level **and** `#![forbid(unsafe_code)]` at the top of every crate. No `unsafe` line in the repository. |
| No FFI | None. Typst is invoked as an **external process** (`Command`), not linked via FFI: the boundary is a file and an exit code. |
| Aliasing and concurrency | No `static mut`, no raw pointers. Shared state goes through `Mutex`/`RwLock` or immutable values. |

## 6. Standard library (`standard.md`)

| ANSSI rule | Application |
|---|---|
| Untrusted paths handled before opening | Every route accepting a path (`/api/template?path=`, presentation cards) enforces a containment check **before** normalization: absolute paths and any `..` occurrence refused. See `present::check_card_path` and `safe_template_path`. |
| No home-made `tempfile` | Rendering intermediates go under `.tessagraph/build/`, never shared `/tmp`, and are deleted after use. |
| Secrets not world-readable | The signing key is created by `seal::write_private` with `0600` permissions on Unix, ignored by git, and never replaced once it exists. |
| Encrypted transport to the governance database | `PgStore::connect` negotiates TLS whenever `sslmode` is not `disable`. `sslmode=disable` works but emits an explicit warning (local machine only). The server certificate is authenticated (equivalent to `verify-full`); `TESSAGRAPH_PG_VERIFY=0` turns that off, for a test server only. |
| SQLite hardening | `trusted_schema=OFF` (no schema-declared function executes), `foreign_keys=ON`, `cell_size_check=ON`. The index reads user-supplied files: a planted file must not be able to run implicit SQL. |

---

## 7. Validated direct dependencies

| Crate | Role | Justification |
|---|---|---|
| `anyhow` | contextualized errors | application errors with context chain |
| `serde`, `serde_json`, `serde_yaml` | formats | repository file read/write |
| `clap` | CLI | argument parsing, no hand-rolled parser |
| `tiny_http` | HTTP server | minimal surface, synchronous, no async runtime |
| `rusqlite` | local index | proven SQLite, parameterized queries |
| `postgres` | shared index | official protocol client |
| `sha2`, `hmac`, `hex` | hashing and seal | RustCrypto primitives, no home-made crypto |
| `chrono` | dates | calendar computation |
| `glob` | patterns | path matching in configuration |
| `postgres`, `postgres-native-tls`, `native-tls` | PostgreSQL client and TLS | `postgres` ships no TLS: `postgres-native-tls` is the only synchronous gateway. **Accepted cost**: `native-tls` pulls OpenSSL (C) — same FFI limit as SQLite, but on a channel where C is unavoidable server-side. |
| `libsqlite3-sys` (via `rusqlite`) | embedded SQLite | **compiles C** (`bundled`). Consequence: `forbid(unsafe_code)` stops at the FFI boundary. Compensated by blocking `cargo audit` (caught CVE-2026-119375) and by the base holding only a reconstructible index. |

Any new dependency: a row added here **before** the commit, with the reason.

| `craft-atomic` (git, storytold rev 8625c2b) | crash-safe writes | staging in the same directory + rename + file/directory fsync; MIT OR Apache-2.0; no more direct `fs::write` on artifacts. |

## 8. What the guide does not cover, still to do

- **Fuzzing**: libFuzzer target on `md::to_typst` / `to_html` / `typst_str`
  (`fuzz/`, nightly). On stable CI, `crates/tessagraph-core/tests/fuzz_md.rs`
  checks the same invariants (no panic, determinism, bounded growth) over a
  regression corpus and 5,760 pseudo-random inputs.
- **Still to cover**: `text::patch_preserving` and the YAML parsers have no
  target. The upstream guide is silent on fuzzing: deliberate extension of
  ours.
- **Dependency audit**: `cargo audit` and `cargo deny check` are blocking in
  CI (`.github/workflows/ci.yml`, `quality` job); `deny.toml` fixes the
  license allowlist and forbids unknown git sources and `*` versions.
- **Async tests**: not applicable, the server is synchronous.
- **Transitive dependency validation**: done by `Cargo.lock` and
  `cargo audit`, not line-by-line review.

## 9. Pre-delivery checklist

```bash
cargo fmt --check
cargo build --release
cargo test --release
cargo clippy --release -- -D clippy::correctness -D clippy::suspicious
cargo audit
cargo deny check
grep -rn "unsafe" crates/ || echo "no unsafe"
```

A delivery failing `cargo fmt --check`, or adding a dependency undocumented in
§7, is refused.
