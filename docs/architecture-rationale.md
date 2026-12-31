# Design rationale

Why Tessagraph is built this way, what that guarantees, and where it stops. Read
it before you propose a structural change. For the current structure of the code,
see [Architecture](ARCHITECTURE.md).

## Principle

> The repository is the database. The version control system is the history. Rust
> holds the rules. Typst holds the page.

The goal is not to rebuild a large ALM suite in smaller form. It is to make some
of its parts unnecessary: the closed repository, the opaque baseline, the
separate audit log, the export to a word processor.

## Data model

### One object, one file

An object is a YAML header, for the machine, and a Markdown body, for people.

**Why one file for each object?** The cost of a conflict grows with the number of
people who touch the same file. With one file per object, conflicts are rare, and
each change can be reviewed on its own.

**Why Markdown?** The body of a requirement is prose. Markdown can be read in a
terminal, an editor or a forge, and it gives a clean diff.

**The price.** The file system does not enforce a schema. A misspelt attribute is
accepted when it is written, and reported later by `tessagraph check` if the
configuration requires it.

### Identifiers

An identifier is a prefix and the highest existing number plus one. There is no
central counter to lock, so several branches can work in parallel. Two branches
can choose the same identifier; the conflict then shows at merge time, as two
versions of one file, instead of corrupting data in silence.

### The process is a file

Statuses, transitions, link rules and required attributes are in
`.tessagraph/config.yaml`. A change of process therefore has an author, a review
and a diff. [Configuration](configuration.md) describes the file.

Link rules name the kind at both ends. A `verified_by` link to something other
than a test case is an error, not a remark lost in an interface.

## Traceability

**Links are stored once**, on the source object. Incoming links are computed. This
removes a classic fault of ALM tools: two mirrored links that no longer agree.

**Coverage is computed**, never typed. The state of a cell in the matrix comes
from the status of the test:

| Cell | Meaning |
|---|---|
| Verified | The test has the status `verified` |
| Covered | The test is `approved` or `implemented` |
| Planned | The test exists, in an earlier status |
| Empty | No link |

## Documents

Rust produces the content of a document, Typst its appearance. A project can
change its visual identity in `templates/` without a new version of Tessagraph.

The Markdown converter is our own, because a reference such as `[[REQ-0001]]` must
be resolved against the project. If the target is in the document, it becomes a
link; if not, it stays plain text and never breaks the compilation.

A PDF is a build result, not a source. `out/` is ignored by git.

## Baselines

A baseline is a JSON file: for each object, its revision, its status and a SHA-256
hash of its content, together with the revision of the repository.

**What it guarantees.** You can prove that the project matches a given state, and
that this state has not moved.

**What it does not guarantee.** It has no legal value by itself. A qualified
electronic signature and a trusted timestamp are outside Tessagraph.

## Technical choices

| Choice | Instead of | Reason |
|---|---|---|
| Text files | A database as the only store | Readable diff, review in the forge, archive that outlives the tool |
| SQLite as an index | Reading all files each time | Queries stay fast beyond ten thousand objects |
| Rust | An interpreted language | One program to install, errors found by the compiler |
| Typst | LaTeX, or HTML to PDF | Fast compilation, small installation, templates in plain text |
| git and jj called as programs | An embedded library | See [ADR-006](adr-006-jj-lib.md) |
| Synchronous HTTP server | An asynchronous framework | Few dependencies, code that is easy to follow |

The first prototype had no database at all. The target of a million objects
changed that decision: [Scaling](scale.md) tells why, and
[ADR-005](adr-005-storage.md) sets the limit between files and databases.

## Limits

- Two people who edit at the same time do not see each other type.
- Several gigabytes of files make `git status` slow, whatever Tessagraph does.

## Not planned

- Project management or a supplier portal.
- Binary compatibility with Polarion or Codebeamer: the exchange goes through
  Excel and CSV today, ReqIF later (see the [roadmap](../ROADMAP.md)).
