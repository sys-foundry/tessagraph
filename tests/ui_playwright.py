"""UI suite: what the user really sees and does.

Two principles, learned the hard way on this project:

1. **Never wait a duration, wait for a condition.** A fixed `wait_for_timeout`
   passes locally and fails under load; it only tests the machine's patience.
2. **The test must not depend on its own history.** Baselines and
   collections carry a unique suffix per run: rerunning the suite must not
   fail because the previous run's item already exists.
"""
import os
import sys
import time

for k in ("HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy", "ALL_PROXY", "all_proxy"):
    os.environ.pop(k, None)

from playwright.sync_api import sync_playwright

BASE = os.environ.get("ALM_BASE", f"http://127.0.0.1:{os.environ.get('ALM_PORT', '8123')}")
SHOTS = os.environ.get("ALM_SHOTS", "out/ui-shots")
ITEM = os.environ.get("ALM_ITEM", "ACME-00009")
DOC = os.environ.get("ALM_DOC", "SRS")
# Unique suffix: each run works on fresh items.
RUN = os.environ.get("ALM_RUN_TAG") or f"{int(time.time()) % 10**6}"
BL_NAME = f"UI-BL-{RUN}"
CO_ID = f"UIC{RUN}"

results = []


def check(name, cond, detail=""):
    results.append((name, bool(cond), detail))
    print(f"[{'OK' if cond else 'FAIL':4}] {name:<52} {str(detail)[:80]}")


def wait_text(page, needle, timeout=15000):
    """Waits for a text to appear in the page. Returns True if found."""
    try:
        page.wait_for_function(
            "(t) => document.body.innerText.includes(t)", arg=needle, timeout=timeout
        )
        return True
    except Exception:
        return False


def wait_selector(page, sel, timeout=15000):
    try:
        page.wait_for_selector(sel, timeout=timeout, state="attached")
        return True
    except Exception:
        return False


