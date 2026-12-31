# Tessagraph documentation

New here? Read [Getting started](getting-started.md), then keep the
[User manual](user-manual.md) at hand.

## Use Tessagraph

| Page | What you find there |
|---|---|
| [Getting started](getting-started.md) | From an empty folder to a baseline and a printed specification |
| [User manual](user-manual.md) | Commands, web interface, PDF, Excel, PostgreSQL, troubleshooting |
| [Configuration](configuration.md) | Project files, workflow, link rules, tables, environment variables |
| [Docker](docker.md) | Run Tessagraph in a container, or build the image |
| [Accounts, roles and journal](accounts.md) | Share a server: sign-in, Kanidm and other identity providers, roles, traceability |
| [Editing](editing.md) | How a change reaches the file, and what happens when two people edit |
| [Acronyms](acronyms.md) | Declare acronyms, expand them in documents, audit them |

## Understand the design

| Page | What you find there |
|---|---|
| [Architecture](ARCHITECTURE.md) | Crates, data model, life of a request, rendering, security |
| [Design rationale](architecture-rationale.md) | Why the tool is built this way, and its limits |
| [Scaling](scale.md) | What changes between ten thousand and a million objects |
| [Benchmark](benchmark.md) | Measured numbers, and how to reproduce them |
| [Comparison with Polarion](polarion-comparison.md) | Feature by feature: what exists, what is planned, what is left out |
| [Cryptography](cryptography.md) | Algorithms in use, CNSA 2.0, and TLS for PostgreSQL and the reverse proxy |
| [ADR-005: storage](adr-005-storage.md) | Files in git, and what belongs in a database |
| [ADR-006: jj-lib](adr-006-jj-lib.md) | Why git and jj are called as programs |

## Contribute

| Page | What you find there |
|---|---|
| [Contributing](../CONTRIBUTING.md) | Set up, check and propose a change |
| [Continuous integration](ci.md) | What the pipeline runs, and how to run it locally |
| [Rust code security](rust-security.md) | Rules from the ANSSI guide, and validated dependencies |
| [Fuzzing](../fuzz/README.md) | Random inputs against the Markdown parser |

Also see the [changelog](../CHANGELOG.md), the [roadmap](../ROADMAP.md) and the
[security policy](../SECURITY.md).
