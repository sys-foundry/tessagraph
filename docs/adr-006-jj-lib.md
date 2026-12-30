# ADR-006 — jj-lib: evaluated, not adopted as default engine

**Status**: accepted
**Question**: call git and jj as programs, or embed the `jj-lib` library?

This decision completes [ADR-005](adr-005-storage.md). It is about access to the
version control system, not about storage.

## The question

Tessagraph delegates history to git/jj. Today it does so by **spawning the
command** (`Command::new("jj")`). `jj-lib` would do the same **in-process**,
no external binary, no output parsing. Should we switch?

## What was measured, not assumed

We built a prototype, measured it, then discarded it:

| Measure | Value |
|---|---|
| Version evaluated | `jj-lib` 0.47.1 (Apache-2.0), released 2026-11-05 |
| Rust required by the crate | 1.97.1 — our toolchain is 1.100.1, compatible |
| Packages added to the tree | **228** (vs 141 today) |
| Compile time (release, from scratch) | **3 min 01 s** |
| Result | **compiles**, but the first API tried does not exist |

The last point is not a detail. [jj's architecture
documentation](https://docs.jj-vcs.dev/latest/technical/architecture/) states
it itself:

> A lot of thought has gone into making the library crate's API easy to use, but
> not much has gone into "details" such as which collection types are used, or
> which symbols are exposed in the API.

Verified immediately: `StoreFactories::default()` does not exist in 0.47.1 —
it is `StoreFactories::empty()`. An API that reorganizes itself between two
minor versions breaks builds without notice.

## The decisive fact: the needed surface is tiny

Everything Tessagraph asks of the VCS fits in **two operations**:

1. current revision + dirty tree → used by `baseline create`;
2. restore paths from a revision → used by `baseline restore`.

Everything else (branches, reviews, merges, `describe`, diff) is never called:
the user does it with their own tool — exactly what ADR-005 wants
("review is a diff").

## The decision

**The command line stays the default implementation, behind a seam** —
`tessagraph_core::vcs::Backend`, with its two methods `capture` and `restore`.
Consequences:

- no packages added, no compile cost, `cargo audit` unchanged;
- Tessagraph works with **any installed jj or git version** — the user picks
  the binary, including a distribution-patched one;
- an in-process engine can be added **behind the same trait**, without
  touching the rest of the code.

## When to revisit `jj-lib`

Three cumulative conditions, rechecked before any adoption:

1. jj-lib publishes an **API stability guarantee** (or we commit to following
   its breaks at every minor version);
2. the need exceeds two operations — e.g. a `--watch` on the op log, or
   per-change metadata reads without `jj log`;
3. the measured cost (228 packages, 3 min) stays acceptable for users, or the
   engine becomes an **optional feature** (`--features jj-lib`) that does not
   penalize the default build.

Until all three hold, adding 228 packages and 3 minutes of compilation to
avoid two `Command::new` is a bad trade.

## What this decision costs

- If jj-lib becomes the normal path, `vcs.rs` must be rewritten. It is a small
  file.
- While going through the CLI, a tool error is read from `stderr` rather than
  an error type: `restore` returns the raw message — enough for a user
  diagnosis.

## Verification

[`vcs_backend.rs`](../crates/tessagraph-core/tests/vcs_backend.rs) creates a real git repository
and exercises the seam: detection, revision capture, dirty-tree detection,
restoring a modified file. If this test passes, the contract a future
`jj-lib` engine must honor is explicit.
