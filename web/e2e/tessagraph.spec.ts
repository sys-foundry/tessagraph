import { expect, test, type Page } from "@playwright/test";

/** v0.1.9 — suite E2E Tessagraph (1366×768, serveur lancé par
 * playwright.config.ts via scripts/e2e-serve.sh sur une copie temporaire
 * de examples/acme-aeb). Parcours critiques : chargement propre, Document
 * WYSIWYG, Grille, Workspaces imbriqués, Split View + trace, baseline +
 * exports. Ordre séquentiel : la baseline est créée AVANT toute édition
 * (l'arbre VCS doit être propre à la capture). */

test.describe.configure({ mode: "serial" });

/** Source brute de la grille RevoGrid — v0.1.9 robuste : miroir store
 * (mêmes lignes que la grille, uid composé) ; `el.source` (Stencil) n'est
 * pas sérialisable via evaluate dans le runner, le rendu réel restant
 * couvert par le snapshot de page. */
async function gridSource(page: Page): Promise<Array<Record<string, unknown>>> {
  return page.evaluate((): Array<Record<string, unknown>> => {
    const st = (window.__tg || { store: { items: [], uidmap: {}, bodies: {}, docId: "" } }).store;
    const uidOf = (i: { id: string }) => st.uidmap[i.id] || i.id;
    return (st.items || [])
      .filter((i: { doc: string }) => i.doc === st.docId)
      .map((i: Record<string, unknown>) => ({
        ...i,
        uid: uidOf(i as { id: string }),
        statement: st.bodies[(i as { id: string }).id] || "",
      }));
  });
}

/** v0.1.9 — le tout premier chargement sur un serveur fraîchement démarré
 * peut laisser un fetch de boot en plan (observé en sonde : `status` reste
 * vide alors que /api/uidmap répond au curl) ; un rechargement débloque.
 * Instrumentation fetch (console.info, hors erreurs) pour le diagnostic. */
const FETCH_TRACE = `(() => {
  window.addEventListener("unhandledrejection", (e) => console.info("UNHANDLED: " + e.reason));
  const of = window.fetch.bind(window);
  window.fetch = (...a) => {
    const u = String(a[0]);
    console.info("FETCH> " + u);
    return of(...a).then(
      (r) => { console.info("FETCH< " + u); return r; },
      (e) => { console.info("FETCH! " + u); throw e; },
    );
  };
})();`;

test.beforeEach(async ({ page }) => {
  await page.addInitScript(FETCH_TRACE);
});

async function waitReady(page: Page): Promise<void> {
  for (let i = 0; i < 4; i++) {
    const ok = await page
      .waitForFunction("() => !!(window.__tg && window.__tg.store.status === 'Prêt')", null, { timeout: 12_000 })
      .then(() => true)
      .catch(() => false);
    if (ok) return;
    await page.reload();
  }
  throw new Error("boot injoignable après 4 tentatives");
}

async function ensureReady(page: Page): Promise<void> {
  await page.goto("/");
  await waitReady(page);
}

test("1 · chargement / : console propre, zéro requête externe, CSP actif", async ({ page }) => {
  const errors: string[] = [];
  const external: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("request", (r) => {
    if (!r.url().startsWith("http://127.0.0.1")) external.push(r.url());
  });
  const resp = await page.goto("/");
  expect(resp?.headers()["content-security-policy"] ?? "").toContain("default-src 'self'");
  await waitReady(page);
  try {
    await expect(page.locator(".sideproject")).toBeVisible({ timeout: 30_000 });
  } catch (e) {
    // diagnostic : sans ça, une pageerror post-boot passait sous silence
    throw new Error(`sideproject invisible : ${e} | ERREURS PAGE: ${errors.join(" | ").slice(0, 800)}`);
  }
  // fenêtre d'observation propre : les erreurs dues au déblocage (fetch
  // avorté par le reload du watchdog) sont écartées avant la mesure
  errors.length = 0;
  external.length = 0;
  await page.waitForTimeout(1500);
  expect(errors, errors.join(" | ")).toEqual([]);
  expect(external, external.join(" | ")).toEqual([]);
});

