#!/usr/bin/env python3
"""Corpus for scripts/load-users.mjs: a project with OBJECTS objects, 200 in
each document, of four kinds, with links between them and texts whose words are
as unevenly used as those of a language.

usage: gen-users-corpus.py OBJECTS      (in a folder made by `tessagraph init`)
"""

import itertools
import json
import multiprocessing
import os
import random
import sys

PER_DOC = 200
KINDS = [("requirement", "REQ"), ("arch", "ARC"), ("testcase", "TC"), ("risk", "RSK")]
RELS = {"testcase": "covers", "arch": "satisfies"}
STATUSES = ["draft", "in_review", "approved", "implemented", "verified"]
SYLLABLES = "ba ce di fo gu la me ni po ru sa te vi zo tra ble con ment tion ter".split()

_seed = random.Random(1)
WORDS = sorted({"".join(_seed.choices(SYLLABLES, k=_seed.randint(2, 4))) for _ in range(30_000)})
_seed.shuffle(WORDS)
WEIGHTS = list(itertools.accumulate(1 / (i + 3) for i in range(len(WORDS))))


def ident(i: int) -> str:
    return f"{KINDS[i // PER_DOC % 4][1]}-{i + 1:07d}"


def links(rng: random.Random, kind: str, doc: int) -> str:
    """Tests and architecture lead to requirements of the same four documents."""
    if kind not in RELS:
        return ""
    first = doc // 4 * 4 * PER_DOC
    targets = sorted(rng.sample(range(PER_DOC), rng.randint(1, 3)))
    return "links:\n" + "".join(f"  - rel: {RELS[kind]}\n    to: {ident(first + t)}\n" for t in targets)


def write_docs(job: tuple[int, int]) -> None:
    start, end = job
    rng = random.Random(start)
    for doc in range(start, end):
        kind, prefix = KINDS[doc % 4]
        for i in range(doc * PER_DOC, (doc + 1) * PER_DOC):
            folder = f"items/{prefix}/{(i + 1) // 5000:03d}"
            os.makedirs(folder, exist_ok=True)
            words = rng.choices(WORDS, cum_weights=WEIGHTS, k=rng.randint(20, 90))
            title = " ".join(rng.choices(WORDS, cum_weights=WEIGHTS, k=6))
            section = i % PER_DOC // 40 + 1
            half = len(words) // 2
            with open(f"{folder}/{ident(i)}.md", "w", encoding="utf-8") as f:
                f.write(
                    f"---\nid: {ident(i)}\nkind: {kind}\ntitle: {title}\nstatus: {STATUSES[i % 5]}\n"
                    f"revision: 1\nowner: team-{i % 40}\ndoc: DOC-{doc:05d}\nsection: {section} Section {section}\n"
                    f"attrs:\n  priority: {'must' if i % 3 else 'should'}\n{links(rng, kind, doc)}---\n\n"
                    f"{' '.join(words[:half])}.\n\n{' '.join(words[half:])}.\n"
                )


def write_config(docs: int) -> None:
    path = ".tessagraph/config.yaml"
    with open(path, encoding="utf-8") as f:
        former = f.read().splitlines()
    out, in_docs = [], False
    for line in former:
        if in_docs and line and line[0] not in " -":
            in_docs = False
        if line.startswith("docs:"):
            in_docs = True
            out.append("docs:")
            out += [
                f"  - {{id: DOC-{d:05d}, title: Document {d:05d}, kinds: [{KINDS[d % 4][0]}], template: spec}}"
                for d in range(docs)
            ]
        elif not in_docs:
            out.append("layout: shard" if line.startswith("layout:") else line)
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")


def write_tree(docs: int) -> None:
    """Domains of twenty groups, groups of fifty documents."""

    def node(name: str, key: str, first: int, children: list) -> dict:
        filed = [] if children else [f"DOC-{d:05d}" for d in range(first, min(docs, first + 50))]
        return {"id": key, "name": name, "docs": filed, "children": children}

    nodes = [
        node(f"Domain {a // 1000}", f"n{a}", a, [node(f"Group {b // 50}", f"n{a}-{b}", b, []) for b in range(a, min(docs, a + 1000), 50)])
        for a in range(0, docs, 1000)
    ]
    with open(".tessagraph/doctree.json", "w", encoding="utf-8") as f:
        json.dump({"nodes": nodes}, f)


def main() -> None:
    objects = int(sys.argv[1])
    if objects <= 0 or objects % PER_DOC:
        sys.exit(f"OBJECTS must be a multiple of {PER_DOC}")
    docs = objects // PER_DOC
    write_config(docs)
    write_tree(docs)
    step = max(1, docs // 64)
    with multiprocessing.Pool() as pool:
        pool.map(write_docs, [(d, min(docs, d + step)) for d in range(0, docs, step)])
    print(f"{docs * PER_DOC} objects, {docs} documents")


if __name__ == "__main__":
    main()
