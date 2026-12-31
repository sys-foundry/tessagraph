# Changelog

This file follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
version numbers follow [Semantic Versioning](https://semver.org/). Before 1.0, a
minor version may change file formats or commands.

## [Unreleased]

### Added

- Owner, creator and approver of a document, for the title block of its diagrams.
- Accounts, with local passwords or an identity provider (OpenID Connect, tested
  with Kanidm), a role per project, API tokens and a journal that shows later
  changes. See [Accounts, roles and journal](docs/accounts.md).
- `forbid_own_approval` in the project configuration.
- Traceability table by pages (`GET /api/trace/linked`), and link targets
  proposed while you type (`GET /api/suggest`).
- Opening a search result scrolls to the object.

### Changed

- The printed diagrams follow ISO 5457 and ISO 7200 more closely: grid in the
  border and fields of 50 mm from the axes of the sheet, 0.7 mm frame, centring
  and trimming marks, sheet size, and the title block fields that ISO 7200 asks
  for. References between sheets use the new grid.
- The identification number of a diagram is the code of its document, or
  `KEY-DOC`, instead of the short id of the document alone.
- `serve --host` beyond this machine and `serve --allow-host` now need `--accounts`,
  or `--no-auth` when a proxy already authenticates every user.
- The web server answers a hundred people on a million objects: see
  [Benchmark](docs/benchmark.md#many-people-at-once).
- The web interface loads and draws what is on screen only. The grid of all
  objects comes by pages of 2,000, and its filters are applied by the server.
- On a very large project, a change made outside the server shows within about a
  minute instead of a second.
- A large tree of workspaces starts folded.

### Fixed

- A save could fail when the browser reused a connection that the server was
  closing.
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

[0.1.0]: https://github.com/sys-foundry/tessagraph/releases
