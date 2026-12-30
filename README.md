# Tessagraph

![CI](https://github.com/sys-foundry/tessagraph/actions/workflows/ci.yml/badge.svg)
![Quality Gate](https://sonarcloud.io/api/project_badges/measure?project=sys-foundry_tessagraph&metric=alert_status)
![Coverage](https://sonarcloud.io/api/project_badges/measure?project=sys-foundry_tessagraph&metric=coverage)
[![Reviewed by CodeRabbit](https://img.shields.io/coderabbit/prs/github/sys-foundry/tessagraph?style=flat-square&label=Reviewed%20by%20CodeRabbit&logo=coderabbit)](https://coderabbit.ai)
![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT_OR_Apache--2.0-2b3630.svg)
![Latest release](https://img.shields.io/github/v/release/sys-foundry/tessagraph?style=flat-square&color=3b5bdb&label=latest%20release)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-2b47b5?style=flat-square&logo=rust&logoColor=white)
![No account, no telemetry](https://img.shields.io/badge/privacy-no_account_·_no_telemetry-2f9e44?style=flat-square)
![Validated on 20 000 objects](https://img.shields.io/badge/validated%20on-20%20000%20objects-2f9e44?style=flat-square)

**Tessagraph** is a requirements-management and traceability platform (ALM)
built from scratch in Rust: the version-controlled repository (git) **is** the
database. One typed Markdown file per object, `CSV/TOML` tables for large
repositories, a rebuildable derived index (SQLite + Tantivy), printable Typst
documents on ISO folios, and a Vue 3 web UI served by a single binary. No
external server, no CDN — `git diff` shows exactly what the UI did.

## Mission

Replicate the everyday core of **Polarion** and **Codebeamer** from scratch —
as free software, with plain files as the single source of truth:

| Capability | Polarion / Codebeamer | Tessagraph |
|---|---|---|
| Requirements, test cases, risks, defects | LiveDB / tracker items | One `.md` file per object (YAML front matter) |
| Traceability links & coverage | WorkItem links, traces | Typed links in front matter, forward + backward, SQL-validated |
| Documents & baselines | Documents, baselines | Typst documents, frozen baselines, redline diff (PDF + inline) |
| Review workflow | Workflows, approvals | Configurable per-kind workflows, comments, approvals, append-only audit trail |
| Diagrams | — | ISO 7200 folio diagrams (SVG + PDF), arrowheads on every route |
| Deployment | Java stack, server licence | One ~20 MB binary, `--projects-dir` multi-project, optional PostgreSQL for teams |

Languages of the project: **Rust** (server, CLI, index, layout engine, PDF
pipeline), **TypeScript + Vue 3** (web UI, embedded in the binary),
**Typst** (document templates), **SQL** (SQLite and PostgreSQL backends).
WebAssembly is the planned path for richer embedded tooling.

## Why Tessagraph

- **Sovereignty**: your requirements live in files you own, in git, readable
  in a text editor. No account, no telemetry, no phone-home — ever.
- **Reviews stay reproducible**: baselines freeze the tree and capture the
  VCS revision; redlines compare any two states as PDF or inline diff.
- **Scales**: validated on a 20 000-object generated corpus; the derived
  index can be rebuilt at any time (`tessagraph index rebuild`).

## Features

- **SSOT Markdown/CSV**: one object = one `.md` file; `tables/` for
  thousands of rows; the index is derived, never authoritative.
- **Multi-project**: `--projects-dir` serves several projects from one
  binary (`/api/p/<id>/...`), with a guard against losing in-flight edits.
- **Nested workspaces**: versioned document tree (JSON), lossless moves.
- **Split View**: two synchronized panels (Document / Grid / Diagram), one
  PENDING queue, `Ctrl+S` saves everything as one PATCH per object.
- **Redline**: inline word-level diff in the editor and PDF export between
  two baselines or VCS revisions.
- **Documents**: Typst templates, ISO 5457 folios / ISO 7200 title block,
  A3/A4, watermarked uncontrolled drafts, Excel/HTML/DOCX exports.
- **Governance**: accounts, roles, comments, approvals, append-only audit
  trail (PostgreSQL backend for team deployments).
- **Traceability analytics**: coverage (must/verified, forward + backward
  paths), suspect artefacts, impact analysis, cycle detection.
- **Spell check**: `tessagraph spell` reports words missing from the built-in
  English dictionary in item bodies (YAML front matter is skipped); a project
  teaches its own terms in `.tessagraph/spell.dic`.
- **Automation (experimental)**: `tessagraph mcp` is a bounded JSON-RPC stdio
  skeleton — 1 MiB per line, refuses to start without explicit read and write
  roots; no tools are exposed yet.

## Architecture

A tour of the crates, the data model and the request lifecycle lives in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Short version:

```
items/*.md + tables/  →  derived index (SQLite + Tantivy)  →  HTTP API (tiny_http)
        ↓ git/jj is the store            ↓ optional             ↓
   governance (PostgreSQL)        PostgreSQL backend      Vue 3 UI (embedded)
                                                          ↓
                                              Typst → PDF / SVG (ISO folios)
```

## Quality & testing

The test suite is a first-class deliverable — bugs are caught before
features:

- **Coverage**: 86.9 % of lines project-wide, measured by SonarCloud on every
  PR (target ≥ 90 % on Rust code); the quality gate also tracks ratings,
  duplication and hotspot review on new code.
- **Integration, not mocks**: the SQL validator runs its nine finding codes
  against real data; `PgStore` runs against a real PostgreSQL service in
  CI; Typst renders are compiled for real (PDF, watermarked drafts, ISO
  7200 diagrams, redlines).
- **Concurrency**: SSE streams, long-poll feeds and diagram rendering are
  exercised under parallel test threads (a real PID-shared temp-dir race
  was found and fixed this way).
- **Front**: Vitest on the reactive store (PENDING queue, coalescing,
  lossless doctree edits) and the typed API layer (multi-project routing,
  bounded concurrency, pagination).
- Every PR runs: fmt, clippy (`-D warnings`), the full workspace tests,
  the frontend build + Vitest, RustSec audit, cargo-deny, and the
  SonarCloud quality gate. Squash-only, auto-merged.

## Documentation

| Guide | Content |
|---|---|
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | crates, data model, request lifecycle, rendering, security posture |
| [docs/user-manual.md](docs/user-manual.md) | install, CLI reference, web UI, PDF, spell check, automation |
| [docs/ci.md](docs/ci.md) | what the pipeline runs, and how to run it locally |
| [docs/editing.md](docs/editing.md) | who writes what, where |
| [docs/scale.md](docs/scale.md), [docs/benchmark.md](docs/benchmark.md) | scaling model and measured numbers |
| [docs/rust-security.md](docs/rust-security.md) | Rust code-security rules applied to this workspace |
| [ROADMAP.md](ROADMAP.md) | planned work after the current release |
| [SECURITY.md](SECURITY.md) | vulnerability reporting, supported versions |

## Install

From source (current stable Rust — CI builds on stable), or grab the Debian
package from the releases page (`tessagraph_<version>_amd64.deb`, which
installs `/usr/bin/tessagraph` only):

```sh
cargo install --git https://github.com/sys-foundry/tessagraph
# print-ready documents need the typst binary on PATH (or TESSAGRAPH_TYPST)
tessagraph --root ./my-project serve --port 8080
```

Multi-project: `tessagraph serve --projects-dir ./projects --port 8080`.
Team deployment: `tessagraph pg-sync / pg-query / pg-govern` against a
PostgreSQL URL (TLS with certificate verification by default).

The server listens on `127.0.0.1` only: the API has no authentication. Put an
authenticating proxy in front of it before using `--host` to expose it.

## Contributing

Third-party contributions are welcome — the codebase is small, heavily
tested and deliberately dependency-light. Read
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) first; pick an issue or
propose one; every change goes through the same PR gate as the
maintainers' (CI must stay green, no direct pushes to `main`).
Documentation is English-only.

## Licence

Dual-licensed MIT OR Apache-2.0 (see [LICENSE](LICENSE) /
[LICENSE-APACHE](LICENSE-APACHE)). All documentation is in English.
