# Configuration

A Tessagraph project is a folder of text files. Its rules are versioned with its
content, so a change of process is reviewed like any other change.

## Project files

| Path | Content | In git |
|---|---|---|
| `items/<ID>.md` | One object: YAML header, then Markdown text | Yes |
| `tables/*.csv`, `tables/*.toml` | Objects kept as rows | Yes |
| `collections/*.yaml` | Named sets of objects | Yes |
| `templates/*.typ` | Typst templates of the printed documents | Yes |
| `.tessagraph/config.yaml` | Workflow, links, required attributes, documents | Yes |
| `.tessagraph/schema.yaml` | Object types and attributes, once customised | Yes |
| `.tessagraph/docs/<DOC>.yaml` | Sections of a document and order of its objects | Yes |
| `.tessagraph/baselines/<name>.json` | Frozen states | Yes |
| `.tessagraph/spell.dic` | Words accepted by the spell check | Yes |
| `.tessagraph/index.sqlite` | Index, comments, approvals, history | No: back it up |
| `.tessagraph/signing.key` | Key of the review seal | Never: back it up in a safe place |
| `.tessagraph/build/`, `out/` | Generated files | No |

The `.gitignore` that `init` writes covers the index and the generated files. In a
project that has its own `.gitignore`, check that `.tessagraph/index.sqlite*` is in
it.

### Format of the project

A later version of Tessagraph may write things that an older one would drop, such
as a new field of a link. It then adds `format: 2` (or more) to `config.yaml`. From
version 0.2.0, a program that does not know this number refuses to open the project
and asks you to update it; a server that is already running still shows the
project, and refuses to change it. Do not edit this number. Without it, the format
is 1, as for the projects of 0.1.0.

> [!WARNING]
> Version 0.1.0 does not look at this number. Update it everywhere before a project
> moves to a newer format.

## Workflow and rules: `config.yaml`

`tessagraph init` writes a complete file. The
[administration](user-manual.md#administration) of the web interface changes most of
it for you. Its main sections are:

```yaml
project: My project
key: DEMO
accent: blue              # optional: blue, green, plum or slate
layout: flat              # flat, or shard for large projects

prefixes:                 # start of the identifier, for each kind
  requirement: REQ
  testcase: TC

workflow:                 # from a status to the allowed next ones
  draft: [in_review]
  in_review: [draft, approved]
  approved: [implemented, draft, obsolete]

workflows:                # optional: a different workflow for one kind
  risk:
    draft: [approved]
    approved: [obsolete]

links:                    # relation: kind at each end
  verified_by: {from: requirement, to: testcase}
  mitigates: {from: requirement, to: risk}

required_attrs:           # reported by `check` when missing
  requirement: [priority, verification]
  testcase: [method]

docs:                     # printed documents
- id: SRS
  title: Software Requirements Specification
  kinds: [requirement, arch]
  template: spec

forbid_own_approval: true # optional, with accounts: approve only what others wrote
```

The statuses are fixed: `draft`, `in_review`, `approved`, `implemented`,
`verified` and `obsolete`. You choose the transitions between them.

`layout: shard` spreads files over subfolders of 5,000 objects. Use it when a
project grows beyond about ten thousand objects; see [Scaling](scale.md).

The attribute `priority: must` has a special role: coverage and `gate` count the
requirements that carry it.

## Object types: `schema.yaml`

This file is optional. It adds your own object types, typed attributes and finer
link rules. When it exists, its list of types replaces the default one, so it
must also declare the built-in types that you use.

```yaml
version: 1
types:
- id: hazard
  label: Hazard
  prefix: HAZ
  icon: alert-triangle
  attrs:
  - id: severity
    label: Severity
    type: enum
    options: [low, medium, high]
    required: true
links:
- id: caused_by
  label: Caused by
  from: [hazard]
  to: [defect]
```

An attribute type is `text`, `long_text`, `number`, `bool`, `date`, `enum` or
`ref`. A `ref` attribute points to an object of the type given in `target`.

`icon` is the name of an icon of [Tabler Icons](https://tabler.io/icons), outline
style: the library is built into the program, except for some fifty icons with
filled parts. Without a name, or with an unknown one, a usual icon is shown. The
administration of the web interface offers a search by word.

## Tables

A long list, such as signals or cables, can live in one file instead of hundreds.
Each row becomes an ordinary object, with links and search:

```csv
id,kind,title,status,doc,attr.priority,verified_by
REQ-0100,requirement,Report the battery voltage,draft,SRS,must,TC-0100;TC-0101
```

The known columns are `id`, `kind`, `title`, `status`, `revision`, `owner`,
`doc`, `section`, `context`, `body` and `pid`. A column named `attr.<name>` is an
attribute. Any other column is a relation, with several targets separated by `;`.

A TOML table uses one `[[item]]` block for each object, with nested `attrs` and
`links`.

## Environment variables

| Variable | Effect |
|---|---|
| `TESSAGRAPH_TYPST` | Path of the Typst program. Default: the copy of the Debian package, or `typst` on the `PATH` |
| `TESSAGRAPH_PG_VERIFY` | `0` turns off the check of the PostgreSQL certificate. For a test server only |
| `TESSAGRAPH_PG_URL` | Database used by the PostgreSQL tests. For contributors |
