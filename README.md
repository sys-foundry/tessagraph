<h1 align="center">Tessagraph</h1>

<p align="center"><strong>Requirements management and traceability, with git as the database.</strong></p>

<p align="center">
  <a href="https://github.com/sys-foundry/tessagraph/actions/workflows/ci.yml"><img alt="CI status" src="https://github.com/sys-foundry/tessagraph/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://sonarcloud.io/project/overview?id=sys-foundry_tessagraph"><img alt="SonarCloud quality gate" src="https://sonarcloud.io/api/project_badges/measure?project=sys-foundry_tessagraph&amp;metric=alert_status"></a>
  <a href="https://sonarcloud.io/component_measures?id=sys-foundry_tessagraph&amp;metric=coverage"><img alt="Test coverage" src="https://sonarcloud.io/api/project_badges/measure?project=sys-foundry_tessagraph&amp;metric=coverage"></a>
  <a href="https://github.com/sys-foundry/tessagraph/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/sys-foundry/tessagraph?label=release"></a>
  <a href="#licence"><img alt="Licence: MIT or Apache-2.0" src="https://img.shields.io/badge/licence-MIT_or_Apache--2.0-2b3630"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="docs/getting-started.md">Getting started</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <img src="docs/images/document-view.png" width="900" alt="Tessagraph document view: a software requirements specification with its sections, statuses and revisions">
</p>

Tessagraph is an application lifecycle management (ALM) tool for teams that must
prove what they built: requirements, architecture, tests, risks and the links
between them. Each object is a Markdown file in a git repository. A single
program written in Rust checks the links, serves the web interface and prints
the documents.

Your data stays readable without Tessagraph: a requirement change is a
`git diff`, a baseline is a revision, and an archive opens in a text editor.

