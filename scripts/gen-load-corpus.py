#!/usr/bin/env python3
"""Corpus de charge 20 000 objets (corpora/load-20k), seed 42 :
5 000 needs / 50 docs (2 niveaux), 5 000 requirements / 30 docs (3 niveaux),
5 000 testcases / 100 docs (4 niveaux), 5 000 designdecisions / 30 docs
(3 niveaux) ; 4 sections par document ; tracabilité aléatoire déterministe
(refines / verified_by / implemented_by) ; git propre pour la redline."""
import json, math, pathlib, shutil, subprocess
from random import Random

ROOT = pathlib.Path(__file__).resolve().parent.parent / "corpora" / "load-20k"
if ROOT.exists():
    shutil.rmtree(ROOT)
TG = ROOT / ".tessagraph"
(TG / "docs").mkdir(parents=True)
(ROOT / "items").mkdir()
(TG / "templates").mkdir()

rng = Random(42)
workflow = {"draft": ["approved"], "approved": ["implemented", "draft", "obsolete"],
            "implemented": ["verified", "approved", "obsolete"], "verified": ["obsolete"], "obsolete": ["draft"]}
links = {"refines": {"from": "need", "to": "requirement"},
         "implemented_by": {"from": "requirement", "to": "designdecision"},
         "verified_by": {"from": "requirement", "to": "testcase"}}
prefixes = {"need": "NED", "requirement": "REQ", "testcase": "TC", "designdecision": "DD"}
# kind -> (nb docs, dossiers par niveau de l'arborescence, libellé)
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
                nodes.append({"id": f"{prefix}-{path}{b+1}", "name": f"{prefix} domaine {path}{b+1}",
                              "docs": next(g), "children": []})
            return nodes
        nodes = []
        for b in range(levels[depth - 1]):
            nodes.append({"id": f"{prefix}-{path}{b+1}", "name": f"{prefix} groupe {path}{b+1}", "docs": [],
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
            secs.append({"id": f"{doc_id.lower()}-s{s+1}", "title": f"{s+1}. {label}s - partie {s+1}", "items": ids})
            for iid in ids:
                item_files[iid] = {
                    "kind": kind, "title": f"{label} {iid}", "doc": doc_id,
                    "section": secs[-1]["title"],
                    "body": (f"{label} generee pour l'epreuve de charge ({doc_id}, partie {s+1}). "
                             f"Comportement attendu du sous-systeme simule {doc_id} : repondre au "
                             f"scenario de charge avec une tracabilite complete et verifiable.")}
            pos += sz
        (TG / "docs" / f"{doc_id}.yaml").write_text(json.dumps(
            {"id": doc_id, "title": title, "template": "spec",
             "description": f"Document de demonstration - {label.lower()}s (corpus de charge 20k).",
             "sections": secs, "release": None, "revision": 1}, ensure_ascii=False, indent=2))
        start += count
        kdocs += 1
    print(f"[gen] {kind}: {kdocs} docs, {count and start} items cumulés")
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
for t in pathlib.Path("examples/acme-aeb/templates").glob("*.typ"):
    shutil.copy(t, TG / "templates" / t.name)
subprocess.run(["git", "init"], cwd=ROOT, capture_output=True)
subprocess.run(["git", "add", "-A", "-f"], cwd=ROOT, capture_output=True)
subprocess.run(["git", "-c", "user.email=load@local", "-c", "user.name=load", "commit", "-qm", "corpus 20k"], cwd=ROOT, capture_output=True)
st = subprocess.run(["git", "status", "--porcelain"], cwd=ROOT, capture_output=True, text=True).stdout
print(f"corpus OK : {total} objets, {len(docs_cfg)} docs, {n_links} liens, git sale={bool(st.strip())}")
