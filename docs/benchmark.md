# Benchmark

These numbers come from `tessagraph bench`, run on version 0.1.0. They show the
order of magnitude to expect, not a guarantee.

**Machine**: 4 virtual CPUs (Intel Xeon, 2.60 GHz), 15 GB of memory, Linux
x86-64. **Data**: generated objects of seven kinds, with two lines of text each.

## Index and queries

| Measure | 100,000 objects | 1,000,000 objects |
|---|---|---|
| First index of all files | 5.7 s | 64 s |
| Next index, nothing changed | 0.5 s | 6.5 s |
| Size of the index | 80 MB | 794 MB |
| First object of the list | 0.4 ms | 0.3 ms |
| 100 objects with a given status | 1.1 ms | 1.8 ms |
| 100 objects with a common word | 0.8 ms | 1.3 ms |
| 100 objects of a given kind | 20 ms | 177 ms |

Peak memory stays near 640 MB for a million objects.

Filtering by kind is slower because the result is sorted without a suitable
index. This can be improved.

The text query looks for a word that every object contains, so the first hundred
matches come at once. A rare word makes SQLite read all the texts and takes
longer. The web interface uses another engine, Tantivy, for its search.

## Rules and coverage

| Measure | 20,000 objects | 100,000 objects | 1,000,000 objects |
|---|---|---|---|
| Rules, computed in the index | 0.02 s | 0.12 s | 0.9 s |
| Coverage, computed in the index | 0.01 s | 0.03 s | 0.2 s |

These two lines measure the index, which `bench` queries directly. The commands
below read the files instead:

| Command | 20,000 objects | 100,000 objects | 1,000,000 objects |
|---|---|---|---|
| `tessagraph check` | 0.4 s | 2.4 s | 28 s |
| `tessagraph gate` | 0.5 s | 2.5 s | 29 s |
| `tessagraph stats` | 0.6 s | 2.1 s | Not measured |
| `tessagraph suspects` | 0.4 s | 2.4 s | Not measured |
| `tessagraph matrix` | 1.4 s | 35 s | Not measured |

These times are for files that the system already holds in memory. When they
come from the disk, a run takes longer: the first `check` of a million objects
took 2 min 39 s. `check` and `gate` use about 2 GB of memory at that size.

`matrix` grows faster than the project, because its table has one cell for each
pair of a requirement and a test.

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
