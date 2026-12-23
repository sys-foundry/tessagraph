"""Parité des deux moteurs d'index : SQLite (local) et PostgreSQL (équipe).

Les deux implémentations de requêtes sont séparées (`lib.rs` / `pg.rs`). Deux
implémentations qui divergent silencieusement, c'est un référentiel qui répond
deux choses selon le moteur : ce test le détecte.

    DATABASE_URL=postgres://user:pass@host/db?sslmode=require \
        python3 tests/parite_pg.py --root /chemin/projet

Sans DATABASE_URL, le test est **ignoré** (code 0) et le dit : il ne prétend pas
avoir vérifié quoi que ce soit.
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
        print("SKIP  parite sqlite/pg : DATABASE_URL absent")
        return 0

    rc, out, err = run(["index", "sync", "--root", a.root])
    if rc != 0:
        rc, out, err = run(["index", "rebuild", "--root", a.root])
    if rc != 0:
        print(f"ECHEC index local rc={rc} {err.strip()[:200]}")
        return 1

    rc, sqlite_out, err = run(["query", "--root", a.root, "--limit", a.limit])
    if rc != 0:
        print(f"ECHEC query sqlite rc={rc} {err.strip()[:200]}")
        return 1

    rc, out, err = run(["pg-sync", "--url", url, "--root", a.root])
    if rc != 0:
        print(f"ECHEC pg-sync rc={rc} {err.strip()[:200]}")
        return 1

    rc, pg_out, err = run(["pg-query", "--url", url, "--limit", a.limit])
    if rc != 0:
        print(f"ECHEC pg-query rc={rc} {err.strip()[:200]}")
        return 1

    a_ids, b_ids = ids(sqlite_out), ids(pg_out)
    if not a_ids:
        print("ECHEC aucun identifiant lu côté sqlite")
        return 1

    only_sqlite = sorted(a_ids - b_ids)
    only_pg = sorted(b_ids - a_ids)
    if only_sqlite or only_pg:
        print(f"ECHEC divergence : {len(a_ids)} sqlite / {len(b_ids)} pg")
        print(f"  absents de pg     : {only_sqlite[:10]}")
        print(f"  absents de sqlite : {only_pg[:10]}")
        return 1

    print(f"OK    parite sqlite/pg : {len(a_ids)} identifiants identiques")
    return 0


if __name__ == "__main__":
    sys.exit(main())
