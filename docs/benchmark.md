# Benchmark — 10⁶ artifacts, measured

Every value below comes from a real run of `tessagraph bench --items 1000000`,
not an extrapolation.

**Environment**: 2 vCPU, 4 GB RAM, ext4 disk (`/dev/vdc`, 18 GB free),
Rust 1.100 `--release`, Typst 0.15.1. Synthetic corpus: 1,000,000 artifacts
across 7 types, 5 statuses, `verified_by` links between requirements and
tests, ~2-line Markdown bodies.

---

## Results

| Measure | Value | Comment |
|---|---|---|
| Corpus generation | **21.4 s** | 1,000,000 files, 200 shard directories |
| Cold index (first pass) | **237.8 s** | 1,000,000 files read and parsed, 1,000,000 rows inserted |
| Warm index (second pass) | **10.3 s** | 1,000,000 `stat`, 0 files re-parsed |
| Index size | **818 MB** | items + attributes + links + full-text index |
| Query by ID | **0.6 ms** | unique index on `items.id` |
| `status = approved`, 100 rows | **0.6 ms** | index `(kind, status)` |
| `kind = requirement`, 100 sorted rows | **149.8 ms** | see below |
| Text search (`LIKE` on title + body) | **215 ms** | scan of the 10⁶ indexed rows |

## An honest reading

**What holds.** Point queries and status filters are sub-millisecond at 10⁶
rows — the part that matters daily (open a requirement, filter a table). Warm
sync drops from 238 s to 10 s because nothing is re-parsed: only files whose
`size` or `mtime` moved are re-read.

**What costs.** Cold sync remains *O(files)*: 238 s for 10⁶ files, mostly
`sys` time (index read/write). Acceptable as a background task (CI,
post-merge), not in an interactive loop. Planned mitigations: `inotify` for an
event-driven mode, incremental validation by hash.

**Text search.** 215 ms over 10⁶ titles with `LIKE` is a scan, not full-text.
FTS5 was removed from the SQLite path after a correctness defect on bodies;
PostgreSQL uses `to_tsvector` + GIN and remains the fast path. Measured, not
estimated.

**The `kind = requirement` case.** 149.8 ms while `status` costs 0.6 ms:
sorting by `id` over 142,857 filtered rows (1/7 of the corpus) pays a sort,
where `status = approved` hits a more selective index. A plan defect, not a
model limit; a covering `(kind, id)` index would bring it back
sub-millisecond.

**Memory.** Peak stays under 1 GB: sync computes the *unchanged / modified /
deleted* sets by SQL join against a temp table, never materializing 10⁶
entries in RAM. That is what fits a 4 GB machine.

## Compared with the tree path (v0.1)

The v0.1 path (`Project::load`: read and parse the whole tree into memory) is
kept for correctness and compatibility. Competitive up to ~10⁴ artifacts
(tens of ms), then unusable: at 10⁶ it would need several GB of RAM and
minutes per command.

That is exactly the justification for the index — and why v0.1 would have
failed the "10⁶ as standard" requirement.

## Reproducing

```bash
cargo build --release
./target/release/tessagraph bench --items 1000000 --dir /tmp/tessagraph-bench
```

The corpus is kept between runs with `--reuse`, letting you measure queries
without paying generation again.

## What this benchmark does not prove

- It does not measure performance **under concurrent load** (several
  simultaneous editors): the editing server is single-user in v0.2.
- The corpus is synthetic: real distributions of body sizes, attributes and
  links will shift the index size (±30 % plausible).
- The sandbox disk is a network volume (`vdc`): absolute values would be
  better on local NVMe, worse on remote NFS.
