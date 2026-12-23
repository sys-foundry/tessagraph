# Analyse NetLog corrigee : chemin reseau des sources baselines/collections + stalls.
import json, sys
d = json.load(open(sys.argv[1]))
c = d.get("constants", {})
rev = {v: k for k, v in c.get("logEventTypes", {}).items()}
events = d["events"]
def tn(e):
    return rev.get(e["type"], str(e["type"]))
ids = {}
for e in events:
    p = e.get("params") or {}
    u = str(p.get("url", ""))
    if "baselines" in u or "collections" in u:
        ids[e["source"]["id"]] = u.split("?")[0].split("/")[-1] + "@" + str(e.get("source", {}).get("start_time", ""))
if not ids:
    print("aucune source baselines/collections avec url")
t0 = int(events[0]["time"]) if events else 0
n = 0
for e in events:
    if e["source"]["id"] in ids and n < 50:
        print(ids[e["source"]["id"]], int(e["time"]) - t0, tn(e), str(e.get("params", ""))[:80])
        n += 1
stalled = [(e["source"]["id"], tn(e), int(e["time"]) - t0) for e in events if "STALLED" in tn(e)]
print("STALLED:", stalled[:12], "total:", len(stalled))
