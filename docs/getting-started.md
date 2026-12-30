# Getting started

This page takes a small project from an empty folder to a baseline, a printed
specification and a redline. It takes about ten minutes. You need Tessagraph
([install it](../README.md#install)) and git.

## 1. Create a project

```bash
tessagraph --root my-project init "My project" --key DEMO
cd my-project
git init
echo '.tessagraph/index.sqlite*' >> .gitignore
```

`--root` names the project folder. Without it, Tessagraph works in the current
folder, which is what the next commands do. The key, `DEMO`, starts the name of
every printed file. The last line keeps the local index, with its comments and
approvals, out of git.

You now have:

| Path | Content |
|---|---|
| `items/` | One Markdown file per object |
| `templates/` | The Typst templates of the printed documents |
| `.tessagraph/config.yaml` | Workflow, link rules, required attributes, documents |

## 2. Write a requirement and its test

```bash
tessagraph new requirement "Stop within 40 m" \
    --doc SRS --section "1 Braking" --owner controls \
    -a priority=must -a verification=test

tessagraph new testcase "Braking distance on a dry track" \
    --doc STP --section "1 Track tests" --owner validation \
    -a method=track

tessagraph link REQ-0001 verified_by TC-0001
```

`SRS` and `STP` are two of the documents that `init` declares: the requirements
specification and the test plan.

Open `items/REQ-0001.md` in any editor and write the text of the requirement
below the second `---` line:

```markdown
From 50 km/h on a dry road, the vehicle shall stop within **40 m**.
```

## 3. Check the project

```bash
tessagraph check      # rules: required attributes, link types, broken links
tessagraph matrix     # which test verifies which requirement
tessagraph gate       # rules and coverage together, for a release
```

`check` finds nothing to report. `gate` fails, with exit code 1: the
requirement is mandatory (`priority=must`) and its test is not verified yet.

## 4. Move through the workflow

A new object is a `draft`. Each step must be allowed by the workflow:

```bash
tessagraph status REQ-0001 in_review
tessagraph status REQ-0001 approved

tessagraph status TC-0001 in_review
tessagraph status TC-0001 approved
tessagraph status TC-0001 implemented
tessagraph status TC-0001 verified

tessagraph gate       # GATE PASSED
```

Coverage comes from the status of the test, so nobody has to keep a separate
"covered" field up to date.

## 5. Freeze a baseline

Give the documents a structure, commit, then freeze the state:

```bash
tessagraph doc import SRS
tessagraph doc import STP
git add -A
git commit -m "First specification"
tessagraph baseline create v1.0
```

The baseline records a hash of each object and the git revision. Later,
`tessagraph baseline verify v1.0` tells you whether anything has moved.

> [!TIP]
> Commit before you create a baseline: a redline reads the frozen state from
> git, so what is not committed cannot be compared.

## 6. Print, change, compare

```bash
tessagraph render --all       # PDF files in out/
```

Change `40 m` to `35 m` in `items/REQ-0001.md`, then:

```bash
tessagraph baseline diff v1.0
tessagraph render-redline SRS --from v1.0 --to worktree -o out/redline.pdf
```

The redline shows the old and the new text in one PDF.

## 7. Open the web interface

```bash
tessagraph serve
```

Go to <http://localhost:7801>. You see the same objects, as a document, a grid
or a diagram. Press `Ctrl+S` to write your changes to the files, then look at
`git diff`.

## Next

- [User manual](user-manual.md): all commands and the web interface.
- [Configuration](configuration.md): adapt the workflow and the link rules.
- The [example project](../examples/acme-aeb), an emergency braking controller
  with requirements, architecture, tests and risks.
