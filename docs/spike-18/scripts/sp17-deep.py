# Plongee NetLog run gele (A) : url_requests sans reponse lue + cycle de vie des sockets.
import json, sys
d = json.load(open(sys.argv[1]))
c = d.get("constants", {})
rev = {v: k for k, v in c.get("logEventTypes", {}).items()}
styp = {v: k for k, v in c.get("logSourceType", {}).items()}
events = d["events"]
t0 = int(events[0]["time"])
urls = {}   # source id -> url
for e in events:
    p = e.get("params") or {}
    if "url" in p and "/api/" in str(p["url"]):
        urls[e["source"]["id"]] = str(p["url"]).split(str(d.get("constants", {}).get("logEventTypes", "")))[-1][:60]
from collections import defaultdict
sev = defaultdict(list)
for e in events:
    sev[e["source"]["id"]].append(e)
print("== url_requests /api/ : fin de transaction ==")
for sid, u in urls.items():
    evs = sev.get(sid, [])
    names = [rev.get(x["type"], str(x["type"])) for x in evs]
    start = min(int(x["time"]) for x in evs) - t0
    end = max(int(x["time"]) for x in evs) - t0
    ok = "HTTP_TRANSACTION_READ_RESPONSE_HEADERS" in names
    bound = [x["params"]["source_dependency"]["id"] for x in evs if rev.get(x["type"], "") == "HTTP_STREAM_REQUEST_BOUND"]
    print(f"src{sid} {u.split('?')[0][-28:]} t={start}..{end} resp_read={ok} socket={bound}")
print("== sockets (type " + str(styp.get('SOCKET', '?')) + ") cycle de vie ==")
socktyp = styp.get('SOCKET')
n = 0
for sid, evs in sev.items():
    if not evs or evs[0]["source"]["type"] != socktyp:
        continue
    names = [(rev.get(x["type"], str(x["type"])), int(x["time"]) - t0) for x in evs]
    t_start = names[0][1]
    t_end = names[-1][1]
    has_close = any("CLOSE" in nm for nm, _ in names)
    nread = sum(1 for nm, _ in names if "READ" in nm)
    nwrite = sum(1 for nm, _ in names if "WRITE" in nm)
    if n < 20:
        print(f"sock{sid} t={t_start}..{t_end} closed={has_close} reads={nread} writes={nwrite} evs={[nm for nm,_ in names][:8]}")
    n += 1
print("sockets total:", n)
