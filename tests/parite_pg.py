"""Parity of the two index engines: SQLite (local) and PostgreSQL (team).

The two query implementations are separate (`lib.rs` / `pg.rs`). Two
implementations that silently drift mean a repository that answers
differently depending on the engine: this test detects it.

    DATABASE_URL=postgres://user:pass@host/db?sslmode=require \
        python3 tests/parite_pg.py --root /path/to/project

Without DATABASE_URL, the test **skips itself** (exit 0) and says so: it does
not claim to have verified anything.
"""
import argparse
import os
import re
import subprocess
import sys

BIN = os.environ.get("ALM_BIN", "target/release/tessagraph")
ID = re.compile(r"^([A-Z]{2,4}-[0-9]{4})\b")


def run(args):
    p = subprocess.run([BIN] + args, capture_output=True, text=True)
    return p.returncode, p.stdout, p.stderr


def ids(stdout):
    out = set()
    for line in stdout.splitlines():
        m = ID.match(line.strip())
        if m:
            out.add(m.group(1))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".")
    ap.add_argument("--limit", default="1000")
    a = ap.parse_args()

    url = os.environ.get("DATABASE_URL", "").strip()
    if not url:
        print("SKIP  sqlite/pg parity: DATABASE_URL missing")
        return 0

    rc, out, err = run(["index", "sync", "--root", a.root])
    if rc != 0:
        rc, out, err = run(["index", "rebuild", "--root", a.root])
    if rc != 0:
        print(f"FAIL local index rc={rc} {err.strip()[:200]}")
        return 1

    rc, sqlite_out, err = run(["query", "--root", a.root, "--limit", a.limit])
    if rc != 0:
        print(f"FAIL sqlite query rc={rc} {err.strip()[:200]}")
        return 1

    rc, out, err = run(["pg-sync", "--url", url, "--root", a.root])
    if rc != 0:
        print(f"FAIL pg-sync rc={rc} {err.strip()[:200]}")
        return 1

    rc, pg_out, err = run(["pg-query", "--url", url, "--limit", a.limit])
    if rc != 0:
        print(f"FAIL pg-query rc={rc} {err.strip()[:200]}")
        return 1

    a_ids, b_ids = ids(sqlite_out), ids(pg_out)
    if not a_ids:
        print("FAIL no id read on the sqlite side")
        return 1

    only_sqlite = sorted(a_ids - b_ids)
    only_pg = sorted(b_ids - a_ids)
    if only_sqlite or only_pg:
        print(f"FAIL divergence: {len(a_ids)} sqlite / {len(b_ids)} pg")
        print(f"  missing from pg     : {only_sqlite[:10]}")
        print(f"  missing from sqlite : {only_pg[:10]}")
        return 1

    print(f"OK    sqlite/pg parity: {len(a_ids)} identical ids")
    return 0


if __name__ == "__main__":
    sys.exit(main())
