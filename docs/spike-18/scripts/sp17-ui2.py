# SPIKE-17 sonde v2 : au gel, capturer console JS, erreurs de page, screenshot, HTML du panneau.
import sys, time, json, os
for k in ("HTTP_PROXY","HTTPS_PROXY","http_proxy","https_proxy","ALL_PROXY","all_proxy"):
    os.environ.pop(k, None)
from playwright.sync_api import sync_playwright

port = int(sys.argv[1]); idx = sys.argv[2] if len(sys.argv) > 2 else "x"
t0 = time.time()
res = {"gov_ms": None, "auto": None, "console": [], "pageerrors": [], "reqs": [], "gov_html": None, "err": None}
COND = "() => { const g = document.getElementById('govPanel'); return g && g.childElementCount > 2; }"
try:
    with sync_playwright() as p:
        b = p.chromium.launch()
        page = b.new_page()
        page.on("console", lambda m: res["console"].append(m.type + ":" + m.text[:100]) if len(res["console"]) < 15 else None)
        page.on("pageerror", lambda e: res["pageerrors"].append(str(e)[:150]))
        page.goto(f"http://127.0.0.1:{port}/", timeout=30000)
        try:
            page.wait_for_function(COND, timeout=3000)
            res["auto"] = True
        except Exception:
            res["auto"] = False
            for sel in ("text=Schéma", "text=Gouvernance"):
                try:
                    page.click(sel, timeout=1500)
                    break
                except Exception:
                    continue
        try:
            page.wait_for_function(COND, timeout=25000)
            res["gov_ms"] = int((time.time() - t0) * 1000)
        except Exception:
            res["gov_ms"] = int((time.time() - t0) * 1000)
            res["err"] = "TIMEOUT panel vide"
            try:
                page.screenshot(path=f"/tmp/opencode/sp17-fail-{idx}.png")
                res["gov_html"] = page.evaluate("()=>{const g=document.getElementById('govPanel');return g?g.innerHTML.slice(0,300):'PAS DE PANEL'}")
            except Exception:
                pass
        res["reqs"] = [{"u": r["name"].split(str(port))[-1], "start": round(r["startTime"])} for r in page.evaluate("()=>performance.getEntriesByType('resource')") if "/api/" in r["name"]][:15]
        b.close()
except Exception as e:
    res["err"] = (res["err"] or "") + repr(e)[:120]
print(json.dumps(res))