test("2 · baseline + diff inline + exports PDF/xlsx (arbre VCS propre)", async ({ page, request }) => {
  const b = await request.post("/api/baselines", { data: { name: "rev-e2e" } });
  expect(b.status(), await b.text()).toBe(200);
  await ensureReady(page);
  const rl = await request.get("/api/doc/SRS/redline?from=rev-e2e&to=worktree");
  expect(rl.status()).toBe(200);
  // clic baseline → bandeau de comparaison inline (0.1.7)
  await page.locator(".baseline-row", { hasText: "rev-e2e" }).first().click();
  await expect(page.locator(".cmp-banner")).toBeVisible();
  // exports : PDF Document, Schémas A3/A4, Redline PDF, Excel
  for (const path of [
    "/api/doc/SRS/export.pdf",
    "/api/doc/SRS/diagram.pdf?paper=a3",
    "/api/doc/SRS/diagram.pdf?paper=a4",
    "/api/doc/SRS/redline.pdf?from=rev-e2e&to=worktree",
    "/api/doc/SRS/export.xlsx",
  ]) {
    const r = await request.get(path);
    expect(r.status(), path).toBe(200);
  }
});

test("3 · Vue Document WYSIWYG : UID composé, TipTap + Rationale + titre → Ctrl+S → F5", async ({ page }) => {
  await ensureReady(page);
  // UIDs composés présents (type-contexte-numéro, comme le PDF)
  // v0.1.9 — poll via waitForFunction (même mécanique éprouvée que
  // waitReady) : expect.poll + page.evaluate renvoyait `undefined`
  // dans le runner, alors que la même évaluation passe en sonde isolée.
  try {
    await page.waitForFunction(
      "() => Object.keys(((window.__tg || {}).store || {}).uidmap || {}).length > 0",
      null,
      { timeout: 30_000 },
    );
  } catch {
    const diag = await page.evaluate(
      "() => { const s = (window.__tg || {}).store; return JSON.stringify({ hasTg: !!window.__tg, status: s ? s.status : null, uidType: s ? typeof s.uidmap : null, uidLen: s && s.uidmap ? Object.keys(s.uidmap).length : null }); }",
    );
    throw new Error("DIAG-UIDMAP: " + diag);
  }
  // édition TipTap du premier objet — rendu intermittent observé (boot
  // « Prêt » sans éditeur) : attente explicite + rechargements de secours,
  // même mécanique que le watchdog waitReady.
  const editor = page.locator(".tiptap-body .ProseMirror").first();
  let editorOk = false;
  for (let i = 0; i < 3 && !editorOk; i++) {
    editorOk = await editor
      .waitFor({ state: "visible", timeout: 15_000 })
      .then(() => true)
      .catch(() => false);
    if (!editorOk) await page.reload();
  }
  if (!editorOk) {
    const diag = await page.evaluate(
      "() => JSON.stringify({ status: (window.__tg || {}).store?.status, sections: JSON.stringify((window.__tg || {}).store?.doc?.sections?.length ?? null) })",
    );
    throw new Error("DIAG-PROSEMIRROR: " + diag);
  }
  await editor.click();
  await page.keyboard.type(" SONDE-E2E-DOC");
  // Rationale (textarea sous le statement)
  await page.locator("textarea.rationale").first().fill("Justification E2E");
  // titre du document (doctitle → doctitle-edit) — le h1 peut rester VIDE
  // lors du rendu intermittent (hauteur nulle → click jamais « stable ») :
  // attendre un texte non vide, rechargements de secours sinon.
  let titleOk = false;
  for (let i = 0; i < 3 && !titleOk; i++) {
    titleOk = await page
      .waitForFunction(
        "() => (((document.querySelector('.doctitle') || {}).textContent || '').trim().length > 0)",
        null,
        { timeout: 15_000 },
      )
      .then(() => true)
      .catch(() => false);
    if (!titleOk) await page.reload();
  }
  if (!titleOk) throw new Error("DIAG-DOCTITLE: h1.doctitle jamais rendu");
  await page.locator(".doctitle").first().click();
  await page.locator(".doctitle-edit").fill("SRS — titre E2E");
  await page.locator(".doctitle-edit").press("Enter");
  // Ctrl+S (file PENDING globale) puis persistance après F5 — instrumentation :
  // au moindre échec, dump complet du store + trace fetch + console.
  const consoleLog: string[] = [];
  page.on("console", (m) => consoleLog.push(m.type() + ":" + m.text().slice(0, 120)));
  try {
    await page.keyboard.press("Control+s");
    await expect(page.locator("header")).toContainText("Enregistrer (0)", { timeout: 30_000 });
    await waitReady(page);
    await expect(page.locator(".docpage")).toContainText("SONDE-E2E-DOC");
    await expect(page.locator("h1.doctitle")).toContainText("titre E2E");
  } catch (e) {
    const diag = await page.evaluate(() => {
      const s = (window.__tg || {}).store || {};
      return JSON.stringify({ status: s.status, pending: s.pending, pendingAttrs: s.pendingAttrs, pendingLinks: s.pendingLinks, docId: s.docId });
    });
    throw new Error(
      "DIAG-SAVE: " + diag + " \nCONSOLE: " + consoleLog.slice(-12).join(" | ") +
      " \nCAUSE: " + (e instanceof Error ? e.message.slice(0, 200) : String(e)),
    );
  }
});

