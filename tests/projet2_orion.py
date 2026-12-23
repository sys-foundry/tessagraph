"""Second-project suite: another domain (Orion payload), another id set.
Usage: python3 projet2_orion.py [port]   (default 8124)
Proves the product is not wired to the demo project.
"""
import os, json, socket, sys
os.environ.pop("HTTP_PROXY", None); os.environ.pop("HTTPS_PROXY", None)
os.environ.pop("http_proxy", None); os.environ.pop("https_proxy", None)
from playwright.sync_api import sync_playwright

PORT = int(sys.argv[1] if len(sys.argv) > 1 else os.environ.get("ALM_PORT", 8124))
# Project under test: set ALM_KEY / ALM_MIN_ITEMS / ALM_DOC to reuse this suite
# on any repository instead of the Orion fixture.
KEY = os.environ.get("ALM_KEY", "ORN")
MIN_ITEMS = int(os.environ.get("ALM_MIN_ITEMS", 7))
DOC = os.environ.get("ALM_DOC", "SRS")
TITLE_HINT = os.environ.get("ALM_TITLE_HINT", "Orion")
BASE = f"http://127.0.0.1:{PORT}"
SHOTS = "/home/user/workspace/ui-shots"
ok = tot = 0
def check(name, cond, detail=""):
    global ok, tot
    tot += 1; ok += bool(cond)
    print(f"[{'OK' if cond else 'FAIL':4}] {name:<48} {str(detail)[:80]}")

def call(path):
    s = socket.create_connection(("127.0.0.1", PORT), timeout=30)
    s.sendall(f"GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n".encode())
    buf = b""
    while True:
        c = s.recv(65536)
        if not c: break
        buf += c
    s.close()
    return json.loads(buf.partition(b"\r\n\r\n")[2].decode(errors="replace"))

items = call("/api/items?limit=500")["items"]
check(f"API liste les artefacts ({KEY})", len(items) >= MIN_ITEMS, f"{len(items)} objets")
check("aucun identifiant issu du projet de démo",
      not any(i["id"].startswith(("REQ-AEB", "TC-STP")) for i in items), sorted({i['id'][:6] for i in items}))
sus = call("/api/suspects")["rows"]
check("suspects détectés sur Orion", len(sus) >= 1, [s["id"] for s in sus])
check("préfixe projet appliqué", call("/api/bootstrap")["project"]["key"] == KEY,
      call("/api/bootstrap")["project"]["key"])

with sync_playwright() as p:
    b = p.chromium.launch(args=["--no-proxy-server", "--no-sandbox"])
    pg = b.new_page(viewport={"width": 1500, "height": 950})
    errs = []; pg.on("pageerror", lambda e: errs.append(str(e)))
    pg.goto(BASE + "/", wait_until="domcontentloaded", timeout=25000); pg.wait_for_timeout(2200)
    body = pg.inner_text("body")
    check(f"document {DOC} rendu", TITLE_HINT in body, body[:60].replace("\n", " "))
    check("tableau Markdown rendu en HTML", pg.locator("table.mdtable").count() > 0,
          pg.locator("table.mdtable").count())
    pg.click("#tabTable"); pg.wait_for_timeout(2500)
    check("table peuplée sur Orion", pg.locator("table.grid tbody tr[data-id]").count() == len(items),
          pg.locator("table.grid tbody tr[data-id]").count())
    pg.click("#tabSchema"); pg.wait_for_timeout(2500)
    check("gouvernance disponible sur Orion", pg.locator("[data-wf-default]").count() > 0
          and pg.locator("[data-bl-create]").count() > 0)
    pg.screenshot(path=f"{SHOTS}/11-orion-schema.png", full_page=True)
    check("aucune erreur JS", not errs, errs[:2])
    b.close()

print(f"\n{ok}/{tot} contrôles conformes (projet Orion)")
sys.exit(0 if ok == tot else 1)
