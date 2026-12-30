# Scaling — from 10^4 to 10^6 artifacts

This document revises **ADR-1** ("no database in v0.1") in light of the
requirement: **10^6 artifacts is the standard target**, not an edge case.

---

## 1. Why 10^6 changes the design

At 10^4, a repository of Markdown files loads into memory painlessly:
`read_dir` + parse + `BTreeMap`, a few tens of milliseconds. v0.1 assumed that
model; acceptable, but not an architecture.

At 10^6, three walls appear, in this order:

| Wall | Measurable symptom | Cause |
|---|---|---|
| I/O | every command pays 10^6 `stat` + 10^6 `read` | the model is *O(files)* per operation |
| Memory | ~2 GB of parsed strings, full link trees | everything is materialized in RAM |
| Filesystem | a 10^6-entry directory degrades `readdir`, `ls`, diff | flat structure |

The answer is not "replace files with a database". It is to separate **the
source of truth** (the files, for humans, diff and audit) from **the service
view** (an index, for the machine).

## 2. The chosen architecture

```
items/REQ/000/REQ-0000001.md   ← source of truth (sharded, one per artifact)
             │
             │  stat → size+mtime unchanged? skip
             ▼
.tessagraph/index.sqlite          ← derived cache, deletable, reconstructible
    items(id, kind, title, status, owner, doc, section, path, size, mtime, hash)
    attrs(uid, key, value)
    links(uid, rel, dst)
    search  ← FTS5 (title + body)
```

Three properties carry the load:

1. **The index is never authoritative for items.** `tessagraph index rebuild`
   parses every file again. Do not delete `.tessagraph/index.sqlite` by hand:
   the comments, approvals, audit trail and revision history of a project
   without PostgreSQL live only there.
2. **Sync is incremental and flat-memory.** The *unchanged / modified /
   deleted* sets are computed by SQL join against a temp table — no 10^6-entry
   `HashMap`.
3. **Rules are expressed in SQL.** `tessagraph check --fast` validates 10⁶
   artifacts through joins, where the tree path loads everything. Both
   implementations must produce *the same* findings: a parity test enforces
   it.

## 3. Repository sharding

`layout: shard` stores files as `items/<PREFIX>/<NNN>/<ID>.md` (5,000
artifacts per bucket). Consequences:

- no directory beyond 5,000 entries;
- constant depth (3 levels), which git handles well;
- a logical subset (one prefix, one bucket) sparse-checkouts on its own.

`layout: flat` stays the default for small projects: readability wins when
volume justifies nothing.

## 4. What git/jj supports, and what to give it

At 10⁶ files git stays correct but needs help:

```bash
git config core.fsmonitor true
git config core.untrackedCache true
git config feature.manyFiles true
git sparse-checkout set items/REQ items/TC   # materialize only your subsystem
```

For audit, `jj` remains preferable: `jj op log` keeps operation history
without destructive rewrite, and conflicts are materialized in the tree rather
than blocking.

**Honest limit**: `git status` over 10⁶ files takes seconds even with
fsmonitor. That is the price of the "repository is the database" choice.
Teams that cannot pay it should use the "index-only + export" mode, §6.

## 5. The two views (the Polarion duality)

Polarion wins the market on this precise point: the same artifact reads as a
document and works as a table. Tessagraph reproduces that duality on the same
model, with no data duplication:

| View | What it shows | Source |
|---|---|---|
| **Document** (LiveDoc) | the specification as it prints, block by block, editable on click | Typst templates for PDF, HTML rendering for screen |
| **Table** | configurable columns, filters, sort, inline editing, bulk actions | SQLite index |

Both write to the same Markdown files, with the same workflow validation and
the same revision increment. A change made in the table appears in the
document on reload, and vice versa — because there is only one datum.

Screen rendering (HTML) and paper rendering (Typst) share the same Markdown
subset: what you read on screen is what prints, line breaks apart.

## 6. "Index-only" mode

For organizations that refuse a 10⁶-file checkout, the index can become the
working surface: files remain the source, but only the day's modified
artifacts are materialized (partial checkout). The index then serves as the
complete catalog. Designed, not implemented in v0.2.

## 7. What remains to hold 10⁶ in production

- **Event-driven sync** (inotify) to avoid the full sweep: today a cold sync
  sweeps all 10⁶ files;
- **real server-side pagination** in the table view (the API supports it, the
  UI loads by pages);
- **incremental validation**: revalidate only artifacts whose hash changed,
  plus their reverse dependents;
- **index compaction** and scheduled `VACUUM`;
- **per-project partitioning** if a single index exceeds a few GB.