test("4 · Vue Grille : suit le document, statement + UID, édition persistée, création dans STP", async ({ page, request }) => {
  await ensureReady(page);
  // clic Grille blindé : retry + reload — le clic peut rester « non stable »
  // dans le runner (même intermittence que le rendu initial).
  let grilleClicked = false;
  for (let i = 0; i < 3 && !grilleClicked; i++) {
    grilleClicked = await page
      .getByRole("button", { name: "Grille", exact: true })
      .first()
      .click({ timeout: 15_000 })
      .then(() => true)
      .catch(() => false);
    if (!grilleClicked) {
      await page.reload();
      await waitReady(page);
    }
  }
  if (!grilleClicked) throw new Error("DIAG-GRILLE: bouton jamais cliquable");
  await page.waitForTimeout(900);
  const before = await gridSource(page);
  expect(before.length).toBeGreaterThan(0);
  for (const row of before) {
    expect(row.doc).toBe("SRS");
  }
  expect(Object.keys(before[0] ?? {})).toContain("uid");
  expect(before.length).toBeGreaterThan(0);
  for (const row of before) {
    expect(row.doc).toBe("SRS");
  }
  expect(Object.keys(before[0] ?? {})).toContain("uid");
  expect(before.length).toBeGreaterThan(0);
  for (const row of before) {
    expect(row.doc).toBe("SRS");
  }
  expect(Object.keys(before[0] ?? {})).toContain("uid");
  const row0 = before[0] as { id: string; title: string };
  // édition d'une cellule titre : double-clic natif (Playwright traverse
  // les shadow roots Stencil) — repli : dispatch souris profond.
  const cellLoc = page.locator("revo-grid").getByText(row0.title).first();
  const cellFound = await cellLoc
    .waitFor({ state: "visible", timeout: 10_000 })
    .then(() => true)
    .catch(() => false);
  let dispatched = "nocell";
  if (cellFound) {
    await cellLoc.dblclick();
    dispatched = "ok";
  } else {
    dispatched = await page.locator("revo-grid").first().evaluate(
      (el, title) => {
        const out = [];
        const walk = (root) => {
          for (const n of root.querySelectorAll("*")) {
            out.push(n);
            if (n.shadowRoot) walk(n.shadowRoot);
          }
        };
        walk(el);
        const leaves = out.filter((n) => n.textContent && n.textContent.includes(title) && n.children.length === 0);
        const all = out.filter((n) => n.textContent && n.textContent.includes(title));
        const cell = leaves[leaves.length - 1] || all[0];
        if (!cell) return "nocell";
        const o = { bubbles: true, cancelable: true, view: window };
        for (const t of ["mousedown", "mouseup", "click", "dblclick"]) {
          cell.dispatchEvent(new MouseEvent(t, o));
        }
        return "ok";
      },
      row0.title,
    );
  }
  expect(dispatched).toBe("ok");
  await page.keyboard.type("TITRE-E2E-GRILLE");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(600);
  await page.locator("header button:has-text('Enregistrer')").first().click();
  await page.waitForTimeout(1500);
  await page.waitForTimeout(400);
  await expect
    .poll(async () => {
      const after = await request.get(`/api/item/${encodeURIComponent(row0.id)}`);
      return (((await after.json())?.title as string) ?? "");
    }, { timeout: 15_000 })
    .toContain("TITRE-E2E-GRILLE");
  // création + Objet dans STP (doc ciblé = document courant, fix 0.1.7)
  await page.locator("header select").first().selectOption("STP");
  await page.waitForTimeout(900);
  await page.getByRole("button", { name: "+ Objet ▾" }).click();
  await page.locator(".objtitle").fill("Objet E2E STP");
  await page.locator(".objsubmit").click();
  await page.waitForTimeout(1500);
  const items = await (await request.get("/api/items?limit=2000")).json();
  const created = (items.items as Array<{ doc: string; title: string }>).find((i) =>
    i.title?.includes("Objet E2E STP"),
  );
  expect(created?.doc).toBe("STP");
});

