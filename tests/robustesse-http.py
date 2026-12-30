import os, socket, json, threading
ITEM = os.environ.get("ALM_ITEM", "ACME-00009")
DOC = os.environ.get("ALM_DOC", "SRS")

PORT = int(__import__("os").environ.get("ALM_PORT", 8123))
def call(method, path, body=None, raw=None):
    s = socket.create_connection(("127.0.0.1", PORT), timeout=60)
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else b"")
    req = (f"{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n"
           f"Content-Length: {len(data)}\r\nConnection: close\r\n\r\n").encode() + data
    s.sendall(req); buf = b""
    while True:
        c = s.recv(65536)
        if not c: break
        buf += c
    s.close()
    head, _, rest = buf.partition(b"\r\n\r\n")
    return int(head.split()[1]), rest.decode(errors="replace")

ok = 0; total = 0
def check(name, cond, detail=""):
    global ok, total
    total += 1
    if cond: ok += 1
    print(f"[{'OK' if cond else 'FAIL':4}] {name:<46} {detail[:96]}")

# --- injection / round-trip ---
weird = 'Quote " apostrophe \' backslash \\ unicode Ω中→ tab\there'
st, b = call("PATCH", f"/api/item/{ITEM}", {"title": weird})
check("title with quotes/unicode accepted", st == 200, str(st))
st, b = call("GET", f"/api/items?q={ITEM}&limit=5")
got = next((r for r in json.loads(b).get("items", []) if r["id"] == ITEM), {})
check("title read back identically", got.get("title") == weird, repr(got.get("title", ""))[:70])

long_val = "x" * 4000
st, _ = call("PATCH", f"/api/item/{ITEM}", {"attrs": {"asil": long_val}})
st2, b2 = call("GET", f"/api/items?q={ITEM}&limit=5")
got2 = next((r for r in json.loads(b2).get("items", []) if r["id"] == ITEM), {})
check("4000-character attribute preserved", st == 200 and len((got2.get("attrs") or {}).get("asil", "")) == 4000,
      f"{st} len={len((got2.get('attrs') or {}).get('asil',''))}")

# --- pagination bounds ---
st, b = call("GET", "/api/items?limit=-5")
check("negative limit does not break", st == 200, str(st))
st, b = call("GET", "/api/items?limit=999999")
n = len(json.loads(b).get("items", []))
check("huge limit capped", st == 200 and n <= 2000, f"{n} rows")
st, b = call("GET", "/api/items?offset=999999")
check("offset out of bounds -> empty list", st == 200 and json.loads(b).get("items") == [], str(st))

# --- traversal on the new routes ---
for name, path, body, expect in [
    ("baseline name traversing ../evil", "/api/baselines", {"name": "../../evil"}, 400),
    ("collection id ../evil", "/api/collections", {"id": "../EVIL"}, 400),
    ("presentation card ../x.typ", "/api/presentation", {"default_card": "../x.typ", "cards": {}}, 400),
    ("workflow unknown state", "/api/workflow", {"default": {"drafting": ["x"]}}, 400),
    ("template PUT traversal", "/api/template?path=../../tmp/x.typ", "x", 400),
]:
    st, b = call("PUT" if path.startswith("/api/workflow") or path.startswith("/api/presentation") or path.startswith("/api/template") else "POST", path, body if body != "x" else None, raw=b"x" if body == "x" else None)
    check(name, st == expect, f"{st} {b[:60]}")

# --- card validation now advisory ---
st, b = call("GET", f"/api/docspec/{DOC}")
spec = json.loads(b).get("spec", {})
st, b = call("PUT", f"/api/docspec/{DOC}", spec)
warn = json.loads(b).get("warnings", []) if st == 200 else []
check("docspec PUT accepted (warnings)", st == 200, f"{st} warnings={len(warn)}")

# --- bulk concurrency ---
rows = json.loads(call("GET", "/api/items?limit=200")[1]).get("items", [])
ids = [r["id"] for r in rows[:6]]
def bulk():
    call("POST", "/api/bulk", {"ids": ids, "status": "in_review"})
ths = [threading.Thread(target=bulk) for _ in range(4)]
[t.start() for t in ths]; [t.join() for t in ths]
st, b = call("GET", "/api/items?limit=200")
after = {r["id"]: r["status"] for r in json.loads(b).get("items", [])}
check("bulk concurrent: homogeneous state", len({after.get(i) for i in ids}) == 1, str({i: after.get(i) for i in ids})[:80])

# --- consistency after writes ---
st, b = call("GET", "/api/workflow")
d = json.loads(b)
check("workflow readable after writes", st == 200 and "default" in d, f"{st} types={len(d.get('types', {}))}")
st, b = call("GET", "/api/baselines")
check("baselines readable", st == 200, b[:60])

print(f"\n{ok}/{total} checks passed")
