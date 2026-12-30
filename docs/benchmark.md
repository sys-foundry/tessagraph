# Benchmark

These numbers come from `tessagraph bench`, run on version 0.1.0. They show the
order of magnitude to expect, not a guarantee.

**Machine**: 4 virtual CPUs (Intel Xeon, 2.60 GHz), 15 GB of memory, Linux
x86-64. **Data**: generated objects of seven kinds, with two lines of text each.

## Index and queries

| Measure | 100,000 objects | 1,000,000 objects |
|---|---|---|
| First index of all files | 5.9 s | 60 s |
| Next index, nothing changed | 0.4 s | 5.0 s |
| Size of the index | 75 MB | 752 MB |
| First object of the list | 0.2 ms | 0.3 ms |
| 100 objects with a given status | 1.1 ms | 1.2 ms |
| 100 objects with a common word | 1.0 ms | 1.1 ms |
| 100 objects of a given kind | 21 ms | 166 ms |

Peak memory stays near 640 MB for a million objects.

Filtering by kind is slower because the result is sorted without a suitable
index. This can be improved.

The text query looks for a word that every object contains, so the first hundred
matches come at once. A rare word makes SQLite read all the texts and takes
longer. The web interface uses another engine, Tantivy, for its search.

## Rules and coverage

| Measure | 20,000 objects | 100,000 objects | 1,000,000 objects |
|---|---|---|---|
| Rules, computed in the index | 0.2 s | 4.7 s | Stopped after 4 minutes |
| Coverage, computed in the index | 0.2 s | 4.7 s | Not measured |

`tessagraph check` reads the files instead of the index: 2.1 s for 20,000 objects.

**This is the current limit.** Up to about a hundred thousand objects, rules and
coverage answer in seconds. Beyond that, they do not scale yet.

## Reproduce

```bash
tessagraph bench --items 100000 --dir /tmp/tessagraph-bench
tessagraph bench --items 100000 --dir /tmp/tessagraph-bench --reuse
```

`--reuse` keeps the files of the previous run. Without it, the command empties the
folder of a previous run before it starts. It refuses a folder that holds
anything else.

## What this does not measure

- Several people who edit at the same time.
- Real texts, which are longer and more varied.
- A network disk, which is much slower than a local one.