> [!IMPORTANT]
> Tessagraph is a young project. The web server listens on your own machine only;
> to share it, give it [accounts and roles](docs/accounts.md). Read
> [Project status](#project-status) before you use it for a team.

## What it does

| | |
|---|---|
| **Write in documents or in tables**<br>The same objects appear as a specification and as an editable grid. Changes wait in one queue and `Ctrl+S` saves them together. | <a href="docs/images/grid-view.png"><img src="docs/images/grid-view.png" width="420" alt="Grid view of the same specification"></a> |
| **Trace from requirement to evidence**<br>Typed links, coverage matrix, impact analysis, orphan and cycle detection, and suspect objects when a test fails. | <a href="docs/images/traceability-pdf.png"><img src="docs/images/traceability-pdf.png" width="420" alt="Traceability matrix and coverage analysis, printed as PDF"></a> |
| **Print documents that stand on their own**<br>Specifications, test reports, risk files and matrices come out as PDF, from Typst templates that you can edit. | <a href="docs/images/specification-pdf.png"><img src="docs/images/specification-pdf.png" width="420" alt="Page of a specification printed as PDF"></a> |
| **Set out the architecture of a system**<br>Diagrams are split over A3 or A4 sheets with an ISO 7200 title block and cross-references between sheets. In 0.1 the layout is automatic: [how it works](docs/user-manual.md#architecture-diagrams). | <a href="docs/images/architecture-pdf.png"><img src="docs/images/architecture-pdf.png" width="420" alt="First sheet of a system architecture: sensors, fusion and safety supervisor, with references to the second sheet"></a> |

It also provides:

- **Baselines and redlines**: freeze a state, verify it later, and compare two
  states on screen or as a PDF.
- **A workflow for each object type**: allowed transitions, required attributes
  and link rules are declared in a versioned YAML file.
- **Reviews**: comments, approvals, and a sealed PDF review file.
- **Release gate**: `tessagraph gate` fails when a rule is broken or when a
  mandatory requirement is not verified. It is made for a CI pipeline.
- **Excel exchange**: export a document to `.xlsx`, import rows from `.xlsx`.
- **Several projects in one server**, with `--projects-dir`.

No telemetry, and no external request from the web interface.

## Install

### Debian 13

Download `tessagraph_<version>_amd64.deb` and `SHA512SUMS` from the
[releases page](https://github.com/sys-foundry/tessagraph/releases) into the
same folder, then:

```sh
sha512sum --check SHA512SUMS
```

From 0.2.0, you can also [check the signatures](docs/user-manual.md#check-a-download).
Then install the package:

```sh
sudo apt install ./tessagraph_*_amd64.deb
```

The package includes Typst, which produces the PDF documents.

### Docker

[Build the image](docs/docker.md#build-the-image) from the package of a release,
0.2.0 or later. Then, to work alone, from the folder of your project:

```sh
docker run --rm --user "$(id -u):$(id -g)" -p 127.0.0.1:7801:7801 \
    -v "$PWD:/project" tessagraph \
    serve --host 0.0.0.0 --no-auth
```

Keep `127.0.0.1:` in front of the port: without it, your whole network can read
and change the project. [Docker](docs/docker.md) explains the options and
how to share a server with accounts.

### From source

You need git, a C compiler, `pkg-config`, the OpenSSL headers (`libssl-dev`),
current stable [Rust](https://www.rust-lang.org/tools/install) and
[Node.js](https://nodejs.org/) 22:

```sh
git clone https://github.com/sys-foundry/tessagraph
cd tessagraph
bash scripts/build-web.sh        # web interface, then target/release/tessagraph
```

> [!NOTE]
> `cargo install --git` compiles, but leaves out the web interface, because that
> interface is built by the script above. PDF documents also need the
> [Typst](https://github.com/typst/typst/releases) program on your `PATH`.

## Try it

Open the example project, an emergency braking controller with 23 objects.
From a clone of this repository:

```sh
tessagraph --root examples/acme-aeb serve
```

Then open <http://localhost:7801>. To start your own project:

```sh
tessagraph --root my-project init "My project" --key DEMO
tessagraph --root my-project new requirement "Stop within 40 m" \
    --doc SRS --section "1 Braking" -a priority=must -a verification=test
tessagraph --root my-project serve
```

If you built from source, use `target/release/tessagraph` in place of
`tessagraph`. [Getting started](docs/getting-started.md) goes from this first
requirement to a baseline and a printed specification.

## What an object looks like

```markdown
---
id: REQ-0002
kind: requirement
title: Trigger emergency braking within 120 ms
status: approved
revision: 4
owner: controls
doc: SRS
section: 2.1 Threat detection
attrs:
  priority: must
  verification: test
links:
- rel: verified_by
  to: TC-0002
---

Once a threat is confirmed, the function shall request a deceleration of at
least 0.8 g within **120 ms**.
```

Long lists can live in CSV or TOML tables instead. See
[Configuration](docs/configuration.md).

## Coming from Polarion or Codebeamer

Tessagraph aims at the everyday core of these tools, not at every feature.

| What you use there | What you use here |
|---|---|
| Work item, tracker item | One Markdown file, or one row of a table |
| LiveDoc, document | Document view, printed with a Typst template |
| Link roles, traceability | Typed links, checked in both directions |
| Baseline | Frozen list of hashes, tied to a git or jj revision |
| Workflow | Transitions in `.tessagraph/config.yaml`, per object type |
| Document comparison | Redline on screen or as PDF |
| Server and database | One program and a git repository |

[Comparison with Polarion](docs/polarion-comparison.md) goes feature by feature,
with what is missing and when it is planned.

## What Tessagraph stands for

- **Reliability.** Your files are the reference, and git keeps every version you
  commit. The search index can be rebuilt from them at any time.
- **Usability.** One program to install and no database to run. You edit a
  specification in the browser, as a page or as a table.
- **Compatibility.** Items are Markdown files or CSV tables that any text editor
  opens. Documents go to PDF and Excel.

## How it is built

```
items/*.md, tables/   ──▶  index (SQLite)  ──▶  HTTP server  ──▶  web interface (Vue 3)
 source of truth, git       rebuilt from           │
                            the files              └──▶  Typst  ──▶  PDF, SVG
```

The server and the command line share the same Rust core. The web interface is
written in TypeScript with Vue 3 and embedded in the program.
[Architecture](docs/ARCHITECTURE.md) describes the crates and the data model;
the [design rationale](docs/architecture-rationale.md) explains the choices.

## Project status

File formats can still change before 1.0. The [changelog](CHANGELOG.md) says what
to do when you update: [from 0.1.0](CHANGELOG.md#upgrading-from-010).

- **Accounts and roles are new** in 0.2.0. They protect the web server,
  not the git repository of a project: see [their limits](docs/accounts.md#limits).
- **PostgreSQL is experimental.** The command line can copy the index to
  PostgreSQL and query it. The web server does not use it.
- **Tested on Linux x86-64.** Other systems are not covered by the CI.
- **Not certified.** Tessagraph helps you to prepare evidence for a standard; it
  is not itself a qualified tool, and its seal is not a qualified electronic
  signature.

Measured limits are in [Benchmark](docs/benchmark.md), planned work in the
[roadmap](ROADMAP.md).

## Contributing and support

Bug reports and ideas are welcome in the
[issues](https://github.com/sys-foundry/tessagraph/issues). Read
[CONTRIBUTING.md](CONTRIBUTING.md) before you open a pull request. Report a
vulnerability in private, as explained in [SECURITY.md](SECURITY.md).

## Licence

Tessagraph is free software, available under the [MIT](LICENSE) or
[Apache-2.0](LICENSE-APACHE) licence, at your choice. Embedded components keep
their own licences, listed in
[third-party licences](crates/tessagraph-server/assets/vendor/THIRD-PARTY-LICENSES.md).

Polarion and Codebeamer are trademarks of their owners. Tessagraph is an
independent project, with no link to them.
