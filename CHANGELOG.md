# Changelog

This file follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
version numbers follow [Semantic Versioning](https://semver.org/). Before 1.0, a
minor version may change file formats or commands.

## [0.2.0] - 2027-01-01

Tessagraph is now made for a team: accounts and roles, a new interface with an
administration, reviews that hold together, and a server that answers a hundred
people on a million objects.

### Upgrading from 0.1.0

Stop the server and commit your projects. Copy also their
`.tessagraph/index.sqlite`, which holds the comments and decisions, and
`.tessagraph/signing.key`, the key of your seals: git ignores both. Then [check the
download](docs/user-manual.md#check-a-download) and install the package over the old
one. Nothing else has to be converted. In each project:

1. **Choose how people reach the server.** `serve` refuses to start with `--host`
   on another address or with `--allow-host`, until you add
   [`--accounts`](docs/accounts.md), or `--no-auth` when a proxy already
   authenticates everyone. Nothing changes if you work alone on your machine.
2. **Run `tessagraph links accept --missing` once**, after you have
   looked at what `tessagraph suspects` says, then commit. From then on, a link is
   suspect when its target has changed.
3. **Run `tessagraph check`.** It now reports documents and collections that list an
   object which does not exist. `check` and `gate` can therefore fail, in your CI
   too, on a project that passed before. Each message says how to repair it.
4. **Update everyone who works on the project at the same time.** 0.1.0 reports
   every object of a baseline made by 0.2.0 as changed, and it erases what step 2
   wrote in an object when it changes the links of that object. The baselines,
   digests and seals of 0.1.0 can still be verified with 0.2.0.
5. **Take the decisions of the web interface again.** 0.1.0 kept them without the
   name of the person: the review file lists them apart and does not count them.

If a script sends decisions to `POST /api/approvals`, see **Changed** below.

### Added

- Owner, creator and approver of a document, for the title block of its diagrams.
- Administration in the web interface: name and colour of the project, item types
  and fields, life cycle, links, document templates and PDF layout.
- Home page, table of all items and traceability page.
- Outline of the open document in the menu, one search for everything, and a help
  panel.
- Icon of each item type, chosen in the library Tabler Icons.
- `accent` setting: main colour of the interface.
- `Dockerfile`, to build a container image from the package of a release. See
  [Docker](docs/docker.md).
- `tessagraph links accept`, and **Read** then **Accept** next to a link in the web
  interface: say that a link still holds after its target has changed.
- The Review tab lists the decisions taken on the object.
- A decision keeps the SHA-384 digest of the text it is about, and the review file
  prints it. The decisions of 0.1.0 have none.
- Format number of the project files. A program refuses to open a project whose
  format is newer than the ones it knows, instead of losing data. Projects without
  a number, those of 0.1.0 included, work as before.
- Traceability table by pages (`GET /api/trace/linked`), and link targets
  proposed while you type (`GET /api/suggest`).
- Opening a search result scrolls to the object.
- Releases are signed with ML-DSA-87 and ECDSA P-384. See
  [Check a download](docs/user-manual.md#check-a-download).
- Accounts, with local passwords or an identity provider (OpenID Connect, tested
  with Kanidm), a role per project, API tokens and a journal that shows later
  changes. See [Accounts, roles and journal](docs/accounts.md). The administration
  has a page for each.
- `forbid_own_approval` in the project configuration.

### Changed

- The printed diagrams follow ISO 5457 and ISO 7200 more closely: grid in the
  border and fields of 50 mm from the axes of the sheet, 0.7 mm frame, centring
  and trimming marks, sheet size, and the title block fields that ISO 7200 asks
  for. References between sheets use the new grid.
- The identification number of a diagram is the code of its document, or
  `KEY-DOC`, instead of the short id of the document alone.
- Icons of the interface: [Tabler Icons](https://github.com/tabler/tabler-icons).
- New navigation and colours. The Document, Grid and Diagrams views are now called
  Text, Table and Diagram.
- Creating a project is now in the administration.
- The review file has a SHA-384 digest and an HMAC-SHA-384 seal. The digests and
  seals of 0.1.0 can still be verified. The signing key stays the same, but its
  short name changes, since it is now derived with SHA-384.
- Item files keep, next to each link, the revision and the digest of the target
  that was accepted. For an existing project, run `tessagraph links accept
  --missing` once.
- `POST /api/approvals` accepts `reviewed`, `approved` and `rejected` only, and
  needs in `seen` the `content` that `GET /api/item/<id>` gave with the text that
  was read. A decision on a text that has changed since is refused.
- The web server answers a hundred people on a million objects: see
  [Benchmark](docs/benchmark.md#many-people-at-once).
- The web interface loads and draws what is on screen only. The grid of all
  objects comes by pages of 2,000, and its filters are applied by the server.
- On a very large project, a change made outside the server shows within about a
  minute instead of a second.
- A large tree of workspaces starts folded.
- Diagrams are laid out by `elk-layout`, a Rust port of the Eclipse Layout Kernel
  (EPL-2.0, see [third-party licences](crates/tessagraph-server/assets/vendor/THIRD-PARTY-LICENSES.md)).
- `serve --host` beyond this machine and `serve --allow-host` now need `--accounts`,
  or `--no-auth` when a proxy already authenticates every user.
- New baselines hold SHA-384 digests. Those of 0.1, in SHA-256, can still be
  verified, compared and restored; 0.1 reports every object of a new baseline as
  changed.
- The connection to PostgreSQL prefers a key exchange that resists quantum
  computers (ML-KEM-1024 with P-384), when OpenSSL 3.5 or later is on both sides.
- `check` reports the documents and collections that list an object which does not
  exist, and the documents that list one twice. These are errors: **`check` and
  `gate` can now fail on a project that passed before.** Each message says how to
  repair it, with `tessagraph doc remove` for a document.

### Fixed

- Saving the workflow no longer removes the comments and the unknown settings of
  `config.yaml`.
- A single project opens in the web interface when its folder name holds capitals,
  spaces or underscores.
- Item types added to a project can be chosen when creating an item.
- A decision taken in the web interface is recorded as an approval, and appears in
  the review file.
- The review file holds the replies to comments, every object and the whole audit
  trail, instead of stopping without a message at 500 objects and 200 entries.
- An object is suspect when the content of a target has changed, no longer when its
  file is more recent. The warning survives a `git clone`, and a change made on the
  same day is seen.
- `baseline verify` and `gate --baseline` no longer fail after `doc release` or
  `collection release`. This also holds for the baselines of 0.1.0, which need the
  git or jj history when the document had been released before.
- A save could fail when the browser reused a connection that the server was
  closing.
- The history of an object or document keeps the digest of the last text recorded
  for a revision, no longer the one of the first.
- Editing a text in the document view no longer removes its images, check boxes
  and footnotes. When the rich editor cannot keep a part of a text, the card
  shows its Markdown instead.
- `<`, `>` and `&` typed in the document view are saved as typed, no longer as
  `&lt;`, `&gt;` and `&amp;`, which appeared in the PDF.

## [0.1.0] - 2026-12-31

First public release.

### Added

- Objects stored as Markdown files or CSV and TOML tables, in a git or jj
  repository.
- Typed links, validation rules, coverage matrix, impact analysis and suspect
  objects.
- A workflow, required attributes and link rules for each project.
- Web interface with document, grid, diagram and split views.
- PDF documents, ISO 7200 diagrams and redlines, printed with Typst.
- Baselines: freeze, verify, compare and restore.
- Comments, approvals and a sealed review file.
- Release gate for CI pipelines.
- Excel export and import.
- Several projects in one server.
- Debian 13 package, with SHA-512 checksums.
- Experimental: copy of the index to PostgreSQL, automation entry point.

[0.2.0]: https://github.com/sys-foundry/tessagraph/releases
[0.1.0]: https://github.com/sys-foundry/tessagraph/releases
