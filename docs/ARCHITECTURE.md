# Architecture

Tessagraph is a single-binary ALM (Application Lifecycle Management) server
with an embedded web UI. Its defining choice: **the git repository is the
database**. Everything else is derived, disposable, or governance data that
lives elsewhere on purpose.

## System overview

```
┌────────────────────────────────────────────────────────────────────┐
│                        tessagraph binary                           │
│                                                                    │
│  tessagraph-cli            tessagraph-server                       │
│  ├─ new / link / status    ├─ tiny_http, thread per request        │
│  ├─ render (Typst PDF)     ├─ /api/* routes (handle_inner)         │
│  ├─ render-diagram         ├─ /api/p/<id>/* multi-project routing  │
│  ├─ spell / mcp (stdio)    ├─ SSE hub (events, presence, replay)   │
│  └─ pg-* (team backend)    └─ web UI (Vue 3 bundle, embedded)      │
│                                                                    │
│  tessagraph-core (model, config, render, doclib, baseline, seal)   │
│  tessagraph-index (SQLite + Tantivy derived index, SQL validator)  │
│  tessagraph-layout (ISO 7200 folio graphs)  tessagraph-typst (PDF) │
│  tessagraph-dto (serde contract shared with the TypeScript layer)  │
└────────────────────────────────────────────────────────────────────┘
```

## Crates

| Crate | Role | Notable properties |
|---|---|---|
| `tessagraph-core` | Object model (`WorkItem`), config, YAML, Markdown/TOML/CSV import, document rendering, baselines, doclib, seal | `#![forbid(unsafe_code)]`, hardened indexing |
| `tessagraph-index` | Derived index: SQLite (+ in-memory) and Tantivy full-text; SQL-based validation and coverage; PostgreSQL backend (`pg.rs`) for governance | Same query surface on every backend |
| `tessagraph-server` | HTTP API, SSE hub, multi-project registry, static bundles | No framework; bounded indices everywhere |
| `tessagraph-cli` | User-facing commands (init, new, link, render, review, spell, mcp, …) | Drives the same core as the server; `mcp` is a stdio JSON-RPC skeleton |
| `tessagraph-layout` | Traceability graphs partitioned into ISO 7200 folios (SVG) | Deterministic layout, pure functions |
| `tessagraph-typst` | PDF composition, redline, folio pages | Delegates to the `typst` binary |
| `tessagraph-dto` | Typed serde contracts mirrored by `web/src/api.ts` | Compile-time parity front ↔ back |
| `web/` | Vue 3 + Vite + TypeScript strict UI | Embedded in the binary at build time |

## Data model

- **Artefacts** (requirements, test cases, risks, …) are one Markdown file
  each (`items/REQ-0001.md`), YAML front matter + body. Bulk data lives in
  `tables/*.csv|toml`. Git (or jj) is the store; nothing else is saved.
- **Derived index** (`.tessagraph/index.sqlite` + Tantivy): rebuilt from
  files at any time, invalidated after every write.
- **Governance** (accounts, roles, comments, approvals, audit trail) exists
  only in the PostgreSQL backend — it cannot be derived from files. The
  audit table is append-only, enforced by trigger.
- **Documents** are views: `.tessagraph/docs/<id>.yaml` declares sections
  and part structure; rendering resolves items, labels, links, backlinks,
  acronyms and captions.

## Request lifecycle

1. `serve_registry` accepts a connection, spawns a thread.
2. `/api/projects` (registry-level) or `resolve_request` maps
   `/api/p/<id>/...` to the project's `App`; unknown scopes are refused.
3. `handle_inner` dispatches on method + path to typed handlers.
4. Writes go through the CLI binary or direct file edits, invalidate the
   project cache, and publish an SSE event; the UI holds a PENDING queue
   and saves one coalesced PATCH per object on `Ctrl+S`.

## Rendering pipeline

`render_template_json` builds a typed JSON document model (relabelled IDs,
acronym expansion, captions, verdicts) and hands it to a Typst template;
the `typst` binary compiles it to PDF. Diagrams go through
`tessagraph-layout` (partition into folios, match connectors across pages)
to SVG and PDF folios with an ISO 7200 title block; every route polyline
carries an SVG arrowhead marker, defined once per folio. Uncontrolled
drafts are watermarked and suffixed `-draft`.

## Testing strategy

Tests are treated as a product feature: the suite exists to find bugs
before users do — and it has (races in diagram rendering, a lost column on
XLSX import, an off-by-one on HTML image sources, a mis-ordered audit
record, a role silently ignored on account update).

- **Core**: model, YAML, import (md/xlsx), baselines, schema, config —
  unit + fixture-driven, aligned with observed behaviour.
- **Index**: the SQL validator runs all nine finding codes (E-L001…W-R002)
  against seeded projects; `raw()` covers every column conversion.
- **PostgreSQL**: `PgStore` integration tests against a CI `postgres:16`
  service (`TESSAGRAPH_PG_URL`); skipped cleanly when absent; sync,
  queries, coverage, governance, append-only audit.
- **Server**: route-level tests with `tiny_http::TestRequest` (no
  sockets): every literal route, patch conflict semantics, trash, static
  bundles, multi-project guard. Concurrency-sensitive paths (SSE, diagram
  temp dirs) run under parallel threads.
- **CLI**: user-level tests via `CARGO_BIN_EXE_tessagraph`, including real
  Typst compiles (PDF, draft watermark, ISO 7200 diagram, redline).
- **Front**: Vitest on the store and API layer with mocked fetch — PENDING
  queue semantics, lossless doctree mutations, bounded concurrency.
- **Gate**: fmt, clippy `-D warnings`, workspace tests, Vitest, RustSec,
  cargo-deny, SonarCloud quality gate on every PR; squash merge only.

## Security posture

`#![forbid(unsafe_code)]` on the core crates; bounded index arithmetic
documented per-site; strict CSP on the web bundle (`default-src 'self'`,
no external origins); template paths confined to `templates/`;
PostgreSQL TLS with certificate verification by default; the web server
listens on the loopback address unless `--host` says otherwise. The MCP stdio entry point refuses to start
without both automation roots (rule 18) and bounds each JSON-RPC line to
1 MiB; it exposes no file access.

## Road

Closing the gap with Polarion / Codebeamer, in priority order: richer
workflow scripting and Live-Doc-style publication, per-baseline review
queues and signature flows, OSLC / ReqIF interchange, richer diagram
editing, and Wasm-embedded tooling. The plain-file store is
non-negotiable: an ALM whose data you cannot read in a text editor is a
trap.
