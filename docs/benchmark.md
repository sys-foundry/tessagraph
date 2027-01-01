# Benchmark

These numbers come from `tessagraph bench`, run on version 0.2.0. They show the
order of magnitude to expect, not a guarantee.

**Machine**: 4 virtual CPUs (Intel Xeon, 2.80 GHz), 15 GB of memory, Linux
x86-64. **Data**: generated objects of seven kinds, with two lines of text each.

## Index and queries

| Measure | 100,000 objects | 1,000,000 objects |
|---|---|---|
| First index of all files | 9.7 s | 107 s |
| Next index, nothing changed | 0.6 s | 6.7 s |
| Size of the index | 88 MB | 887 MB |
| First object of the list | 0.4 ms | 0.3 ms |
| 100 objects with a given status | 1.7 ms | 1.8 ms |
| 100 objects with a common word | 1.6 ms | 1.8 ms |
| 100 objects of a given kind | 1.7 ms | 1.7 ms |

Peak memory stays near 620 MB for a million objects.

Version 0.1.0, on the same machine, makes its first index of 100,000 objects in
9.1 s, and needs 25 ms to find 100 objects of a given kind.

The text query looks for a word that every object contains, so the first hundred
matches come at once. A rare word makes SQLite read all the texts and takes
longer. The web interface uses another engine, Tantivy, for its search.

## Many people at once

A hundred people work on the web server at the same time. Each one searches
(35 % of the actions), opens objects (30 %) and documents (20 %), reads tables
(10 %) and saves a title (5 %), with five seconds between two actions on average.
All of them receive the live events. The project holds a million objects, in
5,000 documents of 200, with links.

**Machine**: 4 virtual CPUs (Intel Xeon, 2.10 GHz), 15 GB of memory. The
simulated people run on the same machine. Times are in milliseconds, as seen by
the client, for version 0.2.0.

| Action | Half of the answers | 95 % | 99 % | Slowest |
|---|---|---|---|---|
| Open an object | 1 | 2 | 3 | 30 |
| Search | 3 | 7 | 10 | 24 |
| Open a document | 6 | 8 | 9 | 17 |
| Rows of a table | 5 | 7 | 8 | 9 |
| Save | 15 | 26 | 30 | 32 |

With one second between two actions, five times the traffic, the figures stay the
same: 95 % of the searches take 7 ms, and 95 % of the saves 22 ms.

Version 0.1.0 read the files of the project again at each change. With the same
people, an object took 1.2 s to open when nobody saved, and some requests had no
answer after 20 s when 5 % of the actions were saves.

In the browser, with the same people at work, a document of 200 objects is on
screen in 0.2 to 0.3 s, a search result in 0.3 s, and a save is confirmed in
0.2 s. The interface starts in 0.6 s.

The server needs 41 s to start on a million objects, and about 4.4 GB of memory.
On 100,000 objects, it starts in 4 s.

## Rules and coverage

| Measure | 20,000 objects | 100,000 objects | 1,000,000 objects |
|---|---|---|---|
| Rules, computed in the index | 0.06 s | 0.2 s | 1.5 s |
| Coverage, computed in the index | 0.01 s | 0.03 s | 0.2 s |

These two lines measure the index, which `bench` queries directly. The commands
below read the files instead:

| Command | 20,000 objects | 100,000 objects | 1,000,000 objects |
|---|---|---|---|
| `tessagraph check` | 0.4 s | 1.9 s | 20 s |
| `tessagraph gate` | 0.4 s | 1.9 s | 14 s |
| `tessagraph stats` | 0.4 s | 1.5 s | Not measured |
| `tessagraph suspects` | 0.3 s | 1.7 s | Not measured |
| `tessagraph matrix` | 1.9 s | 47 s | Not measured |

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

```bash
tessagraph init --root /tmp/many "Many people"
(cd /tmp/many && python3 "$OLDPWD/scripts/gen-users-corpus.py" 1000000)
tessagraph serve --root /tmp/many --port 7801 &
curl -sf -o /dev/null --retry 120 --retry-delay 1 --retry-connrefused http://127.0.0.1:7801/api/projects
node scripts/load-users.mjs 7801 1000000 100 60
```

The second group plays the people: port, objects, people, seconds.

`--reuse` keeps the files of the previous run. Without it, the command empties the
folder of a previous run before it starts. It refuses a folder that holds
anything else.

## What this does not measure

- People who ask for PDF files, redlines or the full matrix meanwhile: each of
  these reads the whole project.
- A slow network between the server and the people.
- Real texts, which are longer and more varied.
- A network disk, which is much slower than a local one.