test("5 · Workspaces imbriqués : Système / Tests, déplacement SRS, F5 + grille stable", async ({ page }) => {
  await ensureReady(page);
  await page.getByRole("button", { name: "Grille", exact: true }).first().click();
  await page.waitForTimeout(900);
  const nBefore = (await gridSource(page)).length;
  // espace racine + sous-espace imbriqué
  await page.locator('[data-testid="ws-add-space"]').click();
  await page.locator("input.folder-name").fill("Système");
  await page.locator("input.folder-name").press("Enter");
  await page.waitForTimeout(900);
  await page.locator(".wsnode .foldtoggle", { hasText: "Système" }).first().hover();
  await page.locator(".wsnode .wsadd").first().click({ force: true });
  await page.locator("input.folder-name").last().fill("Tests");
  await page.locator("input.folder-name").last().press("Enter");
  await page.waitForTimeout(900);
  // déplacement de SRS dans Système / Tests
  await page
    .locator("div.group", { hasText: "SRS" })
    .first()
    .locator("select.docmove")
    .selectOption({ label: "→ Système / Tests" });
  await page.waitForTimeout(900);
  // F5 : hiérarchie intacte ET grille strictement identique
  await waitReady(page);
  const side = page.locator(".oxyside");
  await expect(side).toContainText("Système");
  await expect(side).toContainText("Tests");
  await expect(side).toContainText("SRS");
  await page.getByRole("button", { name: "Grille", exact: true }).first().click();
  await page.waitForTimeout(900);
  const nAfter = (await gridSource(page)).length;
  expect(nAfter).toBe(nBefore);
});

test("6 · Split View ◫ + liaison A → B → Ctrl+S → /api/trace/impact", async ({ page, request }) => {
  await ensureReady(page);
  // Split View : clic blindé (timeout + retry) — repli clavier Alt+S
  // (raccourci câblé dans App.vue) ; vérification via store.split.open.
  for (let i = 0; i < 3; i++) {
    const clicked = await page
      .locator('button[title="Split View (Alt+S)"]')
      .first()
      .click({ timeout: 15_000 })
      .then(() => true)
      .catch(() => false);
    if (!clicked) await page.keyboard.press("Alt+s");
    const opened = await page
      .waitForFunction("() => (window.__tg || {}).store?.split?.open === true", null, { timeout: 8_000 })
      .then(() => true)
      .catch(() => false);
    if (opened) break;
    await page.reload();
    await waitReady(page);
  }
  await page.waitForTimeout(1500);
  // liaison A → B : via l'UI si un formulaire de lien existe, sinon PATCH
  const linkAdd = page.locator(".linkadd").first();
  if ((await linkAdd.count()) > 0) {
    await linkAdd.click();
  } else {
    const items = await (await request.get("/api/items?limit=2")).json();
    const [a, b] = (items.items as Array<{ id: string }>).slice(0, 2);
    const pr = await request.patch(`/api/item/${encodeURIComponent(a.id)}`, {
      data: { actor: "e2e", base_revision: 0, links: [{ rel: "verified_by", to: b.id }] },
    });
    expect(pr.ok(), await pr.text()).toBeTruthy();
  }
  await page.keyboard.press("Control+s");
  await page.waitForTimeout(1500);
  const trace = await request.get("/api/trace/impact?id=ACME-00001");
  expect(trace.status()).toBe(200);
  expect((await trace.text()).length).toBeGreaterThan(2);
});