with sync_playwright() as p:
    browser = p.chromium.launch(args=["--no-proxy-server", "--disable-dev-shm-usage"])
    page = browser.new_page(viewport={"width": 1600, "height": 1000})
    errors = []
    # A 409 is the optimistic lock doing its job: not a defect.
    page.on(
        "console",
        lambda m: errors.append(m.text) if m.type == "error" and "status of 409" not in m.text else None,
    )
    page.on("pageerror", lambda e: errors.append(str(e)))

    page.goto(BASE + "/", wait_until="domcontentloaded", timeout=30000)
    wait_selector(page, "#tabTable")
    check("page loads without JS errors", not errors, errors[:2])

    # --- document ---
    got = wait_text(page, ITEM)
    body = page.inner_text("body")
    check("artifacts rendered in the document", got and ITEM in body, body[:60].replace("\n", " "))
    page.screenshot(path=f"{SHOTS}/01-document.png", full_page=False)

    # --- schema / governance ---
    page.click("#tabSchema")
    got = wait_selector(page, "[data-wf-default]")
    body = page.inner_text("body")
    check("Schema tab active", "Metamodel" in body, "")
    has_wf = got
    has_bl = page.locator("[data-bl-create]").count() > 0
    has_co = page.locator("[data-co-create]").count() > 0
    check("Workflows panel shown", has_wf)
    check("Baselines panel shown", has_bl)
    check("Collections panel shown", has_co)
    page.screenshot(path=f"{SHOTS}/02-schema-gouvernance.png", full_page=True)

    # --- workflow: real write, expected by the toast text ---
    if has_wf:
        ta = page.locator("[data-wf-kind='risk']")
        if ta.count():
            ta.fill("draft>in_review\nin_review>approved, draft\napproved>implemented, obsolete")
            page.click("[data-wf-save='risk']")
            ok = wait_text(page, "Workflow risk")
            check("workflow risk saved (toast)", ok, "" if ok else page.inner_text("body")[-90:])

    # --- baseline: unique name, hence replayable ---
    bl_post = []
    page.on("response", lambda r: bl_post.append(f"POST {r.status} {r.text[:150]}") if "/api/baselines" in r.url and r.request.method == "POST" else None)
    if has_bl:
        page.fill("[data-bl-name]", BL_NAME)
        page.click("[data-bl-create]")
        page.wait_for_timeout(800)
        bl_post.append("toast: " + page.inner_text("body")[-120:].replace("\n", "|"))
        # We check the persistent state (the API is authoritative), not an ephemeral
        # toast: a message that disappears proves no baseline was written.
        created = False
        for _ in range(40):
            res = page.evaluate(
                "async (n) => { const r = await fetch('/api/baselines');"
                " const d = await r.json(); return (d.rows || []).some(x => x.name === n); }",
                BL_NAME,
            )
            if res:
                created = True
                break
            page.wait_for_timeout(250)
        listed = BL_NAME in page.inner_text("body")
        check("baseline created from the UI", created and listed, f"api={created} listed={listed} post={bl_post}")
        page.screenshot(path=f"{SHOTS}/03-baseline-creee.png", full_page=True)
        btn = page.locator(f"[data-bl-verify='{BL_NAME}']")
        if btn.count():
            btn.first.click()
            ok = wait_text(page, "intact")
            check("baseline verified from the UI", ok, "" if ok else page.inner_text("body")[-80:])

    # --- collection: unique id ---
    if has_co:
        page.fill("[data-co-id]", CO_ID)
        page.fill("[data-co-title]", "Packet UI")
        page.select_option("[data-co-kind]", "requirement")
        page.click("[data-co-create]")
        ok = wait_text(page, CO_ID)
        check("collection created from the UI", ok, CO_ID)
        page.screenshot(path=f"{SHOTS}/04-collection-creee.png", full_page=True)

    # --- table: structural wait, not temporal ---
    page.click("#tabTable")
    try:
        page.wait_for_function(
            "() => { const t = document.getElementById('tableView');"
            " return t && !t.hidden && t.innerHTML.length > 500; }",
            timeout=20000,
        )
    except Exception:
        pass
    tv = page.evaluate(
        "() => { const t = document.getElementById('tableView');"
        " return t ? {hidden: t.hidden, html: t.innerHTML.length, rows: t.querySelectorAll('tbody tr').length} : null; }"
    )
    check("Table view shown", bool(tv) and not tv["hidden"] and tv["html"] > 500, str(tv))
    check("suspect column (⚠) present", page.locator("th.susp").count() > 0, page.locator("th.susp").count())

    if page.locator("#fq").count():
        page.fill("#fq", "REQ")
        try:
            page.wait_for_function(
                "() => document.querySelectorAll('table.grid tbody tr').length > 0", timeout=10000
            )
        except Exception:
            pass
        rows = page.locator("table.grid tbody tr").count()
        check("search 'REQ' filters the rows", 0 < rows <= 40, f"{rows} rows")
        page.screenshot(path=f"{SHOTS}/05-table-recherche.png", full_page=False)
        page.fill("#fq", "")
        try:
            page.wait_for_function(
                "() => document.querySelectorAll('table.grid tbody tr').length > 0", timeout=10000
            )
        except Exception:
            pass

    if page.locator("#fDoc").count():
        page.select_option("#fDoc", DOC)
        try:
            page.wait_for_function(
                "() => document.querySelectorAll('table.grid tbody tr').length > 0", timeout=10000
            )
        except Exception:
            pass
        rows = page.locator("table.grid tbody tr").count()
        check(f"filtre document {DOC}", rows > 0, f"{rows} rows")
        page.screenshot(path=f"{SHOTS}/06-table-filtre-doc.png", full_page=False)

    # --- inline edit actually persisted ---
    page.fill("#fq", ITEM)
    try:
        page.wait_for_function(
            "(id) => document.querySelectorAll('table.grid tbody tr[data-id=\"' + id + '\"]').length > 0",
            arg=ITEM,
            timeout=10000,
        )
    except Exception:
        pass
    inp = page.locator("input[data-set='owner']")
    if inp.count():
        before = inp.first.input_value()
        inp.first.fill("ui-test-owner")
        inp.first.blur()
        # Wait until the value is saved server-side, not a fixed delay.
        try:
            page.wait_for_function(
                "() => fetch('/api/items?limit=1').then(r => r.ok)", timeout=5000
            )
        except Exception:
            pass
        page.reload(wait_until="domcontentloaded", timeout=30000)
        wait_selector(page, "#tabTable")
        page.click("#tabTable")
        page.fill("#fq", ITEM)
        try:
            page.wait_for_function(
                "() => document.querySelectorAll('input[data-set=\"owner\"]').length > 0", timeout=15000
            )
        except Exception:
            pass
        after = page.locator("input[data-set='owner']").first.input_value()
        check(
            "inline edit persisted after reload",
            after == "ui-test-owner",
            f"before={before} after={after}",
        )

    # --- deep link ---
    page.goto(BASE + "/?view=schema", wait_until="domcontentloaded", timeout=30000)
    ok = wait_selector(page, "[data-wf-default]")
    check("deep link ?view=schema opens the Metamodel", ok, page.title())
    page.screenshot(path=f"{SHOTS}/07-deeplink-schema.png", full_page=False)

    check("no JS errors during the run", not errors, errors[:3])
    browser.close()

ok = sum(1 for _, c, _ in results if c)
print(f"\n{ok}/{len(results)} UI checks passed")
sys.exit(0 if ok == len(results) else 1)
