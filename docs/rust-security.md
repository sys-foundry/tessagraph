# Rust code security

This page lists the rules of the ANSSI guide,
[Programming rules to develop secure applications with Rust](https://anssi-fr.github.io/rust-guide/)
([source](https://github.com/ANSSI-FR/rust-guide)), and how Tessagraph applies
them. It also says what is left out. Read it before your first change to the Rust
code. To report a flaw, see the [security policy](../SECURITY.md).

## 1. Tools

| Rule | In Tessagraph |
|---|---|
| Use the stable compiler | The CI uses current stable Rust, and the code needs no unstable feature |
| Version `Cargo.lock` | The file is at the root of the repository |
| Keep `debug-assertions` and `overflow-checks` in development | The `dev` and `test` profiles are not changed |
| Do not override the compiler with `RUSTC`, `RUSTC_WRAPPER` or `RUSTFLAGS` | No script sets them; options are in `Cargo.toml` |
| Format with `rustfmt` | `cargo fmt --all -- --check` blocks the CI |
| Prefer a Tier 1 target | `x86_64-unknown-linux-gnu` |

## 2. Dependencies

| Rule | In Tessagraph |
|---|---|
| Validate each direct dependency | [Section 7](#7-validated-direct-dependencies) lists them with their reason |
| Look for known flaws | `cargo audit` and `cargo deny check` block the CI |
| Keep versions under control | `Cargo.lock` fixes them; Dependabot proposes updates each week |
| Know where the code comes from | Only crates.io, and `storytold/craft-libs` at a fixed revision; `deny.toml` refuses other sources |

## 3. Errors and panics

| Rule | In Tessagraph |
|---|---|
| Never ignore a `Result` | `unused_must_use` is an error |
| Give context to errors | `anyhow` with `.context(…)` where the program meets files, parsers and Typst |
| No `unwrap`, `expect` or `panic` | Refused by Clippy outside tests |
| No unchecked indexing | Refused by Clippy; a few documented exceptions remain |
| A panic must not stop the service | Each request has its own thread, and a lock left by a failed thread is recovered |

`panic = "abort"` is not used, on purpose: a fault must cost one request, not the
whole server.

## 4. Integers

`overflow-checks = true` also applies to release builds: an overflow stops the
operation instead of producing a wrong value in silence. Clippy reports
arithmetic and conversions that may lose data.

## 5. `unsafe` code

`unsafe_code = "forbid"` applies to the whole workspace, so the compiler refuses
it in every first-party crate. There is no direct call to C code. Typst runs as a
separate program: the only things exchanged are files and an exit code.

This does not cover dependencies. SQLite and OpenSSL are written in C, and the
copy of `tiny_http` is outside the workspace.

## 6. Files, secrets and connections

| Topic | In Tessagraph |
|---|---|
| Paths from outside | Absolute paths and `..` are refused before a file is opened, and a link cannot lead a template outside the project |
| Writing | Object files are written to a temporary file, then renamed, so a power cut does not leave half a file |
| Seal key | Created with permissions `0600`, ignored by git, never replaced once it exists |
| Web page | Strict content security policy; no resource from another site |
| Network | `127.0.0.1` by default. A server that others can reach needs [accounts](accounts.md), or an explicit `--no-auth` |
| Roles | Checked for each request. A route without a decision needs the highest role |
| Accounts file | Permissions `0600`; refused inside a project. It holds no secret in clear: sessions, tokens and invitations are kept as SHA-384 hashes |
| Session | Cookie `HttpOnly` and `SameSite=Lax`, 8 hours; `Secure` with an HTTPS address |
| PostgreSQL | Encrypted, with certificate verification. `sslmode=disable` and `TESSAGRAPH_PG_VERIFY=0` print a warning |
| SQLite | `trusted_schema=OFF`, `foreign_keys=ON`, `cell_size_check=ON` |

The algorithms in use, and how they compare with CNSA 2.0, are in
[Cryptography](cryptography.md).

## 7. Validated direct dependencies

Add a line here in the same pull request as a new dependency.

| Crate | Use | Why this one |
|---|---|---|
| `anyhow` | Errors | Keeps the chain of causes |
| `serde`, `serde_json`, `serde-saphyr`, `toml`, `csv` | Data formats | Reference implementations; `serde-saphyr` reads and writes YAML |
| `clap` | Command line | No hand-written option parser |
| `tiny_http` (copy in `crates/tiny_http`) | HTTP server | Small, synchronous, no async runtime |
| `include_dir` | Embedded web interface | Files are fixed at build time |
| `rusqlite` | Local index | SQLite with prepared queries. It compiles the C code of SQLite |
| `postgres`, `postgres-openssl`, `openssl` | PostgreSQL | Synchronous client. TLS comes from OpenSSL, in C; its own binding is needed to choose the key exchange |
| `tantivy` | Full-text search | Rust library, no separate service |
| `petgraph` | Link analysis | Proven graph algorithms |
| `imbl` | Project in memory | Maps whose copy is immediate and shares what did not change. MPL-2.0, used unmodified |
| `rayon` | Reading the files at the start | Spreads the work over the processors |
| `similar` | Redlines | Text comparison |
| `svg` | Diagrams | Produces valid SVG |
| `elk-layout` | Placing the blocks and links of diagrams | Port of the Eclipse Layout Kernel in Rust: nested blocks, right-angled links, order kept. EPL-2.0, accepted for it and its parts only, used unmodified; exact version pinned |
| `calamine`, `rust_xlsxwriter` | Excel | Reading and writing, in Rust |
| `sha2` | Hashes | RustCrypto implementation |
| `base64` | Digests written in item files | Standard encoder, already used by other crates of this list |
| `pbkdf2`, `getrandom`, `subtle` | Passwords and secrets | RustCrypto and its companions: password hash, random bytes of the system, comparison in constant time |
| `openidconnect` | Sign-in with an identity provider | Checks the ID token (signature, issuer, audience, nonce), which must not be written by hand |
| `ureq`, `rustls`, `rustls-native-certs` | HTTPS towards the identity provider | Synchronous client; the only TLS in Rust with ML-KEM-1024. Its AWS-LC provider is C and assembly |
| `walkdir` | Project files | Walks through folders |
| `craft-atomic`, `craft-jsonrpc` | Safe writes, automation messages | From `storytold/craft-libs`, at a fixed revision; MIT or Apache-2.0 |

Packages of the web interface:

| Package | Use | Why this one |
|---|---|---|
| `@tabler/icons` | Icons of the item types | Only drawings, turned into data files at build time: none of its code runs in the browser. Large library, MIT, at a fixed version |

## 8. Random inputs

The Markdown converter reads text from users, so it is tested with random inputs.
`crates/tessagraph-core/tests/fuzz_md.rs` runs with the other tests: known
difficult cases, then 5,760 generated texts. It checks that the converter does not
panic, gives the same result twice, and does not produce an output out of
proportion. A [libFuzzer target](../fuzz/README.md) looks further, on the nightly
compiler.

The YAML reader and the line-by-line rewriting of files do not have such a test
yet.

## 9. Before you deliver

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
cargo audit
cargo deny check
```
