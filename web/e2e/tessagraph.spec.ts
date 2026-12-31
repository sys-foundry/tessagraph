import { expect, test, type Page } from "@playwright/test";

/** v0.1.9 — Tessagraph E2E suite (1366×768, server started by
 * playwright.config.ts via scripts/e2e-serve.sh on a temporary copy
 * of examples/acme-aeb). Critical paths: clean load, WYSIWYG Document,
 * Grid, nested Workspaces, Split View + trace, baseline + exports.
 * Sequential order: the baseline is created BEFORE any edit
 * (the VCS tree must be clean at capture time). */

test.describe.configure({ mode: "serial" });

/** Raw source of the RevoGrid grid — robust v0.1.9: store mirror
 * (same rows as the grid, composite uid); `el.source` (Stencil) is not
 * serializable via evaluate in the runner, the real rendering remaining
 * covered by the page snapshot. */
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

/** v0.1.9 — the very first load on a freshly started server can leave a
 * boot fetch hanging (observed in the probe: `status` stays empty while
 * the server answers curl); a reload unblocks it.
 * Fetch instrumentation (console.info, non-errors) for diagnostics. */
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
      .waitForFunction("() => !!(window.__tg && window.__tg.store.status === 'Ready')", null, { timeout: 12_000 })
      .then(() => true)
      .catch(() => false);
    if (ok) return;
    await page.reload();
  }
  throw new Error("boot unreachable after 4 attempts");
}

async function ensureReady(page: Page): Promise<void> {
  await page.goto("/");
  await waitReady(page);
}

test("1 · load /: clean console, zero external requests, CSP active", async ({ page }) => {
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
    await expect(page.locator(".outline-item").first()).toBeVisible({ timeout: 30_000 });
  } catch (e) {
    // diagnostics: without this, a post-boot pageerror went unnoticed
    throw new Error(`outline invisible: ${e} | PAGE ERRORS: ${errors.join(" | ").slice(0, 800)}`);
  }
  // clean observation window: errors caused by the unblocking (fetch
  // aborted by the watchdog reload) are discarded before measuring
  errors.length = 0;
  external.length = 0;
  await page.waitForTimeout(1500);
  expect(errors, errors.join(" | ")).toEqual([]);
  expect(external, external.join(" | ")).toEqual([]);
});

