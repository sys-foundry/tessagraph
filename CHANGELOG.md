# Changelog

This file follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
version numbers follow [Semantic Versioning](https://semver.org/). Before 1.0, a
minor version may change file formats or commands.

## [Unreleased]

### Added

- Container image `ghcr.io/sys-foundry/tessagraph`, published with each release,
  and its `Dockerfile`. See [Docker](docs/docker.md).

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
