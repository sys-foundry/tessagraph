# Tessagraph — user manual

Covers the 0.1.x line: the `tessagraph` binary (CLI plus local server) and
the embedded web UI.

## 1. Installation

### Debian 13 package

Every release attaches `tessagraph_<version>_amd64.deb` (see the releases
page for the exact file name) and `SHA512SUMS`. Download both into the same
folder, check the package, then install it:

```bash
sha512sum --check SHA512SUMS
sudo apt install ./tessagraph_<version>_amd64.deb
```

The package is built and tested on Debian 13 (trixie), amd64. It installs
`/usr/bin/tessagraph` and the Typst version it was tested with, in
`/usr/lib/tessagraph/typst`, so PDF rendering works right away. Set
`TESSAGRAPH_TYPST=/path/to/typst` to use another one. Uninstall:
`sudo apt remove tessagraph`.

### From source

```bash
cargo install --git https://github.com/sys-foundry/tessagraph
```

Current stable Rust (workspace edition 2021).

## 2. Quick start

```bash
# create a project (the key prefixes ids and file names)
tessagraph init my-project --key DEMO

# create and link two requirements
tessagraph --root my-project new requirement "First requirement"
tessagraph --root my-project new requirement "Second requirement" --doc SRS --section 1.1
tessagraph --root my-project link REQ-0002 derived_from REQ-0001

# start the web UI (default port 7801)
tessagraph --root my-project serve --port 8080
```

Open http://localhost:8080 in a browser. `--root` is a global flag (default:
the current directory), so it works before or after the subcommand.

The server listens on `127.0.0.1` only, because the API has no authentication.
`--host <address>` exposes it: use it behind an authenticating proxy.

Multi-project: `tessagraph serve --projects-dir ./projects --port 8080` —
every valid subdirectory becomes an independent project, served under
`/api/p/<id>/...`.

## 3. Command reference

| Command | What it does |
|---|---|
| `init [name] [--key KEY]` | create a repository |
| `new <kind> <title> [--doc] [--section] [--owner] [--context] [-a k=v]` | create a work item (`requirement`, `arch`, `testcase`, `risk`, `defect`, `change`, `sop`) |
| `list [--kind] [--status] [--doc]`, `show <id>` | list items; show one with its body and traceability |
| `link <from> <rel> <to>`, `unlink <from> <rel> <to>` | add or remove a traceability link |
| `check`, `links check`, `acr check`, `stats`, `gate` | validation, metamodel and acronym audits, statistics |
| `query`, `index` | query the derived index; rebuild it |
| `testrun record <case> [--verdict] [-r "2=38 ms\|OK"]`, `testrun list` | record or list test executions |
| `render [doc] [--all] [-o out] [--draft] [--repair-templates]` | render documents to PDF with Typst |
| `render-redline <doc> --from A --to B -o out.pdf` | redline PDF between two baselines or VCS revisions (`worktree` for the current state) |
| `render-diagram <doc> -o out.pdf [--format a3\|a4]` | traceability diagram as ISO 7200 folios (SVG + PDF) |
| `baseline`, `doc`, `collection` | freeze and verify snapshots, document structure, collections |
| `review [-o out/dossier-review.pdf] [--signer] [--role] [--verify DIGEST] [--seal]` | signed review dossier; verify a digest or its seal |
| `export-xlsx <doc> [-o]`, `import-xlsx <file> [--out]` | Excel round-trip |
| `serve [--port] [--projects-dir]` | local server with the embedded web UI |
| `pg-sync`, `pg-query`, `pg-govern` | PostgreSQL backend for team deployments |
| `spell` | dictionary check of item bodies (section 6) |
| `mcp --automation-read-root R --automation-write-root W` | automation entry point, experimental (section 7) |

`tessagraph --help` and `tessagraph <command> --help` are authoritative.

## 4. The web UI

- **Topbar and contextual sub-bar**: the available commands change with the
  active view; the `Ctrl+K` palette filters commands by label and view.
- **Three views**: Document (TipTap editor), Grid (RevoGrid, cell editing),
  Diagrams (paginated ISO A3/A4 SVG with zoom controls).
- **Split View** (`Alt+S`): two independent panels (document, view or
  selection) with `A → B` linking between selections.
- **Save**: every edit stacks in one `PENDING` queue; `Ctrl+S` flushes it as
  one coalesced PATCH per object, and the status bar reports what was saved.
- **Approvals, Baselines, Redline**: review queue and threads, baseline freeze
  (project or document), revision PDF between two references.
- **Data**: Excel export of the current document; Excel import re-ingested as
  `tables/<name>.csv` (fresh ids required, a duplicate is refused); objects
  coming from `tables/` are read-only (`409 locked-table`) — editing goes
  through the source file.
- **PDF**: document export, A3/A4 diagrams and redlines are served by the
  binary itself — no CDN, no external service.

## 5. PDF rendering

```bash
tessagraph --root my-project render --all -o my-project/out
tessagraph --root my-project render SRS --draft -o my-project/out
tessagraph --root my-project render-diagram SRS -o out/SRS-diagram.pdf --format a4
tessagraph --root my-project render-redline SRS --from baseline-A --to worktree -o out/redline.pdf
```

Drafts are watermarked, suffixed `-draft` and stamped with the moment they
were taken: they are for publication review only. Templates live in the
project's `templates/`; `--repair-templates` reinstalls the bundled ones.

## 6. Spell check

```bash
cd my-project
tessagraph spell
```

Reports words that are not in the built-in English starter dictionary, one
line per occurrence (`items/REQ-0001.md: quikly`), capped at 20 lines, then
the total count. YAML front matter is not scanned. `spell` reads the project
in the **current directory**: run it from the project root. A project teaches
its own vocabulary in `.tessagraph/spell.dic`, one word per line:

```
braking
quikly
```

## 7. Automation (experimental)

`tessagraph mcp` starts a bounded JSON-RPC skeleton on stdin and stdout:

```bash
tessagraph mcp --automation-read-root /srv/projects --automation-write-root /srv/projects
```

It refuses to start (exit code 2) unless **both** roots are given, rejects any
line larger than 1 MiB, and exposes **no tools yet**: every request carrying a
method and an id answers with the JSON-RPC error `-32601`, and notifications
get no answer. The server tools will arrive behind the same contract.

## 8. Troubleshooting

| Symptom | Cause and fix |
|---|---|
| `cannot run typst` | the Debian package includes `typst`; otherwise install it on `PATH` or set `TESSAGRAPH_TYPST` |
| "address already in use" | the port is taken — pick another `--port` (the default is 7801) |
| PDF not regenerated | templates live in the project's `templates/`; re-run `render` after editing them |
| `409 locked-table` | the object comes from `tables/` — edit the source CSV or TOML, not the UI |
| `spell` reports nothing, or the wrong project | it reads the current directory — `cd` to the project root first |
| `mcp` exits with code 2 | both `--automation-read-root` and `--automation-write-root` are required |
