# Architecture

Tessagraph is one program with an embedded web interface. One choice shapes the
rest: **the git repository is the database**. The files hold the content, and
everything that can be computed from them is only a cache.

## Overview

```
┌───────────────────────────── tessagraph ─────────────────────────────┐
│                                                                      │
│  tessagraph-cli                    tessagraph-server                 │
│  commands, spell check, gate       HTTP API, live events,            │
│                                    embedded web interface            │
│         │                                 │                          │
│         └────────────────┬────────────────┘                          │
│                          ▼                                           │
│  tessagraph-core     objects, rules, documents, baselines, seal      │
│  tessagraph-index    SQLite index, PostgreSQL copy                   │
│  tessagraph-layout   diagrams on sheets (SVG)                        │
│  tessagraph-typst    diagrams and redlines as PDF                    │
│  tessagraph-dto      data exchanged with the web interface           │
└──────────────────────────────────────────────────────────────────────┘
          │                      │                         │
          ▼                      ▼                         ▼
   items/, tables/        .tessagraph/              typst (program)
   source of truth        index and settings        PDF output
```

## Crates

| Crate | Role |
|---|---|
| `tessagraph-core` | Object model, configuration, validation, Markdown to Typst, document rendering, baselines, Excel, seal |
| `tessagraph-index` | SQLite index with queries, validation and coverage; experimental PostgreSQL backend in `pg.rs` |
| `tessagraph-server` | HTTP API on `tiny_http`, full-text search with Tantivy, live events, several projects, embedded files |
| `tessagraph-auth` | Accounts, roles per project, sessions, journal, sign-in through OpenID Connect; knows nothing of the projects |
| `tessagraph-cli` | The `tessagraph` command, on the same core as the server |
| `tessagraph-layout` | Architecture diagrams, or any graph of linked objects, cut into sheets, with cross-references; same input, same drawing |
| `tessagraph-typst` | Title block, sheets and redlines, compiled by the `typst` program |
| `tessagraph-dto` | Types of the data sent to the web interface, mirrored in `web/src/api.ts` |

`crates/tiny_http` is a copy of a third-party HTTP library, outside the
workspace. `web/` holds the Vue 3 interface, in strict TypeScript.
`scripts/build-web.sh` builds it, then the Rust compiler embeds it.

## Where data lives

| Data | Place | Can be rebuilt from the files |
|---|---|---|
| Objects and links | `items/*.md`, `tables/` | They are the source |
| Document structure, collections, baselines, settings | `.tessagraph/`, `collections/` | They are the source |
| Index of objects, attributes and links | `.tessagraph/index.sqlite` | Yes, with `tessagraph index rebuild` |
| Current version of the project, link graph | Memory of the server | Yes, when the server starts |
| Full-text search | Memory of the server | Yes, when the server starts |
| Comments, approvals, history of changes | `.tessagraph/index.sqlite` | **No** |

Links are stored once, on the object they start from. The links that arrive on an
object are always computed.

The PostgreSQL backend holds the same derived index, plus accounts, comments,
approvals and an audit table that a trigger protects against changes and
deletions. The command line can reach it; the web server does not use it yet.
[ADR-005](adr-005-storage.md) describes the target.

## Life of a request

1. The server accepts a connection and handles it in its own thread.
2. `/api/projects` answers for the whole server. `/api/p/<id>/…` selects one
   project; an unknown project is refused.
3. The method and the path select a handler.
4. A write checks the workflow, refuses a field that somebody else changed in the
   meantime, rewrites only the lines that need it, updates the index, and sends
   an event to the open pages.

Requests read an immutable version of the project, and a write publishes the
next one: readers do not wait. See [Scaling](scale.md#the-web-server).

In the browser, all changes wait in one queue. Saving sends one update per
object. See [Editing](editing.md).

## Rendering

Rust prepares a JSON model of the document: ordered objects, resolved links,
expanded acronyms, texts converted from Markdown to Typst. A Typst template lays
it out, and the `typst` program produces the PDF. Rust never decides how a page
looks, so a project can change its templates without a new build.

Diagrams follow another path: `tessagraph-layout` spreads the graph over A3 or A4
sheets and draws the SVG that the browser shows; `tessagraph-typst` adds the
frame (ISO 5457) and the title block (ISO 7200) for the PDF.

Blocks and links are placed by `elk-layout`, a Rust port of the Eclipse Layout
Kernel, behind the `LayoutEngine` trait. Blocks keep the order they have in the
sheet, so a new block does not shuffle the others. This library is under EPL-2.0,
used unmodified: `deny.toml` accepts that licence for it and its parts only.

## Security

- The server listens on `127.0.0.1` unless `--host` says otherwise. Shared, it
  needs [accounts](accounts.md): the role is checked before the project is opened,
  so its cost does not depend on the size of the project.
- Accounts, roles, sessions and the journal are in one SQLite file of the server.
  They are not project data: they are neither in git nor in PostgreSQL.
- Requests for an unknown host name, and changes sent by a page of another site,
  are refused. This stops DNS rebinding and cross-site requests.
- The page is served with a strict content security policy: scripts come only
  from the program itself, and nothing is loaded from another site.
- Template and document paths cannot leave the project folder.
- Connections to PostgreSQL are encrypted and check the server certificate. The
  key exchange resists quantum computers when the server allows it: see
  [Cryptography](cryptography.md).
- `unsafe` code is forbidden in all first-party crates.
- `tessagraph mcp` refuses to start without its two folders, limits each message
  to 1 MiB and gives access to no file.

The detailed rules are in [Rust code security](rust-security.md).

## Tests

| Part | What is tested |
|---|---|
| Core | Object model, YAML, import, baselines, rules; random inputs on the Markdown parser |
| Index | Each validation code against sample projects; PostgreSQL against a real server |
| Server | The HTTP routes, edit conflicts, trash, several projects, parallel requests |
| Command line | The real program on temporary projects, with real PDF output |
| Web interface | The change queue and the API layer; browser tests that run locally |

[Continuous integration](ci.md) lists what runs on each pull request.
