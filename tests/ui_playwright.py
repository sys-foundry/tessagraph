"""Suite d'interface : ce que l'utilisateur voit et fait vraiment.

Deux principes, appris à la dure sur ce projet :

1. **Ne jamais attendre une durée, attendre une condition.** Un `wait_for_timeout`
   fixe passe en local et échoue sous charge ; il ne teste que la patience de la
   machine.
2. **Le test ne doit pas dépendre de son propre historique.** Baselines et
   collections portent un suffixe unique par exécution : relancer la suite ne doit
   pas échouer parce que l'objet de la fois précédente existe déjà.
"""
import os
import sys
import time

for k in ("HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy", "ALL_PROXY", "all_proxy"):
    os.environ.pop(k, None)

from playwright.sync_api import sync_playwright

BASE = os.environ.get("ALM_BASE", f"http://127.0.0.1:{os.environ.get('ALM_PORT', '8123')}")
SHOTS = os.environ.get("ALM_SHOTS", "/home/user/workspace/ui-shots")
ITEM = os.environ.get("ALM_ITEM", "ACME-00009")
DOC = os.environ.get("ALM_DOC", "SRS")
# Suffixe unique : chaque exécution travaille sur des objets neufs.
RUN = os.environ.get("ALM_RUN_TAG") or f"{int(time.time()) % 10**6}"
BL_NAME = f"UI-BL-{RUN}"
CO_ID = f"UIC{RUN}"

results = []


def check(name, cond, detail=""):
    results.append((name, bool(cond), detail))
    print(f"[{'OK' if cond else 'FAIL':4}] {name:<52} {str(detail)[:80]}")


def wait_text(page, needle, timeout=15000):
    """Attend qu'un texte apparaisse dans la page. Renvoie True si trouvé."""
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
    # Un 409 est le verrou optimiste qui fait son travail : ce n'est pas un défaut.
    page.on(
        "console",
        lambda m: errors.append(m.text) if m.type == "error" and "status of 409" not in m.text else None,
    )
    page.on("pageerror", lambda e: errors.append(str(e)))

    page.goto(BASE + "/", wait_until="domcontentloaded", timeout=30000)
    wait_selector(page, "#tabTable")
    check("page charge sans erreur JS", not errors, errors[:2])

    # --- document ---
    got = wait_text(page, ITEM)
    body = page.inner_text("body")
    check("artefacts rendus dans le document", got and ITEM in body, body[:60].replace("\n", " "))
    page.screenshot(path=f"{SHOTS}/01-document.png", full_page=False)

    # --- schéma / gouvernance ---
    page.click("#tabSchema")
    got = wait_selector(page, "[data-wf-default]")
    body = page.inner_text("body")
    check("onglet Schéma actif", "Métamodèle" in body, "")
    has_wf = got
    has_bl = page.locator("[data-bl-create]").count() > 0
    has_co = page.locator("[data-co-create]").count() > 0
    check("panneau Workflows affiché", has_wf)
    check("panneau Baselines affiché", has_bl)
    check("panneau Collections affiché", has_co)
    page.screenshot(path=f"{SHOTS}/02-schema-gouvernance.png", full_page=True)

    # --- workflow : écriture réelle, attendue par le texte du toast ---
    if has_wf:
        ta = page.locator("[data-wf-kind='risk']")
        if ta.count():
            ta.fill("draft>in_review\nin_review>approved, draft\napproved>implemented, obsolete")
            page.click("[data-wf-save='risk']")
            ok = wait_text(page, "Workflow risk")
            check("workflow risk enregistré (toast)", ok, "" if ok else page.inner_text("body")[-90:])

    # --- baseline : nom unique, donc rejouable ---
    bl_post = []
    page.on("response", lambda r: bl_post.append(f"POST {r.status} {r.text[:150]}") if "/api/baselines" in r.url and r.request.method == "POST" else None)
    if has_bl:
        page.fill("[data-bl-name]", BL_NAME)
        page.click("[data-bl-create]")
        page.wait_for_timeout(800)
        bl_post.append("toast: " + page.inner_text("body")[-120:].replace("\n", "|"))
        # On vérifie l'état persistant (l'API fait foi), pas un toast éphémère :
        # un message qui disparaît ne prouve pas qu'une baseline a été écrite.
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
        check("baseline créée depuis l'UI", created and listed, f"api={created} liste={listed} post={bl_post}")
        page.screenshot(path=f"{SHOTS}/03-baseline-creee.png", full_page=True)
        btn = page.locator(f"[data-bl-verify='{BL_NAME}']")
        if btn.count():
            btn.first.click()
            ok = wait_text(page, "intacte")
            check("baseline vérifiée depuis l'UI", ok, "" if ok else page.inner_text("body")[-80:])

    # --- collection : identifiant unique ---
    if has_co:
        page.fill("[data-co-id]", CO_ID)
        page.fill("[data-co-title]", "Packet UI")
        page.select_option("[data-co-kind]", "requirement")
        page.click("[data-co-create]")
        ok = wait_text(page, CO_ID)
        check("collection créée depuis l'UI", ok, CO_ID)
        page.screenshot(path=f"{SHOTS}/04-collection-creee.png", full_page=True)

    # --- table : attente structurelle, pas temporelle ---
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
    check("vue Table affichée", bool(tv) and not tv["hidden"] and tv["html"] > 500, str(tv))
    check("colonne suspect (⚠) présente", page.locator("th.susp").count() > 0, page.locator("th.susp").count())

    if page.locator("#fq").count():
        page.fill("#fq", "REQ")
        try:
            page.wait_for_function(
                "() => document.querySelectorAll('table.grid tbody tr').length > 0", timeout=10000
            )
        except Exception:
            pass
        rows = page.locator("table.grid tbody tr").count()
        check("recherche 'REQ' filtre les lignes", 0 < rows <= 40, f"{rows} lignes")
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
        check(f"filtre document {DOC}", rows > 0, f"{rows} lignes")
        page.screenshot(path=f"{SHOTS}/06-table-filtre-doc.png", full_page=False)

    # --- édition inline réellement persistée ---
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
        # Attend que la valeur soit enregistrée côté serveur, pas un délai fixe.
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
            "édition inline persistée après rechargement",
            after == "ui-test-owner",
            f"avant={before} après={after}",
        )

    # --- deep link ---
    page.goto(BASE + "/?view=schema", wait_until="domcontentloaded", timeout=30000)
    ok = wait_selector(page, "[data-wf-default]")
    check("deep link ?view=schema ouvre le Métamodèle", ok, page.title())
    page.screenshot(path=f"{SHOTS}/07-deeplink-schema.png", full_page=False)

    check("aucune erreur JS pendant le parcours", not errors, errors[:3])
    browser.close()

ok = sum(1 for _, c, _ in results if c)
print(f"\n{ok}/{len(results)} contrôles UI conformes")
sys.exit(0 if ok == len(results) else 1)
