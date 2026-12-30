# Architecture — design rationale

This document explains *why* the code is built this way, what it guarantees,
and where the limits are. It is meant to be re-read before any structural
contribution. (Companion deep-dive to the top-level `ARCHITECTURE.md`.)

---

## 1. Guiding principle

> The repository is the database. The VCS is the history. Rust holds the
> invariants. Typst holds the page.

Every decision below follows from that sentence. The goal is not to "rebuild
Polarion smaller" but to make part of what Polarion sells *unnecessary*: the
proprietary repository, the opaque baseline, the application-level audit log,
the Word export.

---

## 2. Data model

### 2.1 One artifact = one file

`items/<ID>.md` = YAML front matter (machine) + Markdown body (human).

```yaml
id: REQ-0002          # identity, unique, prefixed by type
kind: requirement     # requirement | arch | testcase | risk | defect | change | sop
title: "…"            # one line, imperative
status: approved      # workflow state
revision: 4           # incremented on every semantic mutation
owner: controls       # responsible team or role
doc: SRS              # parent document (optional)
section: 2.1 …        # section title in the rendered document
attrs: {priority: must, verification: test, asil: B}   # free attributes, typed by convention
links: [{rel: verified_by, to: TC-0002}]                # outgoing traceability
```

**Why one file per item?** Because the cost of a merge conflict is
proportional to the number of authors touching the same line. One file per
artifact makes conflicts nearly impossible and lets every change be reviewed
in isolation.

**Why Markdown rather than an embedded editor?** Because the body of a
requirement is prose. Markdown is readable in a terminal, an IDE, on GitHub —
and it diffs correctly. The final rendering is not Markdown: it is Typst.

**Accepted trade-off**: no server-enforced schema. A misspelled attribute is
not rejected at input; it is caught by `check` if configuration declares it
required.

### 2.2 Identifiers

`PREFIX-NNNN` where the prefix comes from `config.prefixes` and `NNNN` is
`max(existing) + 1`. No central counter, hence no unique row to lock — that is
what allows parallel branch work. Two branches may allocate the same ID; the
collision is *visible* at merge (two files with the same name) and resolves
like an ordinary conflict, not like silent corruption.

### 2.3 Configuration = process

`.tessagraph/config.yaml` carries the process: prefixes, state machines, link
vocabulary, required attributes, document list. Changing the process is
changing a versioned file — hence a review, a diff, a blame.

```yaml
workflow:
  draft: [in_review]
  in_review: [draft, approved]
  approved: [implemented, draft, obsolete]
  implemented: [verified, approved, obsolete]
  verified: [obsolete]
  obsolete: [draft]

links:
  verified_by:  {from: requirement, to: testcase}
  covers:       {from: testcase, to: requirement}
  derived_from: {from: requirement, to: requirement}
  mitigates:    {from: requirement, to: risk}
  implemented_by: {from: requirement, to: arch}
```

The vocabulary is **typed on both ends**. A `verified_by` link whose target is
not a testcase is a validation error, not a warning drowned in a UI.

---

## 3. Traceability

### 3.1 Outgoing links, reconstructed graph

Links are stored **once**, on the source. Incoming links are recomputed
(`graph::reverse_index`), which eliminates the most common bug class of ALM
tools: the mirror link that drifted from its original.

### 3.2 Matrix

`matrix::build(from, to)` crosses two types through the declared vocabulary,
both ways (`requirement --verified_by--> testcase` or
`testcase --covers--> requirement`). A cell has four states: `verified` (test
in verified state), `covered` (test approved/implemented), `planned` (test in
progress), empty (no trace). Cell state derives from the **test's** state, not
from a hand-entered "coverage status" field — so it cannot drift.

### 3.3 Coverage

A `priority: must` requirement is "covered" if at least one testcase traces to
it, "verified" if one of those tests is `verified`. This is the definition
used by `gate`, shown on cover pages and in the matrix. It is computed, never
stored.

---

### ADR-1 revision (v0.2)

*ADR-1 "no database" is **superseded***: the target is 10⁶ artifacts. The
repository remains the source of truth; a derived SQLite index carries query
and validation load. See `docs/scale.md`. ADR-2, 3 and 4 still hold.

## 4. Document rendering

### 4.1 Pipeline

```
items/*.md  ──(Rust)──▶  .tessagraph/build/<DOC>.json  ──(Typst)──▶  out/<KEY>-<DOC>.pdf
     │                          │
     │                          └── Markdown body converted to Typst markup
     └── template, sections, links, statistics, matrix
```

Rust does **no** page layout. It produces a *document model*: the ordered list
of a document's items, their attributes, their links, their bodies already
converted to Typst markup. Typst composes. This separation is what lets a
project change its visual identity without recompiling Tessagraph: templates
are repository files (`templates/*.typ`).

### 4.2 Markdown → Typst

In-house converter (`md.rs`, ~400 lines, zero dependencies): Typst special
character escaping, bold/italic, `code`, links, lists, headings, code blocks,
quotes. Cross-references `[[REQ-0001]]` become clickable links if the target
is rendered in the same document, inert text otherwise — never a compilation
error.

**Why not `cmarker` or a Typst package?** Because an `[[ID]]` reference must
resolve against the project model, not a generic syntax. A controlled
400-line converter is more predictable than a generic bridge to configure.

### 4.3 Templates

| Template | Use | Specifics |
|---|---|---|
| `spec.typ` | specification (requirements + architecture) | TOC, sections, requirement cards |
| `testreport.typ` | test plan and report | summary table, PASS/READY/PENDING badges |
| `risk.typ` | risk file | register, severity, mitigations, change control |
| `traceability.typ` | matrix | cover page, compact matrix, gap analysis |

