# User manual

This manual covers the 0.2 series: the `tessagraph` command and its web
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

Each release carries `tessagraph_<version>_amd64.deb`, `SHA512SUMS` and, from
0.2.0, its two signatures, `SHA512SUMS.mldsa87.sig` and `SHA512SUMS.p384.sig`.
Download them from the [releases page](https://github.com/sys-foundry/tessagraph/releases)
into the same folder, and [check the download](#check-a-download). Then install the
package:

```bash
sudo apt install ./tessagraph_*_amd64.deb
```

The package is built and tested on Debian 13 (trixie), amd64. It installs
`/usr/bin/tessagraph` and its own copy of Typst in `/usr/lib/tessagraph/typst`,
so PDF documents work right away. To remove it: `sudo apt remove tessagraph`.

### Check a download

`SHA512SUMS` shows that the package arrived intact. From version 0.2.0, two
signatures also show that it comes from this project: `SHA512SUMS.mldsa87.sig`,
which resists quantum computers, and `SHA512SUMS.p384.sig`, a classical one.
Check both, with OpenSSL 3.5 or later, as in Debian 13. Copy the two public keys of
[`docs/release-keys`](release-keys) into the folder of the download, then, from
that folder:

```bash
openssl pkeyutl -verify -rawin -pubin -inkey mldsa87.pub.pem \
  -in SHA512SUMS -sigfile SHA512SUMS.mldsa87.sig &&
openssl dgst -sha384 -verify p384.pub.pem \
  -signature SHA512SUMS.p384.sig SHA512SUMS &&
sha512sum --check SHA512SUMS
```

The answers are `Signature Verified Successfully`, `Verified OK`, and the name of
the package followed by `OK`, or its translation. If one is missing, do not install
the package. For 0.1.0, which has no signatures, run the last command only.

Take the public keys once and keep them: a key that changes without a word in the
[changelog](../CHANGELOG.md) is a reason not to install.

### Container image

See [Docker](docker.md).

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
| `suspects [--json]` | List [suspect objects](#suspect-objects): failed evidence, broken links, changed targets |
| `links accept <from> [to]` | Accept what the targets of an object say now. `--missing` records the links that never were |
| `stats` | Count objects by status, and show coverage |
| `gate [--baseline name]` | Release decision: rules, coverage, and drift from a baseline |

`check` also reads the documents and collections. When one of them lists an object
that does not exist, bring back the file of the object from git, or remove it from
the list: `tessagraph doc remove <doc> <object>` for a document, its line in
the file of the collection, in `collections/`.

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

The menu on the left leads to four places:

- **Home**: the last document you opened, the items still in draft or waiting for
  a review, and the items by type.
- **Documents**: the text of a document. Its outline, in the menu, goes straight
  to a section or an item.
- **All items**: every item of the project in one table, with filters by status
  and type.
- **Traceability**: what each item is linked to, and what has no link yet.

A document can be shown in three ways, with the buttons above it:

- **Text**: read and edit the specification section by section.
- **Table**: one row per item, with editable cells.
- **Diagram**: the items and their links, laid out on A3 or A4 sheets. Made for
  [system architectures](#architecture-diagrams). A bar changes sheet and zoom.

![Traceability: what each requirement is linked to](images/traceability-view.png)

**Search.** One search covers the titles and texts of the whole project, the
documents and the main places. Open it from the top bar or with `Ctrl+K`.

| Shortcut | Action |
|---|---|
| `Ctrl+K` | Search, or go to a document |
| `Ctrl+S` | Save all pending changes |
| `Alt+S` | Show two documents side by side |
| `Esc` | Close what is open |

**Saving.** Changes wait in one queue; the top bar shows how many there are, and
`Discard` drops them. Saving sends one update per item. If somebody changed the
same field in the meantime, the server refuses and nothing is overwritten:
[Editing](editing.md) explains how.

**Side panel.** Properties and links of the selected item, its comments and
approvals, and its history.

**Export or import.** PDF of the document, of the diagram and of the changes
between two versions; Excel export and import.

Objects that come from a [table](configuration.md#tables) are read-only in the
interface: edit the CSV or TOML file.

### Administration

![Administration: the life cycle of an item](images/administration.png)

**Administration**, at the bottom of the menu, changes the settings of the open
project without editing its files:

| Page | What it changes |
|---|---|
| General | Name and main colour of the project |
| Item types | Names and icons of the types, their fields and which are required; new types |
| Life cycle | Statuses that may follow each other, for all types or for one |
| Links | Words shown for each relation; new relations |
| Documents and PDF | Template of each document, header, footer, paper and draft banner |
| Projects | New project, deletion. Only with `--projects-dir` |
| People, Roles, Journal, My access tokens | Only on a server with accounts: see [Accounts, roles and journal](accounts.md#in-the-web-interface) |
| Server | Version, and what to back up |

The changes of the project are listed in words at the bottom of the page. Nothing
is written before `Apply`. If somebody else changed the settings since you opened them, they
are not overwritten: `Cancel` shows theirs.

The settings are written in `.tessagraph/config.yaml`, `.tessagraph/schema.yaml` and
`.tessagraph/docs/`, and your comments in `config.yaml` stay. Commit these files with git, like any
other change. Removing a type or a relation is done
[in the files](configuration.md).

> [!NOTE]
> With accounts, only the administrators of a project change its settings. Without
> them, whoever can reach the server can: see [Exposing the server](#exposing-the-server).

## Serving projects

```bash
tessagraph --root my-project serve                  # one project, port 7801
tessagraph serve --projects-dir ./projects          # several projects
```

With `--projects-dir`, each subfolder that holds a valid project becomes
available in the project selector. Its API is under `/api/p/<id>/`. The name of the
subfolder is this `<id>`: use only `a-z`, `0-9` and `-`. Other folders are ignored,
with a warning.

### Exposing the server

The server listens on `127.0.0.1`, so only your machine can reach it, and nobody
has to sign in. To share it, give it [accounts](accounts.md): each person signs
in, and has a role per project.

```bash
tessagraph serve --accounts /srv/tessagraph/accounts.sqlite --allow-host alm.example.org
```

`--host <address>` makes the server listen elsewhere, and `--allow-host` names the
public address of the reverse proxy that provides HTTPS: see the
[example for nginx](cryptography.md#web-server). Both need `--accounts`.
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

Each block is an object of type `arch`, and each arrow is a link between two objects
of the document. A link to an object outside the document is not drawn. Declare a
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

If the project has its own types, in `.tessagraph/schema.yaml`, the relation must be
declared in that file: `link` then refuses a relation that is only in `config.yaml`.

Then create the blocks, link them and print the sheets:

```bash
tessagraph new arch "Front radar" --doc SAD --section "1 Perception"
tessagraph new arch "Sensor fusion" --doc SAD --section "1 Perception"
tessagraph link ARC-0001 sends_to ARC-0002
tessagraph doc import SAD
tessagraph render-diagram SAD -o out/SAD-diagram.pdf --format a3
```

In `link`, use the identifiers that the two `new` commands printed. Run `doc import`
once only, to create the structure of the document: run again, it rebuilds that
structure, and its revision and release are lost.

![First sheet of a system architecture](images/architecture-pdf.png)

`→ F2 / B2` means that the arrow continues on sheet 2, in cell B2 of the frame.

> [!NOTE]
> The layout is automatic. Blocks are sorted by the `section` written in each object,
> then by identifier, in alphabetical order: `10 Radar` comes before `2 Camera`.
> `doc move` does not change that field, so it does not move a block to another
> sheet. A sheet holds eight blocks with `render-diagram`, but six in the web interface
> and in the PDF that it exports, so sheet numbers can differ. You cannot place a block by hand, put a block inside
> another, or name what travels on an arrow.
> The [roadmap](../ROADMAP.md) plans richer diagrams for 0.4.0 and 0.6.0. In a document that holds
> requirements, the same view draws the links between them.

![Diagram view of a specification, with the links between its items](images/diagram-view.png)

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

Diagrams are printed on A3 or A4 sheets in landscape, with the frame, grid and
marks of ISO 5457 and the title block of ISO 7200. The title block takes the
owner, the people and the code from the file `.tessagraph/docs/<DOC>.yaml`:

```yaml
attrs:
  legal_owner: ACME
  doc_code: ACME-SAD-001
  creator: Camille Martin
  approver: Dominique Leroy
```

Without them, the owner is the name of the project, the code is `KEY-DOC`, and the
people stay empty: the command tells you so, because ISO 7200 asks for them. The
names are printed as written; they do not prove an approval. Print at 100 %, without
"fit to page". Most printers cannot reach the edge of the sheet, where the trimming
marks are.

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

`doc release` and `collection release` write the name of the baseline into the
file of the document or collection. The baseline ignores this mark, so `verify`
still succeeds after a release.

`gate` fails, with exit code 1, when a rule reports an error, when a requirement
with `priority: must` is not verified, or when the project has moved since the
given baseline. In a CI job:

```bash
tessagraph check --strict && tessagraph gate
```

## Suspect objects

An object is suspect when what it relies on no longer holds: the last run of its
test failed, the target of a link is missing or obsolete, or the target no longer
says what it said when the link was accepted.

A link accepts its target when you create it. Its file then keeps the revision and
the SHA-384 digest of the target:

```yaml
links:
- rel: verified_by
  to: TC-0001
  accepted: r1@sha384-Hxq//zCq3o69IPuYsrY8/g7gYnIg0s4yJD3TSOwFEpMJWQg3YwK4Y5Gc8n2qkR/R
```

The digest covers the type, the title, the text and the attributes of the target.
Its status, its owner, its place and its links can change without a warning. Dates
play no part, so the answer is the same after a `git clone`.

Only an acceptance clears the warning. In the web interface, **Read** next to the
link shows what the target says now, and **Accept** says that the link still holds.
If the target changes in between, the acceptance is refused. Or:

```bash
tessagraph suspects
tessagraph links accept REQ-0001 TC-0001
```

A link written by hand, or before version 0.2.0, has no `accepted` line: nothing
can be said about it. `suspects` counts these links apart. Once you have checked
them, `tessagraph links accept --missing` records them all, without a new revision
of the objects.

> [!NOTE]
> The links of [tables](configuration.md#tables) are not followed, since a table
> has no place for the digest. A baseline ignores the `accepted` line: a change
> made to it by hand does not appear in `baseline verify`, only in git.

## Reviews

In the web interface, comment on an object, then mark it reviewed, approved or
rejected. `tessagraph review` prints the result with a digest and a seal:

```bash
tessagraph review --signer "A. Reviewer" --role "Quality manager"
tessagraph review --verify <digest> --seal <seal>
```

A decision is recorded at once, with the date, the name and the revision that is
on screen. Save your edits first: a decision on a revision that is no longer the
current one is refused. Changing your mind adds a decision, the earlier one stays.
The decision also keeps the SHA-384 digest of the text, computed as for a
[link](#suspect-objects): it shows later whether the text is still the one that was
approved, even when a new link has raised the revision.

The review file holds every comment with its replies, every decision and the whole
audit trail, without a limit. What was said about a deleted object is kept, and
marked. If an entry of the index cannot be placed in it, the file is not made. A
project with 100,000 comments gives a very long PDF, which takes about a minute.

`--verify` recomputes the digest from the project. It is a SHA-384 digest, and the
seal an HMAC-SHA-384. A later comment or decision, or a new revision of a reviewed
object, gives another digest. The digests of version 0.1.0 (64 characters, SHA-256)
are still verified; the command then reminds you of what those files leave out.

> [!NOTE]
> Version 0.1.0 kept the decisions of the web interface in the attribute `review`
> of the object, without a name. The review file lists them apart and does not
> count them. Take them again in the interface.

Each project has a copy of the templates. If its `templates/dossier.typ` comes from
0.1.0, the built-in template is used in its place, because the old one does not
show everything. Copy the new one to adapt it.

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
with a self-signed certificate, set `TESSAGRAPH_PG_VERIFY=0`. For a key exchange
that resists quantum computers, see [Cryptography](cryptography.md#postgresql).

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

It offers **no tool** yet: every request gets the "method not found" error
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
