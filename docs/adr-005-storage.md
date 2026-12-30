# ADR-005 — Where artifacts live, where governance lives

**Status**: accepted · supersedes ADR-1 (revised in v0.2) · decides the question
"keep git/jj + SQL, or move to PostgreSQL as standard?"

---

## The problem

At 10⁶ artifacts and dozens of engineers, two requirements conflict:

1. **concurrency and access control** — many editors, roles, approvals, an
   audit trail: relational-database territory;
2. **content review and auditability** — a readable diff, per-subsystem
   branches, exact restore, a format readable in twenty years: VCS territory.

The temptation is to rule "everything in the database" (the Polarion model) or
"everything in files" (the v0.1 model). Both fail, for symmetric reasons.

## The decision

**Two stores, two disjoint data classes, one source of truth per class.**

| Data class | Store | Source of truth | Reconstructible? |
|---|---|---|---|
| Artifacts (requirements, tests, risks), document structure, collections | text files, git/jj | **yes** | — |
| Query index (items, attributes, links, full text) | PostgreSQL (team standard) or SQLite (local) | no (derived) | **yes**, via `sync` |
| Accounts, roles, review comments, approvals/signatures, audit trail | PostgreSQL | **yes** | no — that is why it is in a database |

The decisive point: **no data is written twice**. Artifacts are never entered
in the database; governance is never committed to the repository. No
reconciliation, no dual write, no divergence window.

That is exactly what separates this architecture from "git + database in
duplicate": the trap is not having two engines, it is having two copies of the
same truth.

## Why PostgreSQL becomes the standard

- **Real concurrency**: MVCC, row locks, transactions — two engineers can edit
  two requirements, and a conflict on the *same* requirement is settled by
  optimistic locking (expected revision), not by overwrite.
- **Permissions**: per-project roles, read-only auditors, write restricted by
  artifact type.
- **Audit**: append-only table (trigger rejects `UPDATE`/`DELETE`),
  server-side timestamps — not forgeable by the client.
- **Backup and PITR**: `pg_dump`, replication, point-in-time restore —
  what a git repository cannot do alone.
- **Scale**: 10⁷ rows, partial indexes, `EXPLAIN` — beyond what a shared
  SQLite file supports.
- **One component to operate**: teams already run PostgreSQL; nobody wants to
  operate a proprietary Tessagraph server.

SQLite remains the **local / offline / CI** profile: same schema, same query
code, zero services to start. An engineer opening a repository on a laptop
needs no database; a collaborating team does.

## Why git/jj stays — and is not a legacy

Four capabilities the database does not provide, or provides badly:

1. **Review is a diff.** A requirement change is read in a merge request,
   next to the code it impacts. This is the governance mechanism engineers
   actually use; replacing it with a proprietary comparison screen is a
   usability regression, not progress.
2. **Baseline restore is free.** `baseline create` records
   `{hash, vcs revision}`; `baseline restore` is a checkout. In a 100 %
   database model, restore requires storing every revision of every artifact —
   an ever-growing `items_history` that must be compacted. We get it with ten
   SHA characters.
3. **Archives are readable.** In twenty years, an auditor opens a `.md` and a
   PDF. No PostgreSQL 16 instance, no Tessagraph binary needed. A real
   requirement of regulatory filings (vehicle program lifetime: 15–30 years).
4. **The branch is the unit of work.** A batch of changes on one subsystem is
   prepared, reviewed, merged — without locking the project.

The accepted cost: `git status` over 10⁶ files takes seconds, and needs
`fsmonitor`, `untrackedCache`, `feature.manyFiles` and sparse-checkout.
Documented in `docs/scale.md`; real but bounded, paid once per machine, not
per query.

## The "database-only" mode (for those who refuse the repository)

Some organizations will forbid a 10⁶-file checkout (locked Windows desktops,
slow networks, backup policy). The `db-first` mode is designed and **not
implemented**:

- PostgreSQL carries the content, with an append-only
  `item_history(id, revision, content_hash, content, actor, at)` table;
- the repository becomes a **projection**: `tessagraph export --tree`
  materializes the tree on demand, and `baseline restore` replays history;
- the price is explicit: no diff review, roughly 3–5× more storage (content +
  index), and an archive export to maintain.

The choice is **per project**, never both at once. A `db-first` project has no
truth in git; a `git-first` project has no content in the database.

## Consequences

- The schema is **identical** in SQLite and PostgreSQL (types apart): one
  query definition, two engines.
- `tessagraph check` still works without a database (tree path), and
  `check --fast` uses the index — a parity test enforces the same findings.
- Governance (comments, approvals, audit) **requires** PostgreSQL: a review
  comment has no place in content history.
- A typical team deployment: managed PostgreSQL + one git mirror per project +
  the stateless Tessagraph server.

## What this decision is not

It is not "git for code, database for requirements". Both stores live in the
**same** repository, for the **same** project, and the link between them is a
verifiable hash — not an application-level synchronization.
