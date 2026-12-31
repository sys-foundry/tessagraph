# Changelog

This file follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
version numbers follow [Semantic Versioning](https://semver.org/). Before 1.0, a
minor version may change file formats or commands.

## [Unreleased]

### Added

- Administration in the web interface: name and colour of the project, item types
  and fields, life cycle, links, document templates and PDF layout.
- Home page, table of all items and traceability page.
- Outline of the open document in the menu, one search for everything, and a help
  panel.
- `accent` setting: main colour of the interface.

### Changed

- New navigation and colours. The Document, Grid and Diagrams views are now called
  Text, Table and Diagram.
- Creating a project is now in the administration.

### Fixed

- Saving the workflow no longer removes the comments and the unknown settings of
  `config.yaml`.
- A single project opens in the web interface when its folder name holds capitals,
  spaces or underscores.
- Item types added to a project can be chosen when creating an item.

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