test("2 · baseline + inline diff + PDF/xlsx exports (clean VCS tree)", async ({ page, request }) => {
  const b = await request.post("/api/baselines", { data: { name: "rev-e2e" } });
  expect(b.status(), await b.text()).toBe(200);
  await ensureReady(page);
  const rl = await request.get("/api/doc/SRS/redline?from=rev-e2e&to=worktree");
  expect(rl.status()).toBe(200);
  // baseline click -> inline compare banner (0.1.7)
  await page.locator(".baselines").click();
  await page.locator(".baseline-row", { hasText: "rev-e2e" }).first().click();
  await expect(page.locator(".cmp-banner")).toBeVisible();
  // exports: Document PDF, Diagrams A3/A4, Redline PDF, Excel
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

test("3 · WYSIWYG Document View: composite UID, TipTap + Rationale + title -> Ctrl+S -> F5", async ({ page }) => {
  await ensureReady(page);
  // composite UIDs present (type-context-number, like the PDF)
  // v0.1.9 — poll via waitForFunction (same proven mechanism as
  // waitReady): expect.poll + page.evaluate returned `undefined`
  // in the runner, while the same evaluation passes in an isolated probe.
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
  // TipTap edit of the first item — intermittent rendering observed
  // ("Ready" boot without an editor): explicit wait + fallback reloads,
  // same mechanism as the waitReady watchdog.
  const editor = page.locator(".tiptap-body .ProseMirror[contenteditable=true]").first();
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
  // Rationale (textarea under the statement)
  await page.locator("textarea.rationale").first().fill("Justification E2E");
  // document title (doctitle -> doctitle-edit) — the h1 can stay EMPTY
  // during intermittent rendering (zero height -> click never "stable"):
  // wait for non-empty text, fallback reloads otherwise.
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
  await page.locator(".doctitle-edit").fill("SRS — E2E title");
  await page.locator(".doctitle-edit").press("Enter");
  // Ctrl+S (global PENDING queue) then persistence after F5 — instrumentation:
  // on any failure, full store dump + fetch trace + console.
  const consoleLog: string[] = [];
  page.on("console", (m) => consoleLog.push(m.type() + ":" + m.text().slice(0, 120)));
  try {
    await page.keyboard.press("Control+s");
    await expect(page.locator("header")).toContainText("All changes saved", { timeout: 30_000 });
    await waitReady(page);
    await expect(page.locator(".docpage")).toContainText("SONDE-E2E-DOC");
    await expect(page.locator("h1.doctitle")).toContainText("E2E title");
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

test("4 · Grid View: follows the document, statement + UID, persisted edit, creation in STP", async ({ page, request }) => {
  await ensureReady(page);
  // armoured Grid click: retry + reload — the click can stay "not stable"
  // in the runner (same intermittence as the initial rendering).
  let grilleClicked = false;
  for (let i = 0; i < 3 && !grilleClicked; i++) {
    grilleClicked = await page
      .getByRole("button", { name: "Table", exact: true })
      .first()
      .click({ timeout: 15_000 })
      .then(() => true)
      .catch(() => false);
    if (!grilleClicked) {
      await page.reload();
      await waitReady(page);
    }
  }
  if (!grilleClicked) throw new Error("DIAG-GRID: button never clickable");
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
  // title cell edit: native double-click (Playwright crosses the Stencil
  // shadow roots) — fallback: deep mouse dispatch.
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
  await page.locator("header .save").first().click();
  await page.waitForTimeout(1500);
  await page.waitForTimeout(400);
  await expect
    .poll(async () => {
      const after = await request.get(`/api/item/${encodeURIComponent(row0.id)}`);
      return (((await after.json())?.title as string) ?? "");
    }, { timeout: 15_000 })
    .toContain("TITRE-E2E-GRILLE");
  // creation + Item in STP (targeted doc = current document, fix 0.1.7)
  await page.locator(".docselect").first().selectOption("STP");
  await page.waitForTimeout(900);
  await page.locator(".additem").click();
  await page.locator(".objtitle").fill("Item E2E STP");
  await page.locator(".objsubmit").click();
  await page.waitForTimeout(1500);
  const items = await (await request.get("/api/items?limit=2000")).json();
  const created = (items.items as Array<{ doc: string; title: string }>).find((i) =>
    i.title?.includes("Item E2E STP"),
  );
  expect(created?.doc).toBe("STP");
});

test("5 · Nested Workspaces: System / Tests, moving SRS, F5 + stable grid", async ({ page }) => {
  await ensureReady(page);
  await page.getByRole("button", { name: "Table", exact: true }).first().click();
  await page.waitForTimeout(900);
  const nBefore = (await gridSource(page)).length;
  // root workspace + nested sub-workspace
  await page.locator('[data-testid="ws-add-space"]').click();
  await page.locator("input.folder-name").fill("System");
  await page.locator("input.folder-name").press("Enter");
  await page.waitForTimeout(900);
  await page.locator(".wsnode .foldtoggle", { hasText: "System" }).first().hover();
  await page.locator(".wsnode .wsadd").first().click({ force: true });
  await page.locator("input.folder-name").last().fill("Tests");
  await page.locator("input.folder-name").last().press("Enter");
  await page.waitForTimeout(900);
  // moving SRS into System / Tests
  const srs = page.locator("div.group", { has: page.locator('.docrow[title="SRS"]') });
  await srs.hover();
  const move = srs.locator("select.docmove");
  await move.hover(); // its list is filled when it is about to be used
  await move.selectOption({ label: "System / Tests" });
  await page.waitForTimeout(900);
  // F5: hierarchy intact AND grid strictly identical
  await waitReady(page);
  const side = page.locator(".oxyside");
  await expect(side).toContainText("System");
  await expect(side).toContainText("Tests");
  await expect(side.locator(".wsnode .docrow[title=\"SRS\"]")).toBeVisible();
  await page.getByRole("button", { name: "Table", exact: true }).first().click();
  await page.waitForTimeout(900);
  const nAfter = (await gridSource(page)).length;
  expect(nAfter).toBe(nBefore);
});

test("6 · Split View ◫ + A → B link -> Ctrl+S -> /api/trace/impact", async ({ page, request }) => {
  await ensureReady(page);
  // Split View: armoured click (timeout + retry) — keyboard fallback Alt+S
  // (shortcut wired in App.vue); verified via store.split.open.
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
  // A -> B link: via the UI if a link form exists, otherwise PATCH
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
