# Instructions for coding agents

These rules apply to any automated contributor. People will find the same
information, with more explanation, in [CONTRIBUTING.md](CONTRIBUTING.md). They are
based on the shared
[standards of the Craft repositories](https://github.com/storytold/craft-contrib/tree/main/standards),
whose rule numbers are quoted in some comments of the code.

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are used as in RFC 2119
and RFC 8174. When you depart from a SHOULD, say so and why in the pull request.

## This repository

- Commits MUST be authored as `arbrefleur <22933447+arbrefleur@users.noreply.github.com>` (GitHub noreply). Personal email addresses MUST NOT appear in commit metadata or trailers.

Tessagraph is a text-first ALM server in Rust — the git repository is the database — with an embedded web UI. Its goal is to cover the everyday core of Polarion and Codebeamer.

### Layout
- `crates/` — eight crates: `tessagraph-core` (model, store, rules, Markdown→Typst, render pipeline), `tessagraph-dto` (shared serde contracts), `tessagraph-index` (SQLite/PostgreSQL/Tantivy index), `tessagraph-layout` + `tessagraph-typst` (ISO 5457/7200 folios, PDF), `tessagraph-auth` (accounts, roles, sessions, journal, OpenID Connect), `tessagraph-server` (tiny_http, multi-project registry, embedded front bundle), `tessagraph-cli` (clap CLI).
- `web/` — Vue 3 + Vite + strict TypeScript frontend, prebuilt by `scripts/build-web.sh` and embedded in the binary.
- `templates/` — Typst design system + document templates.
- `docs/` — documentation, in English; [`docs/README.md`](docs/README.md) is the index. A workflow checks every link.
- `items/<ID>.md` — one file per artifact (YAML front matter + Markdown body); process config in `.tessagraph/config.yaml`.

### Checks

The pipeline runs in `.github/workflows/ci.yml` (one `quality` job: frontend build + Vitest, fmt, clippy `-D warnings`, workspace tests, RustSec, cargo-deny, coverage, SonarCloud scan). `scripts/ci.sh` mirrors the same stage order for local runs — `--list` lists stages, `scripts/ci.sh unit integration` runs a subset — and adds stages CI does not run (functional, fuzz, package). Frontend: `cd web && npm test`. Before opening a PR, run at least: `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`. Full local builds are slow; CI is the validator — push and let it decide.

### Paths and conventions
- `unsafe`: none — `unsafe_code = "forbid"` workspace-wide; `unwrap/expect/panic/indexing_slicing` are clippy DENY (documented localized exceptions). Modules needing them do not exist.
- Dependencies: license allowlist in `deny.toml`; a new direct dependency gets a row in `docs/rust-security.md` §7 before the commit.
- Pull requests are merged by squash. A PR SHOULD cover one concern; docs, CI and dependency updates are their own PRs.
- Departures from the shared standards:
  - Rust-only apps: the web UI is Vue 3/TypeScript by design — a build artifact embedded in the Rust binary, not a second backend. The server stays Rust-only.
  - One test binary: integration tests are per-feature files under `crates/*/tests/` (historical layout); new crates MAY adopt the single-binary form.
  - Shared fonts repository: fonts are embedded via the Typst toolchain; no separate font repository exists for tessagraph.