`tessagraph.typ` carries the design system: typography, palette, state
semantics, cover page, item card, cross-reference chips. The only file to edit
to change the visual identity.

---

## 5. Baselines and audit

A baseline is a JSON:

```json
{"name": "v1.0", "created": "2026-11-29", "project": "ACME AEB (ACME)",
 "items": {"REQ-0001": {"revision": 3, "status": "approved", "hash": "9f2c…"}}}
```

The hash is the SHA-256 of the item's canonical representation (serialized
front matter + body). `diff` compares the tree to this JSON: added, deleted,
modified (revision or content). `gate` fails if rules do not pass, if `must`
coverage is incomplete, or if the tree drifted since the baseline.

**What it guarantees**: a release is reproducible — we can prove the delivered
PDF matches a tree state, and that this state has not moved.
**What it does not guarantee**: regulatory evidential value. Qualified
electronic signatures and third-party timestamping remain to add (see §7).

---

## 6. Technical choices

| Choice | Rejected alternative | Reason |
|---|---|---|
| Markdown files | embedded SQLite | a SQLite binary in a git repo makes diffs unreadable and review impossible |
| Rust | Go / TypeScript | single binaries, strong typing of invariants, no runtime |
| Typst | LaTeX / HTML→PDF | compiles in tens of ms, versioned fonts and templates, no 4 GB TeX distribution |
| jj (optional) | git alone | `op log` as audit journal, materialized conflicts, no staging |
| CLI + PDF | web server | v0.1: the core value is the model, not the UI; UI came later |

### Structural decisions (short ADRs)

- **ADR-1 — No database in v0.1.** Server cost (transactions, migrations,
  backups) exceeds the benefit while scale stays < 10,000 artifacts. An
  in-memory index rebuilt in < 100 ms is enough.
- **ADR-2 — Rendering is a build artifact, not a source.** No PDF is
  versioned. `out/` and `.tessagraph/build/` are git-ignored.
- **ADR-3 — Rules live in the binary, process in config.** A new rule needs a
  release; a new threshold or state does not.
- **ADR-4 — No mirror links.** One direction stored, the reverse computed.

---

## 7. Accepted limits and roadmap

### v0.1 (done)

Model, workflow, rules, matrix, baselines, gate, four Typst documents, full
CLI, 15 unit tests on the model, the Markdown converter, rules and baselines.

### v0.2 — Collaboration

- read server (HTTP + JSON) and on-the-fly rendering, without format changes;
- review comments stored as files (`comments/<ID>.yaml`) to stay in the VCS;
- `tessagraph import reqif` / `export reqif` (OEM exchange);
- automatic test mapping: `#[test]` ↔ `TC-xxxx` via a mapping file.

### v0.3 — Compliance

- electronic signature (GPG/SSH key on commits + baseline sealing);
- exportable audit trail (derived from `jj op log` + baselines);
- server-level RBAC, multi-project;
- parameterized reports.

### Non-goals

- Word-style WYSIWYG editor: the source stays text;
- supplier portal / project management: out of scope;
- binary compatibility with Polarion: exchange via ReqIF or Excel/CSV export.

---

## 8. Code map

```
crates/tessagraph-core/src/
  model.rs       WorkItem, Kind, Status, Link, front-matter parsing
  config.rs      Config, workflow, link vocabulary, documents
  store.rs       Project: loading, writing, id allocation, sections
  graph.rs       reverse index, cycle detection
  validate.rs    quality rules + coverage
  matrix.rs      bidirectional matrix, CSV export
  md.rs          Markdown → Typst
  render.rs      document model JSON + Typst invocation
  baseline.rs    SHA-256 hashing, diff, dependency-free ISO dates
crates/tessagraph-cli/src/main.rs   clap CLI (11 commands)
templates/       design system + 4 Typst templates
scripts/seed-demo.sh             reproducible demo project
```

---

## 12. What the Nov 29 session added

The sections above describe the base (model, index, surgical writes, locks,
signed filings). Since then, three layers joined, all with the same
"file = truth" logic:

- **Three-level presentation** (`present.rs`): project > type > document,
  resolved in Rust, rendered in Typst. The dispatcher is regenerated per
  document, because a Typst import must stay literal.
- **Governance**: per-type workflows (`config.workflows`), separate document
  lifecycle (`DocState`), baselines (project / document / collection),
  collections.
- **Quality**: `testrun` type, verdicts propagated to matrix and suspicion,
  `suspect.rs` for failed evidence.

---

## Current state (0.1.x) — synthesis

Seven `tessagraph-*` crates: `core` (Markdown/CSV-TOML model, store, xlsx,
seal), `dto` (shared serde contracts), `index` (SQLite/Tantivy cache,
derivable, O(log n) id access), `layout` + `typst` (ISO 5457/7200 folios,
PDF), `server` (tiny_http, multi-project `ProjectRegistry`, `Arc<Project>`
cache invalidated after writes, embedded front bundle), `cli`. The frontend is
a Vue 3 + Vite + strict TypeScript app (Tailwind v4, TipTap 3, RevoGrid) in
`web/`, prebuilt by `scripts/build-web.sh` and embedded in the binary. The UI
holds ONE reactive store; every edit goes through the deduplicated `PENDING`
queue, flushed by `Ctrl+S` (revisions rebased after send). Security:
`unsafe_code = "forbid"` everywhere, `overflow-checks = true` and
`lto = "thin"` in release, `unwrap/expect/panic/indexing_slicing` DENY in
clippy (documented localized exceptions), `deny.toml` (MIT-compatible
licenses, blocking advisories). Validated load: 20,000 objects (exhaustive
grid, search, redline, exports). Since then: `spell` (dictionary
check of item bodies, front matter skipped), a bounded MCP stdio skeleton
(rule 18, no tools yet) and arrowheads on diagram routes.
