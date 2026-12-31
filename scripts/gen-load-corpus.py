#!/usr/bin/env python3
"""Load corpus of 20,000 items (corpora/load-20k), seed 42:
5,000 needs / 50 docs (2 levels), 5,000 requirements / 30 docs (3 levels),
5,000 testcases / 100 docs (4 levels), 5,000 designdecisions / 30 docs
(3 levels); 4 sections per document; deterministic random traceability
(refines / verified_by / implemented_by); clean git for the redline."""
import json, math, pathlib, shutil, subprocess, sys
from random import Random

REPO = pathlib.Path(__file__).resolve().parent.parent
ROOT = REPO / "corpora" / "load-20k"
if ROOT.exists():
    shutil.rmtree(ROOT)
TG = ROOT / ".tessagraph"
(TG / "docs").mkdir(parents=True)
(ROOT / "items").mkdir()
(ROOT / "templates").mkdir()

rng = Random(42)
workflow = {"draft": ["approved"], "approved": ["implemented", "draft", "obsolete"],
            "implemented": ["verified", "approved", "obsolete"], "verified": ["obsolete"], "obsolete": ["draft"]}
links = {"refines": {"from": "need", "to": "requirement"},
         "implemented_by": {"from": "requirement", "to": "designdecision"},
         "verified_by": {"from": "requirement", "to": "testcase"}}
prefixes = {"need": "NED", "requirement": "REQ", "testcase": "TC", "designdecision": "DD"}
# kind -> (doc count, folders per tree level, label)
SPEC = {"need": (50, [10], "Need"), "requirement": (30, [2, 3], "Requirement"),
        "testcase": (100, [2, 2, 5], "Test case"), "designdecision": (30, [3, 2], "Design decision")}

docs_cfg, doctree, item_files, total = [], [], {}, 0
for kind, (n_docs, levels, label) in SPEC.items():
    prefix = prefixes[kind]
    n_leaf = math.prod(levels)
    assert n_leaf * 5 == n_docs, (kind, n_leaf, n_docs)
    all_doc_ids = [f"{prefix}-D{i+1:03d}" for i in range(n_docs)]
    groups = [all_doc_ids[i*5:(i+1)*5] for i in range(n_leaf)]
    g = iter(groups)
    def make(depth, path=""):
        if depth == len(levels):
            nodes = []
            for b in range(levels[depth - 1]):
                nodes.append({"id": f"{prefix}-{path}{b+1}", "name": f"{prefix} domain {path}{b+1}",
                              "docs": next(g), "children": []})
            return nodes
        nodes = []
        for b in range(levels[depth - 1]):
            nodes.append({"id": f"{prefix}-{path}{b+1}", "name": f"{prefix} group {path}{b+1}", "docs": [],
                          "children": make(depth + 1, f"{path}{b+1}.")})
        return nodes
    doctree.append({"id": prefix, "name": label + "s", "docs": [], "children": make(1)})
    per_doc, rem = divmod(5000, n_docs)
    start = 0
    kdocs = 0
    for num, doc_id in enumerate(all_doc_ids, 1):
        count = per_doc + (1 if num <= rem else 0)
        title = f"{label} - document {num:03d}"
        docs_cfg.append({"id": doc_id, "title": title, "kinds": [kind], "template": "spec"})
        base = count // 4
        sizes = [base + (1 if s < count % 4 else 0) for s in range(4)]
        secs, pos = [], start
        for s, sz in enumerate(sizes):
            ids = [f"{prefix}-{pos + k + 1:05d}" for k in range(sz)]
            secs.append({"id": f"{doc_id.lower()}-s{s+1}", "title": f"{s+1}. {label}s - part {s+1}", "items": ids})
            for iid in ids:
                item_files[iid] = {
                    "kind": kind, "title": f"{label} {iid}", "doc": doc_id,
                    "section": secs[-1]["title"],
                    "body": (f"{label} generated for the load test ({doc_id}, part {s+1}). "
                             f"Expected behavior of the simulated subsystem {doc_id}: meet the "
                             f"load scenario with complete and verifiable traceability.")}
            pos += sz
        (TG / "docs" / f"{doc_id}.yaml").write_text(json.dumps(
            {"id": doc_id, "title": title, "template": "spec",
             "description": f"Demo document - {label.lower()}s (20k load corpus).",
             "sections": secs, "release": None, "revision": 1}, ensure_ascii=False, indent=2))
        start += count
        kdocs += 1
    print(f"[gen] {kind}: {kdocs} docs, {count and start} items so far")
    total += start
