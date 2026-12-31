# Scaling

A small project fits in memory and needs no care. This page explains what
changes between ten thousand and a million objects, and how to prepare a large
repository. [Benchmark](benchmark.md) has the measurements.

## Three walls

| Wall | What you notice | Cause |
|---|---|---|
| Files | Each command reads the whole project | The work grows with the number of files |
| Memory | Gigabytes of text in RAM | Every object is loaded |
| Folders | Listing and comparing a folder becomes slow | Hundreds of thousands of files side by side |

The answer is not to replace the files with a database. It is to separate the
**source of truth**, for people, from an **index**, for the machine.

## The index

```
items/REQ/000/REQ-0000001.md      source of truth, one file per object
             │
             │  same size and date as last time? skip the file
             ▼
.tessagraph/index.sqlite          objects, attributes, links
```

- **It never decides the content of an object.** `tessagraph index rebuild` reads
  every file again.
- **It is updated in small steps.** Only the files that changed are read. The
  comparison happens in the database, so memory use stays low.
- **It also holds data that cannot be rebuilt**: comments, approvals and history.
  Do not delete the file by hand, and back it up.

`tessagraph query` works on the index alone. `tessagraph check` and the other
analysis commands load the whole project; keep them for the CI when a project is
very large.

## The web server

The server keeps the project in memory, so that nobody waits for the files:

- **A reader never waits for a save.** Each change makes a new version of the
  project, which shares all that did not change with the former one. A request
  works on one version from start to end.
- **A save touches one object**: its file, its row in the index, its entry in the
  full-text search, its links.
- **Changes made outside the server** (an editor, `git pull`, the command line)
  are found by looking at the dates of the files. The server does it each second
  on a small project. On a large one it does it in the background, less often:
  within about a minute at a million objects. An object that is asked for by its
  identifier, and that the server does not know, is looked for at once. A save
  follows the configuration of the moment, a new object takes no identifier that
  the command line has just given, and a baseline waits until every file was
  looked at.
- **The browser loads what is on screen**: the open documents, and the grid of
  all objects by pages of 2,000. Sorting that grid sorts the rows that are
  loaded; its filters apply to the whole project.

For a million objects, count 8 GB of memory and four processors. See
[Benchmark](benchmark.md#many-people-at-once).

## Prepare a large repository

### Spread the files

Set `layout: shard` in `.tessagraph/config.yaml`. New files then go to
`items/<PREFIX>/<NNN>/<ID>.md`, with 5,000 objects in each folder. The default,
`flat`, is easier to read and suits small projects.

### Help git

```bash
git config core.fsmonitor true
git config core.untrackedCache true
git config feature.manyFiles true
git sparse-checkout set items/REQ items/TC   # only the part you work on
```

Even so, `git status` takes seconds on a million files. This is the price of
"the repository is the database".

### Use tables for lists

Signals, cables or parameters do not each need a file. Put them in a
[table](configuration.md#tables).

## What is missing for a million objects

- Reading only the files that the system reports as changed, instead of looking at
  the dates of all of them.
- Checking only the objects that changed, and those that depend on them.
- A `check` command that works on the index.
- Several index files, when one grows beyond a few gigabytes.
