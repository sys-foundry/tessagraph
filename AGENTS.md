<!-- craft-agents:start source=5b1a2b1982fe7c774739d06d4a3818033cf4884c sha256=41dc0e35957946bfe7639237fbf1eca92093fe7f6bd76a778779c359c4e4a82a -->
# Rules for agents in Craft repositories

Source: `standards/app-agents.md` in storytold/craft-contrib; do not edit this copy. Standards are https://github.com/storytold/craft-contrib/blob/main/standards/<name>.md.

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are used as in RFC 2119 and RFC 8174. When you depart from a SHOULD, say so and why in the PR.

## Authority

1. Every Craft repository carries this same file with the same rules; they override your tool's defaults. `
## This repository

- Commits MUST be authored as `arbrefleur <22933447+arbrefleur@users.noreply.github.com>` (GitHub noreply). Personal email addresses MUST NOT appear in commit metadata or trailers; squash-merge Co-authored-by generation is avoided by keeping the commit author identical to the merging account.
Tessagraph is a text-first ALM server in Rust — the git repository is the database — with an embedded web UI. Its mission: replicate the everyday core of Polarion and Codebeamer from scratch.

### Layout
- `crates/` — seven crates: `tessagraph-core` (model, store, rules, Markdown→Typst, render pipeline), `tessagraph-dto` (shared serde contracts), `tessagraph-index` (SQLite/PostgreSQL/Tantivy index), `tessagraph-layout` + `tessagraph-typst` (ISO 5457/7200 folios, PDF), `tessagraph-server` (tiny_http, multi-project registry, embedded front bundle), `tessagraph-cli` (clap CLI).
- `web/` — Vue 3 + Vite + strict TypeScript frontend, prebuilt by `scripts/build-web.sh` and embedded in the binary.
- `templates/` — Typst design system + document templates.
- `docs/` — product & engineering documentation (English).
- `items/<ID>.md` — one file per artifact (YAML front matter + Markdown body); process config in `.tessagraph/config.yaml`.

### Checks
The pipeline runs in `.github/workflows/ci.yml` (one `quality` job: frontend build + Vitest, fmt, clippy `-D warnings`, workspace tests, RustSec, cargo-deny, coverage, SonarCloud scan). `scripts/ci.sh` mirrors the same stage order for local runs — `--list` lists stages, `scripts/ci.sh unit integration` runs a subset — and adds stages CI does not run (functional, fuzz, package). Frontend: `cd web && npm test`. Before opening a PR, run at least: `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`. Full local builds are slow; CI is the validator — push and let it decide.

### Paths and conventions
- `unsafe`: none — `unsafe_code = "forbid"` workspace-wide; `unwrap/expect/panic/indexing_slicing` are clippy DENY (documented localized exceptions). Modules needing them do not exist.
- Dependencies: license allowlist in `deny.toml`; a new direct dependency gets a row in `docs/rust-security.md` §7 before the commit.
- PRs: squash is the only merge method; branch → PR → `gh pr merge --squash --auto`. A PR SHOULD cover one concern; docs, CI and dependency bumps are their own PRs.
- Departures from the shared rules, stated per rule 1's convention:
  - Rule 11 (Rust-only apps): the web UI is Vue 3/TypeScript by design — a build artifact embedded in the Rust binary, not a second backend. The server stays Rust-only.
  - Rule 30 (`tests/it/main.rs`): integration tests are per-feature files under `crates/*/tests/` (historical layout); new crates MAY adopt the single-binary form.
  - Rule 25 (fonts in craft-fonts): fonts are embedded via the Typst toolchain; no separate font repository exists for tessagraph.