assert total == 20000, total

need_ids = [i for i, v in item_files.items() if v["kind"] == "need"]
req_ids  = [i for i, v in item_files.items() if v["kind"] == "requirement"]
tc_ids   = [i for i, v in item_files.items() if v["kind"] == "testcase"]
dd_ids   = [i for i, v in item_files.items() if v["kind"] == "designdecision"]
n_links = 0
for iid, v in item_files.items():
    lk = []
    if v["kind"] == "need":
        lk = [{"rel": "refines", "to": rng.choice(req_ids)} for _ in range(rng.randint(1, 3))]
    elif v["kind"] == "requirement":
        lk = [{"rel": "verified_by", "to": rng.choice(tc_ids)} for _ in range(rng.randint(1, 2))]
        lk += [{"rel": "implemented_by", "to": rng.choice(dd_ids)} for _ in range(rng.randint(0, 2))]
    if lk:
        seen, uniq = set(), []
        for l in lk:
            if (l["rel"], l["to"]) not in seen:
                seen.add((l["rel"], l["to"]))
                uniq.append(l)
        v["links"] = uniq
        n_links += len(uniq)

def fm_yaml(iid, v):
    lines = ["---", f"id: {iid}", f"kind: {v['kind']}", f"title: {v['title']}",
             "status: draft", "revision: 1", "owner: load", f"doc: {v['doc']}",
             f"section: {v['section']}", f"number: '{iid.split('-')[1]}'"]
    if "links" in v:
        lines.append("links:")
        for l in v["links"]:
            lines.append(f"- rel: {l['rel']}")
            lines.append(f"  to: {l['to']}")
    lines.append("---")
    return "\n".join(lines)

for iid, v in sorted(item_files.items()):
    (ROOT / "items" / f"{iid}.md").write_text(fm_yaml(iid, v) + "\n\n" + v["body"] + "\n")

(TG / "doctree.json").write_text(json.dumps({"nodes": doctree}, ensure_ascii=False, indent=2))
(TG / "config.yaml").write_text(json.dumps(
    {"project": "Demo Load 20k", "key": "LOAD", "layout": "flat", "prefixes": prefixes,
     "workflow": workflow, "links": links, "required_attrs": {}, "docs": docs_cfg,
     "display": {"template": "{kind}-{number}"}}, ensure_ascii=False, indent=2))
(ROOT / ".gitignore").write_text("index.sqlite\n*.sqlite\n.build/\n.tessagraph/build/\n.tessagraph/baselines/\n.tessagraph/index.sqlite*\n.tessagraph/doctree.json\n")
for t in (REPO / "examples" / "acme-aeb" / "templates").glob("*.typ"):
    shutil.copy(t, ROOT / "templates" / t.name)


def git(*args):
    done = subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True)
    if done.returncode:
        # config.yaml tells load-serve.sh that the corpus is complete.
        (TG / "config.yaml").unlink()
        sys.exit(f"git {args[0]} failed, corpus unusable: {done.stderr.strip()}")
    return done.stdout


git("init", "-q")
git("add", "-A")
git("-c", "user.email=load@local", "-c", "user.name=load", "-c", "commit.gpgsign=false",
    "commit", "-qm", "corpus 20k")
dirty = bool(git("status", "--porcelain").strip())
print(f"corpus OK: {total} items, {len(docs_cfg)} docs, {n_links} links, git dirty={dirty}")
