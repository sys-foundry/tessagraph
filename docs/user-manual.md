# User manual

This manual covers the 0.1 series: the `tessagraph` command and its web
interface. If you are new, start with [Getting started](getting-started.md).

- [Installation](#installation)
- [Command reference](#command-reference)
- [Web interface](#web-interface)
- [Serving projects](#serving-projects)
- [Printed documents](#printed-documents)
- [Baselines and release gate](#baselines-and-release-gate)
- [Reviews](#reviews)
- [Excel exchange](#excel-exchange)
- [PostgreSQL](#postgresql)
- [Spell check](#spell-check)
- [Automation](#automation)
- [Troubleshooting](#troubleshooting)

## Installation

### Debian 13 package

Each release carries `tessagraph_<version>_amd64.deb` and `SHA512SUMS`. Download
both from the [releases page](https://github.com/sys-foundry/tessagraph/releases)
into the same folder, check the package, then install it:

```bash
sha512sum --check SHA512SUMS
sudo apt install ./tessagraph_*_amd64.deb
```

The package is built and tested on Debian 13 (trixie), amd64. It installs
`/usr/bin/tessagraph` and its own copy of Typst in `/usr/lib/tessagraph/typst`,
so PDF documents work right away. To remove it: `sudo apt remove tessagraph`.

### From source

You need git, a C compiler, `pkg-config`, the OpenSSL headers, current stable
Rust and Node.js 22. On Debian or Ubuntu, the system part is:

```bash
sudo apt install build-essential git libssl-dev pkg-config
```

Then build the web interface and the program:

```bash
git clone https://github.com/sys-foundry/tessagraph
cd tessagraph
bash scripts/build-web.sh
```

The result is `target/release/tessagraph`, a single file of about 55 MB that you
can copy to a folder on your `PATH`. To print documents you also need
[Typst](https://github.com/typst/typst/releases) on your `PATH`, or its location
in `TESSAGRAPH_TYPST`.

> [!NOTE]
> `cargo install --git` leaves out the web interface: `serve` then answers
> "web asset not found". Use the script above.

## Command reference

`tessagraph --help` and `tessagraph <command> --help` give every option.
`--root <folder>` selects the project and defaults to the current folder.

### Objects and links

| Command | Purpose |
|---|---|
| `init [name] [--key KEY]` | Create a project in the `--root` folder |
| `new <kind> <title>` | Create an object. Options: `--doc`, `--section`, `--owner`, `--context`, `-a key=value` |
| `list`, `show <id>` | List objects, with `--kind`, `--status` and `--doc` filters; show one with its links |
| `status <id> <status>` | Move an object to another workflow status |
| `link <from> <relation> <to>`, `unlink …` | Add or remove a link |
| `testrun record <case>`, `testrun list` | Record a test execution, for example `--verdict failed -r "2=38 ms\|OK"`; list them |
| `pid list`, `pid migrate` | Show project-wide identifiers; give one to the objects that have none |

The built-in kinds are `requirement`, `arch`, `testcase`, `risk`, `defect`,
`change` and `sop`. You can [declare others](configuration.md#object-types-schemayaml).

### Checks and analysis

| Command | Purpose |
|---|---|
| `check [--strict]` | Apply the rules. Exit code 1 on an error, or on a warning with `--strict` |
| `links check` | Check the types and the number of links of each relation. Exit code 1 on a deviation |
| `acr check`, `acr list` | Audit [acronyms](acronyms.md); list them |
| `matrix [--from kind] [--to kind] [--format csv]` | Print the traceability matrix |
| `suspects [--json]` | List objects whose evidence failed or whose links are broken |
| `stats` | Count objects by status, and show coverage |
| `gate [--baseline name]` | Release decision: rules, coverage, and drift from a baseline |

### Documents and baselines

| Command | Purpose |
|---|---|
| `render [doc] [--all] [--draft] [-o folder]` | Print documents as PDF |
| `render-redline <doc> --from A --to B -o file.pdf` | Print the differences between two states |
| `render-diagram <doc> -o file.pdf [--format a3\|a4]` | Print the [diagram](#architecture-diagrams) of a document, as PDF and SVG |
| `doc list`, `show`, `import`, `add`, `move`, `remove`, `release` | Manage the structure of a document |
| `collection list`, `show`, `new`, `query`, `members`, `release` | Manage named sets of objects |
| `baseline create`, `list`, `show`, `diff`, `verify`, `restore` | Freeze, compare and restore a state |
| `review` | Print the sealed review file |
| `export-xlsx <doc>`, `import-xlsx <file> --out <table>` | Exchange with Excel |
| `ui [--doc id] [--out file.html]` | Write a read-only copy of the project in one HTML file |

### Index and server

| Command | Purpose |
|---|---|
| `serve [--port] [--host] [--allow-host] [--projects-dir] [--accounts]` | Start the web interface |
| `account --accounts <FILE> …` | Manage [accounts, roles and journal](accounts.md) |
| `index sync`, `index rebuild`, `index status` | Maintain the local index |
| `query [--kind] [--status] [--text] [--sql]` | Search the index |
| `pg-sync`, `pg-query`, `pg-govern` | Experimental [PostgreSQL](#postgresql) commands |
| `bench` | Generate objects and [measure speed](benchmark.md) |
| `spell`, `mcp` | [Spell check](#spell-check) and [automation](#automation) |

## Web interface

![Split view: a specification on the left, a grid on the right](images/split-view.png)

The interface has three views of the same objects:

- **Document**: read and edit the specification section by section.
- **Grid**: one row per object, with editable cells and filters.
- **Diagrams**: the objects of the document and their links, laid out on sheets. Made
  for [system architectures](#architecture-diagrams). A bar changes sheet and zoom.

| Shortcut | Action |
|---|---|
| `Ctrl+S` | Save all pending changes |
| `Ctrl+K` | Open the command and search palette |
| `Alt+S` | Open or close the split view |

**Saving.** Changes wait in one queue; the `Save` button shows how many there
are. Saving sends one update per object. If somebody changed the same field in
the meantime, the server refuses and nothing is overwritten:
[Editing](editing.md) explains how.

**Side panel.** Properties and links of the selected object, its comments and
approvals, and its history.

**Data menu.** PDF of the document, of the diagrams and of a redline; Excel
export and import.

Objects that come from a [table](configuration.md#tables) are read-only in the
interface: edit the CSV or TOML file.

## Serving projects

```bash
tessagraph --root my-project serve                  # one project, port 7801
tessagraph serve --projects-dir ./projects          # several projects
```

With `--projects-dir`, each subfolder that holds a valid project becomes
available in the project selector. Its API is under `/api/p/<id>/`.

### Exposing the server

The server listens on `127.0.0.1`, so only your machine can reach it, and nobody
has to sign in. To share it, give it [accounts](accounts.md): each person signs
in, and has a role per project.

```bash
tessagraph serve --accounts /srv/tessagraph/accounts.sqlite --allow-host alm.example.org
```

`--host <address>` makes the server listen elsewhere, and `--allow-host` names the
public address of the reverse proxy that provides HTTPS. Both need `--accounts`.
If your proxy already authenticates every user, `--no-auth` accepts a server
without accounts: whoever reaches the port can then read and change the projects,
so block direct access to it with a firewall. Names in comments and approvals are
then typed by the user; they do not prove who wrote them.

The server answers only to `localhost`, to plain IP addresses and to the names
that you allow, and it refuses changes sent by a page of another site. A name
alone stands for `https://` on the usual port; give the full address when it
differs:

```bash
tessagraph serve --accounts /srv/tessagraph/accounts.sqlite --allow-host https://alm.example.org:8443
```

## Architecture diagrams

Diagrams are meant to show the architecture of a system over several sheets, as in
a set of engineering drawings: an A3 or A4 frame, an ISO 7200 title block, and
references from one sheet to another.

Each block is an object of type `arch`, and each arrow is a link. Declare a
relation between blocks, and a document to hold them, in
`.tessagraph/config.yaml`. Add these entries to the lists that are already there:

```yaml
links:
  sends_to: {from: arch, to: arch}

docs:
- id: SAD
  title: System architecture
  kinds: [arch]
  template: spec
```

Then create the blocks, link them and print the sheets:

```bash
tessagraph new arch "Front radar" --doc SAD --section "1 Perception"
tessagraph new arch "Sensor fusion" --doc SAD --section "1 Perception"
tessagraph link ARC-0001 sends_to ARC-0002
tessagraph doc import SAD
tessagraph render-diagram SAD -o out/SAD-diagram.pdf --format a3
```

![First sheet of a system architecture](images/architecture-pdf.png)

`→ F2 / B1` means that the arrow continues on sheet 2, in cell B1 of the frame.

> [!NOTE]
> The layout is automatic: blocks are sorted by section, then by number, and a new
> sheet starts when one is full. You cannot place a block by hand, put a block
> inside another, or name what travels on an arrow.
> The [roadmap](../ROADMAP.md) plans richer diagrams for 0.4.0. In a document that holds
> requirements, the same view draws the links between them.

## Printed documents

```bash
tessagraph render --all                     # out/<KEY>-<DOC>.pdf
tessagraph render SRS --draft               # watermarked, with the suffix -draft
tessagraph render-diagram SRS -o out/SRS-diagram.pdf --format a4
tessagraph render-redline SRS --from v1.0 --to worktree -o out/redline.pdf
```

`render-diagram` and `render-redline` need the document structure. If it does not
exist yet, create it with `tessagraph doc import SRS`. For a redline, a state is
a baseline name, a git or jj revision, or `worktree`.

The templates are in the `templates/` folder of the project. `tessagraph.typ`
holds the visual identity: colours, fonts and cover page. To put back the
original templates, run `render --repair-templates`; this **overwrites** your own
changes to them.

## Baselines and release gate

```bash
tessagraph baseline create v1.0
tessagraph baseline verify v1.0             # exit code 1 if something moved
tessagraph baseline restore v1.0
tessagraph gate --baseline v1.0
```

A baseline covers the project, or one document or collection with `--scope`. It
stores the hash of each object and the current git or jj revision. Restoring
reads the files from that revision, so commit before you create a baseline.
`restore` refuses to discard uncommitted changes unless you add `--force`.

`gate` fails, with exit code 1, when a rule reports an error, when a requirement
with `priority: must` is not verified, or when the project has moved since the
given baseline. In a CI job:

```bash
tessagraph check --strict && tessagraph gate
```

## Reviews

In the web interface, comment on an object, then mark it reviewed, approved or
rejected. `tessagraph review` prints the result with a digest and a seal:

```bash
tessagraph review --signer "A. Reviewer" --role "Quality manager"
tessagraph review --verify <digest> --seal <seal>
```

> [!WARNING]
> In 0.1.0, a decision taken in the web interface is stored in the object, as the
> attribute `review`. The sealed file does not show it. That file holds the first
> comment of each thread, without its replies, and the approvals sent through the
> API. It stops, without a message, at the 500 objects with the latest comments
> and at the last 200 entries of the audit trail. See the
> [roadmap](../ROADMAP.md).

The seal uses a key kept in `.tessagraph/signing.key`. Git ignores this file.
Back it up: without it, old seals can no longer be verified. The seal shows that
the content has not changed since it was sealed with this key. It is not a
qualified electronic signature.

> [!WARNING]
> Comments, approvals and history are in `.tessagraph/index.sqlite`, not in git.
> Back up this file and do not delete it. `tessagraph index rebuild` refreshes
> the index and keeps them.

## Excel exchange

```bash
tessagraph export-xlsx SRS -o out/srs.xlsx
tessagraph import-xlsx new-items.xlsx --out tables/new-items.csv
```

The export has one row per object, with one `attr.<name>` column per attribute.
The import writes a [table](configuration.md#tables) in `tables/`. It needs the
`id`, `title` and `kind` columns.

The import adds **new** objects. If an identifier already exists elsewhere in the
project, the import is refused and nothing changes, so an exported file cannot be
edited and imported again over the same objects.

## PostgreSQL

The PostgreSQL commands are experimental. They copy the index to a database and
query it. The web interface does not use PostgreSQL.

```bash
tessagraph pg-sync  --url 'postgres://user@db.example.org/tessagraph'
tessagraph pg-query --url 'postgres://user@db.example.org/tessagraph' --kind requirement
```

The connection is encrypted and the server certificate is verified. For a server
on the same machine, add `?sslmode=disable` to the address. For a test server
with a self-signed certificate, set `TESSAGRAPH_PG_VERIFY=0`.

> [!CAUTION]
> `pg-govern` is a demonstration: it writes sample accounts, a comment and an
> approval, then shows that the audit table refuses changes. Run it on a test
> database only.

## Spell check

```bash
tessagraph spell
```

The command reports words of the object texts that are missing from its small
English list, up to 20 lines, then the total. Add the vocabulary of your project
to `.tessagraph/spell.dic`, one word per line.

## Automation

`tessagraph mcp` is the starting point of a Model Context Protocol server, over
standard input and output:

```bash
tessagraph mcp --automation-read-root /srv/projects --automation-write-root /srv/projects
```

In 0.1 it offers **no tool**: every request gets the "method not found" error
(`-32601`). It refuses to start without both folders, and it refuses messages
over 1 MiB.

## Troubleshooting

| What you see | What to do |
|---|---|
| `no Tessagraph project at …` | Go to the project folder, or give it with `--root` |
| `web asset not found` in the browser | The program was built without the web interface: run `scripts/build-web.sh` |
| `cannot run typst` | Install Typst on your `PATH`, or set `TESSAGRAPH_TYPST`. The Debian package includes it |
| `no document SRS` | Create its structure: `tessagraph doc import SRS` |
| "Address already in use" | Choose another port with `--port` |
| `illegal transition` | The message lists the allowed statuses; the workflow is in `.tessagraph/config.yaml` |
| `duplicate id` | The same identifier is in two files, or in a file and a table: remove one |
| `unknown host name` | Allow the name with [`--allow-host`](#exposing-the-server) |
| `409 locked-table` | The object comes from a table: edit the file in `tables/` |
| `409 conflict` | Somebody changed the same field: reload the object and apply your change again |
