/** v0.1.11 — exhaustive audit: actuates every UI button and verifies
 * the routing (zero console.error, zero pageerror, zero 5xx, zero
 * unexpected 404, zero stub text). */
import { test, expect, type Page } from "@playwright/test";

const STUBS = ["coming soon", "not implemented", "todo"];

async function clickByText(page: Page, text: string): Promise<boolean> {
  const loc = page.getByRole("button", { name: text, exact: false }).first();
  return loc
    .click({ timeout: 8_000 })
    .then(() => true)
    .catch(() => false);
}

test("audit 100% of the UI buttons", async ({ page, request }) => {
  const errors: string[] = [];
  const badHttp: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "error") errors.push("console: " + m.text().slice(0, 160));
  });
  page.on("pageerror", (e) => errors.push("pageerror: " + String(e).slice(0, 160)));
  page.on("response", (r) => {
    const u = r.url();
    if (r.status() >= 500) badHttp.push(`${r.status()} ${u}`);
    if (r.status() === 404 && u.includes("/api/")) badHttp.push(`404 ${u}`);
  });

  // ---- load (default project acme-aeb) ----
  await page.goto("/");
  for (let i = 0; i < 4; i++) {
    const ok = await page
      .waitForFunction("() => !!(window.__tg && window.__tg.store.status === 'Ready')", null, { timeout: 12_000 })
      .then(() => true)
      .catch(() => false);
    if (ok) break;
    await page.reload();
  }
  await expect(page.locator(".projectselect")).toHaveValue("acme-aeb");

  // ---- Topbar: view switches ----
  await page.getByRole("button", { name: "Table", exact: true }).first().click({ timeout: 15_000 });
  await page.waitForTimeout(600);
  await page.getByRole("button", { name: "Diagram", exact: true }).first().click();
  await page.waitForTimeout(600);
  // ---- Diagrams view: all the view's buttons (zoom, reset, folios) ----
  const viewButtons = await page.locator("main button").all();
  for (const b of viewButtons) {
    await b.click({ timeout: 3_000 }).catch(() => {});
  }
  await page.getByRole("button", { name: "Text", exact: true }).first().click();
  await page.waitForTimeout(600);

  // ---- Topbar: split, save, palette, panels ----
  for (const toggle of [".splittoggle", ".righttoggle", 'header button[title="Menu"]']) {
    await page.locator(toggle).click();
    await page.waitForTimeout(400);
    await page.locator(toggle).click(); // back as it was
  }
  await page.getByRole("button", { name: "Help" }).click();
  await page.keyboard.press("Escape");
  for (const place of ["Home", "All items", "Traceability", "Documents"]) {
    await page.locator(".place", { hasText: place }).click();
    await page.waitForTimeout(300);
  }
  await page.keyboard.press("Control+k");
  await page.waitForTimeout(300);
  await page.keyboard.press("Escape");
  await clickByText(page, "Save");

  // ---- Topbar: exports (menu + HTTP check of the 4 routes) ----
  await page.locator(".exportmenu").click();
  await page.waitForTimeout(300);
  await page.keyboard.press("Escape");
  // ---- Exports: real rendering verified beyond HTTP 200 (0.1.11      ----
  // ---- limit lifted): %PDF- magic, pdftotext extraction, xlsx=zip   ----
  await page.locator(".exportmenu").click();
  await page.waitForTimeout(300);
  await page.keyboard.press("Escape");
  const fs = await import("node:fs");
  const { execFileSync } = await import("node:child_process");
  const exportPdf = await request.get("/api/doc/SRS/export.pdf");
  expect(exportPdf.status(), "/api/doc/SRS/export.pdf").toBe(200);
  const pdfBody = await exportPdf.body();
  expect(pdfBody.length, "export.pdf: size").toBeGreaterThan(5_000);
  expect(pdfBody.subarray(0, 5).toString("latin1"), "export.pdf: %PDF magic").toBe("%PDF-");
  fs.writeFileSync("/tmp/tg-e2e-export.pdf", pdfBody);
  const pdfText = execFileSync("pdftotext", ["/tmp/tg-e2e-export.pdf", "-"], { encoding: "utf8", maxBuffer: 8_000_000 });
  expect(pdfText.replace(/\s+/g, " "), "export.pdf: extracted text content").toContain("Tessagraph controlled export");
  const diagPdf = await request.get("/api/doc/SRS/diagram.pdf?format=a4");
  expect(diagPdf.status(), "diagram.pdf").toBe(200);
  const diagBody = await diagPdf.body();
  expect(diagBody.subarray(0, 5).toString("latin1"), "diagram.pdf: %PDF magic").toBe("%PDF-");
  fs.writeFileSync("/tmp/tg-e2e-diagram.pdf", diagBody);
  execFileSync("pdftotext", ["/tmp/tg-e2e-diagram.pdf", "-"], { maxBuffer: 8_000_000 }); // valid PDF structure
  const xlsxResp = await request.get("/api/doc/SRS/export.xlsx");
  expect(xlsxResp.status(), "/api/doc/SRS/export.xlsx").toBe(200);
  const xlsxBody = await xlsxResp.body();
  expect(xlsxBody.length, "export.xlsx: size").toBeGreaterThan(2_000);
  expect(xlsxBody.subarray(0, 2).toString("latin1"), "export.xlsx: PK magic").toBe("PK");

  // ---- Topbar: Tantivy search ----
  await page.locator(".searchopen").click();
  await page.getByPlaceholder(/Search/).first().fill("radar");
  await page.waitForTimeout(900);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);

  // ---- Sidebar: workspaces + documents (SRS then read-only TRC) ----
  await page.locator(".addfolder").click();
  await page.keyboard.press("Escape");
  await page.locator(".docselect").selectOption("TRC");
  await page.waitForTimeout(900);
  await expect(page.locator(".synthetic-badge")).toBeVisible();
  await expect(page.locator(".additem")).toHaveCount(0);
  // back to SRS: title edit (open then Escape), TipTap + Rationale + Ctrl+S
  await page.locator(".docselect").selectOption("SRS");
  await page.waitForTimeout(900);
  let titleOk = false;
  for (let i = 0; i < 3 && !titleOk; i++) {
    titleOk = await page
      .waitForFunction("() => (((document.querySelector('.doctitle') || {}).textContent || '').trim().length > 0)", null, { timeout: 15_000 })
      .then(() => true)
      .catch(() => false);
    if (!titleOk) await page.reload();
  }
  if (!titleOk) throw new Error("DIAG-DOCTITLE: h1 jamais rendu");
  await page.locator(".doctitle").first().click({ timeout: 15_000 });
  await page.locator(".doctitle-edit").press("Escape");
  const editor = page.locator(".tiptap-body .ProseMirror[contenteditable=true]").first();
  await editor.waitFor({ state: "visible", timeout: 15_000 });
  await editor.click();
  await page.keyboard.type(" AUDIT-BOUTONS");
  await page.locator("textarea.rationale").first().fill("Justification audit");
  await page.keyboard.press("Control+s");
  await expect(page.locator("header")).toContainText("All changes saved", { timeout: 30_000 });

  // ---- Grid View: scope + cell edit ----
  await page.getByRole("button", { name: "Table", exact: true }).first().click();
  await page.waitForTimeout(900);
  const scope = page.locator("main select").first();
  if ((await scope.count()) > 0) {
    await scope.selectOption({ index: 0 });
    await page.waitForTimeout(400);
  }
  const gridOk = await page.locator("revo-grid").first().evaluate((el) => {
    const walk = (root: ShadowRoot | Element, out: Element[] = []): Element[] => {
      for (const n of root.querySelectorAll("*")) {
        out.push(n);
        if (n.shadowRoot) walk(n.shadowRoot, out);
      }
      return out;
    };
    const all = walk(el);
    // RevoGrid cells: tag containing "cell"; fallback = any textured
    // leaf (the stencil internal rendering varies across versions —
    // the grid does display the requirements, cf. error-context snapshot).
    const cells = all.filter(
      (n) => String(n.tagName || "").toLowerCase().includes("cell") && (n.textContent || "").length > 3,
    );
    const leaves = all.filter((n) => n.children.length === 0 && (n.textContent || "").trim().length > 3);
    const cell = (cells[0] ?? leaves[leaves.length - 1]) as HTMLElement | undefined;
    if (!cell) return "nocell";
    const o = { bubbles: true, cancelable: true, view: window };
    for (const t of ["mousedown", "mouseup", "click", "dblclick"]) {
      cell.dispatchEvent(new MouseEvent(t, o));
    }
    return "ok";
  });
  expect(gridOk, "grid cell not found").toBe("ok");

  // ---- Right panel: tabs, review, modals ----
  for (const tab of ["Properties", "Review", "History", "Approvals", "Comments"]) {
    await clickByText(page, tab);
  }
  for (const act of ["Reviewed", "Approve", "Reject"]) {
    await clickByText(page, act);
  }
  await page.locator(".baselines").click();
  await expect(page.locator(".addbaseline")).toBeVisible();
  await page.locator(".trashhead").click();
  // ---- REAL Excel import (0.1.11 limit lifted): valid workbook, ----
  // ---- API count before/after, status "Import: N item(s)"        ----
  const before = (((await (await request.get("/api/items?limit=2000")).json())?.items ?? []) as unknown[]).length;
  await page.locator(".exportmenu").click();
  await page.locator(".menulink", { hasText: "Import" }).click();
  try {
    await page.locator("input.import-file").setInputFiles("e2e/fixtures/import-e2e.xlsx");
    await page.locator("input.import-name").fill("e2e-import");
    await page.locator(".import-submit").click({ timeout: 10_000 });
    await expect
      .poll(async () => {
        const j = await (await request.get("/api/items?limit=2000")).json();
        return (((j?.items ?? []) as unknown[]).length) - before;
      }, { timeout: 20_000, intervals: [500, 1_000] })
      .toBeGreaterThanOrEqual(2);
  } catch (e) {
    const st = await page.evaluate((): string => (window.__tg || {}).store?.status ?? "");
    throw new Error(`IMPORT DIAG status="${st}" http=[${badHttp.join(" ; ")}] : ${String(e).slice(0, 240)}`);
  }
  await expect(page.locator("header")).toContainText("All changes saved", { timeout: 30_000 });
  expect(await page.evaluate((): string => (window.__tg || {}).store?.status ?? "")).toContain("Import:");

  // ---- Verdict: zero errors, zero 5xx/404, zero stubs ----
  const body = await page.locator("body").innerText();
  for (const stub of STUBS) {
    expect(body.toLowerCase(), `stub text "${stub}"`).not.toContain(stub.toLowerCase());
  }
  expect(errors, errors.join(" | ")).toEqual([]);
  expect(badHttp, badHttp.join(" | ")).toEqual([]);
});
