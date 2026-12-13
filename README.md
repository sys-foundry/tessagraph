# Tessagraph

**Open-source, pure-Rust Single Source of Truth (SSOT) for systems engineering, traceability, verification (V&V), and automated schematics.**

Tessagraph models engineering artifacts as version-controlled Markdown cards and tabular datasets, linking requirements, functional hierarchies, V&V tests, and automatically laid-out schematics into one verifiable graph.

## Core Architecture
- **Frontend:** [Dioxus](https://dioxuslabs.com/) Fullstack (Web DOM + interactive SVG + virtualized tables)
- **Storage & Versioning:** Markdown cards (typed frontmatter) + CSV/TOML tables tracked with [Jujutsu (`jj`)](https://github.com/jj-vcs/jj)
- **Graph & Traceability:** `petgraph` (impact analysis, cycle/orphan checks, CI linting)
- **Search:** `tantivy` (fast lexical search on tags, IDs, and specifications)
- **Automatic Layout & Deliverables:** `elk-rs` (orthogonal, port-constrained layouts) + [Typst](https://typst.app/) (standardized folios, title blocks, cards, and automated `jj diff` redlines)

## Repository Structure
```text
├── crates/               # Core Rust workspace (SSOT, graph, layout, Typst, Dioxus UI)
├── infra/                # Isolated VM & IaC automation (Ansible + just)
├── .github/workflows/    # CI/CD (rustfmt, clippy, tests, RustSec, cargo-deny, SonarCloud)
└── sonar-project.properties
```

## License
Licensed under the **MIT License** — see [LICENSE](LICENSE) for details.
