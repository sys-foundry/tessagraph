/** v0.1.14 — load test: 20,000-item demo corpus (corpora/load-20k,
 * regenerable by scripts/gen-load-corpus.py, seed 42). Single project on
 * port 8150 (playwright.load.config.ts). Deliberate cut: the heavy API
 * exchanges (baseline, PATCH, redline) run WITHOUT a browser page (a loaded
 * browser + server capture together saturate the sandbox — ECONNRESET
 * observed); the native view (inline redline) is tested through the real
 * `loadCompare` store path (v0.1.15 — same code as the Baselines
 * "Compare" click). */
import { test, expect, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

async function waitReady(page: Page, timeoutMs = 240_000): Promise<void> {
  for (let i = 0; i < 3; i++) {
    try {
      await expect
        .poll(() => page.evaluate((): boolean => (window.__tg || {}).store?.status === "Ready"), { timeout: timeoutMs, intervals: [500, 1_000] })
        .toBe(true);
      return;
    } catch {
      await page.reload();
    }
  }
  throw new Error("boot unreachable (load)");
}

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

test.describe.serial("20k load", () => {
  test("boot of the 20,000 items: exact counts, clean console", async ({ page, request }) => {
    const errors: string[] = [];
    page.on("console", (m) => { if (m.type() === "error") errors.push(m.text().slice(0, 140)); });
    page.on("pageerror", (e) => errors.push("pageerror: " + String(e).slice(0, 140)));
    const t0 = Date.now();
    await page.goto("/");
    await waitReady(page);
    const bootMs = Date.now() - t0;
    const st = await page.evaluate((): { items: number; total: number; kinds: Record<string, number> } => {
      const s = (window.__tg || {}).store;
      return { items: ((s?.items || []) as unknown[]).length, total: s?.boot?.total ?? 0, kinds: s?.boot?.kind_counts ?? {} };
    });
    console.log(`BOOT_20K_MS=${bootMs}`);
    // Only the open document is loaded, whatever the size of the project; the
    // grid of all items reads it page after page.
    expect(st.items, "rows of the open document").toBeLessThan(1000);
    await page.getByRole("navigation", { name: "Main menu" }).getByRole("button", { name: "All items" }).click();
    await expect(page.locator(".gridcount")).toContainText("of 20000 items", { timeout: 30_000 });
    await page.locator(".gridmore").click();
    // Two pages of 2,000 rows; the second reads the last row of the first again.
    await expect
      .poll(() => page.evaluate((): number => (window.__tg || {}).store?.listed?.loaded ?? 0))
      .toBe(3999);
    expect(st.total, "bootstrap total").toBe(20000);
    for (const k of ["need", "requirement", "testcase", "designdecision"]) {
      expect(st.kinds[k], `kind_counts.${k}`).toBe(5000);
    }
    expect(errors, errors.join(" | ")).toEqual([]);
    const all = await request.get("/api/items?limit=2000", { timeout: 180_000 });
    expect(all.status(), "paginated items").toBe(200);
    expect(((await all.json()).items ?? []).length, "API max page (2,000)").toBe(2000);
    // v0.1.16 — direct access by id: every item is reachable (before, the
    // scan bounded to 5,000 rows — only DDs in id order — returned 404 for
    // every NED/REQ/TC); the project cache makes the GET fast.
    for (const id of ["NED-00001", "TC-02500"]) {
      const tt = Date.now();
      const deep = await request.get(`/api/item/${id}`, { timeout: 120_000 });
      console.log(`ITEM_GET_MS ${id}=${Date.now() - tt}`);
      expect(deep.status(), `GET ${id} beyond line 5,000`).toBe(200);
    }
  });

  test("large document (167 items): title, table of contents, full rendering", async ({ page }) => {
    await page.goto("/");
    await waitReady(page);
    await page.locator(".docselect").selectOption("DD-D001");
    await expect(page.locator(".doctitle")).toContainText("Design decision", { timeout: 60_000 });
    await expect(page.locator(".docpage")).toContainText("DD-00167", { timeout: 60_000 });
    for (const s of [1, 2, 3, 4]) {
      await expect(page.locator(".docpage")).toContainText(`part ${s}`, { timeout: 30_000 });
    }
  });

  test("graphical traceability: rich diagram.svg + cycles/orphans badges + impact API", async ({ page, request }) => {
    await page.goto("/");
    await waitReady(page);
    const imp = await request.get("/api/trace/impact?id=DD-00042", { timeout: 120_000 });
    expect(imp.status(), "trace/impact").toBe(200);
    expect(Object.keys(await imp.json()).length, "impact: non-empty payload").toBeGreaterThan(0);
    const svg = await request.get("/api/doc/DD-D001/diagram.svg", { timeout: 240_000 });
    expect(svg.status(), "diagram.svg").toBe(200);
    const svgText = await svg.text();
    expect(svgText).toContain("<svg");
    expect((svgText.match(/DD-\d+/g) ?? []).length, "DD nodes in the diagram").toBeGreaterThanOrEqual(5);
    await page.getByRole("button", { name: "Diagram", exact: true }).first().click();
    const img = page.locator('main img[alt^="Diagrams"]').first();
    await expect(img).toBeVisible({ timeout: 60_000 });
    const handle = await img.elementHandle();
    await expect.poll(async () => page.evaluate((el) => el.complete && el.naturalWidth > 0, handle), { timeout: 60_000 }).toBe(true);
    await page.locator(".place", { hasText: "Traceability" }).click();
    await expect(page.locator(".trace-sum")).toContainText("circular link", { timeout: 60_000 });
    await expect(page.locator(".trace-sum")).toContainText("without any link");
    await expect(page.locator(".tracetable tbody tr").first()).toBeVisible();
  });

  test("document baseline + PATCH + JSON and PDF redline — no browser", async ({ request }) => {
    console.log(`MEM_T4=${execFileSync("sh", ["-c", "free -m | grep Mem"], { encoding: "utf8" }).trim()}`);
    // The first server boot regenerates files: idempotent warm-up commit
    // (otherwise "modified VCS tree" refuses the baseline).
    const corpus = path.resolve(process.cwd(), "../corpora/load-20k");
    execFileSync("git", ["-C", corpus, "add", "-A", "-f"], { stdio: "pipe" });
    try {
      execFileSync("git", ["-C", corpus, "-c", "user.email=e2e@local", "-c", "user.name=e2e", "commit", "-qm", "warmup e2e"], { stdio: "pipe" });
    } catch { /* tree already clean */ }
    console.log(`GIT_T4=${execFileSync("git", ["-C", corpus, "status", "--porcelain"], { encoding: "utf8" }).split("\n").filter(Boolean).slice(0, 4).join(" ; ") || "clean"}`);
    let it: { revision?: number } | null = null;
    for (let a = 0; a < 4 && !it; a++) {
      it = await request.get("/api/item/DD-00001", { timeout: 60_000 }).then((r) => r.json()).catch(() => null);
      if (!it) await sleep(8_000);
    }
    expect(it, "GET item DD-00001 (after retries)").toBeTruthy();
    let bl: { status(): number; text(): Promise<string> } | null = null;
    for (let a = 0; a < 3; a++) {
      bl = await request.post("/api/baselines", { data: JSON.stringify({ name: "v1.0-load", scope: "doc", doc: "DD-D001" }), headers: { "Content-Type": "application/json" }, timeout: 180_000 }).catch(() => null);
      if (bl && bl.status() === 200) break;
      const b = bl ? await bl.text().catch(() => "") : "network error";
      console.log(`baseline retry ${a}: ${bl?.status() ?? "?"} ${b.slice(0, 160)}`);
      if (b.toLowerCase().includes("vcs")) {
        try {
          execFileSync("git", ["-C", corpus, "add", "-A", "-f"], { stdio: "pipe" });
          execFileSync("git", ["-C", corpus, "-c", "user.email=e2e@local", "-c", "user.name=e2e", "commit", "-qm", `warmup e2e ${a}`], { stdio: "pipe" });
        } catch { /* already clean */ }
      }
      await sleep(6_000);
    }
    expect(bl?.status(), "POST /api/baselines (doc)").toBe(200);
    await sleep(2_000);
    // The corpus outlives a run: the same title again would change nothing.
    const stamp = Date.now();
    for (const id of ["DD-00001", "DD-00002"]) {
      const gr = await request.get(`/api/item/${id}`, { timeout: 60_000 }).catch(() => null);
      const obj = gr ? await gr.json().catch(() => null) : null;
      let done = false;
      for (let a = 0; a < 3 && !done; a++) {
        const pr = await request.patch(`/api/item/${id}`, {
          data: JSON.stringify({ actor: "e2e", base_revision: obj?.revision ?? 1, title: `Design decision ${id} — REV-E2E ${stamp}` }),
          headers: { "Content-Type": "application/json" },
          timeout: 60_000,
        }).catch(() => null);
        done = !!pr && pr.status() === 200;
        if (!done) {
          const b = pr ? await pr.text().catch(() => "") : "network error";
          console.log(`PATCH ${id} retry ${a}: ${pr?.status() ?? "?"} ${b.slice(0, 120)}`);
          await sleep(8_000);
        }
      }
      expect(done, `PATCH ${id} (after retries)`).toBe(true);
    }
    let dto: { counts?: Record<string, number> } | null = null;
    for (let a = 0; a < 3 && !dto; a++) {
      const rl = await request.get("/api/doc/DD-D001/redline?from=v1.0-load&to=worktree", { timeout: 240_000 }).catch(() => null);
      if (rl && rl.status() === 200) {
        dto = await rl.json().catch(() => null);
      } else {
        const b = rl ? await rl.text().catch(() => "") : "network error";
        console.log(`redline JSON retry ${a}: ${rl?.status() ?? "?"} ${b.slice(0, 160)}`);
        await sleep(8_000);
      }
    }
    expect(dto, "redline JSON (after retries)").toBeTruthy();
    const c = (dto!.counts ?? {}) as Record<string, number>;
    expect((c.changed ?? 0) + (c.added ?? 0) + (c.removed ?? 0), "items in diff").toBeGreaterThanOrEqual(2);
    let body: Buffer | null = null;
    for (let a = 0; a < 3 && !body; a++) {
      const rp = await request.get("/api/doc/DD-D001/redline.pdf?from=v1.0-load&to=worktree", { timeout: 240_000 }).catch(() => null);
      if (rp && rp.status() === 200) body = await rp.body().catch(() => null);
      else await sleep(8_000);
    }
    expect(body, "redline.pdf (after retries)").toBeTruthy();
    expect(body!.subarray(0, 5).toString("latin1"), "%PDF magic").toBe("%PDF-");
    fs.writeFileSync("/tmp/tg-load-redline.pdf", body!);
    for (const f of fs.readdirSync("/tmp")) if (f.startsWith("tg-load-rl")) fs.rmSync(`/tmp/${f}`);
    execFileSync("pdftoppm", ["-png", "-r", "50", "/tmp/tg-load-redline.pdf", "/tmp/tg-load-rl"], { timeout: 120_000 });
    const pages = fs.readdirSync("/tmp").filter((f) => f.startsWith("tg-load-rl") && f.endsWith(".png"));
    expect(pages.length, "rasterized pages").toBeGreaterThanOrEqual(1);
    for (const p of pages.slice(0, 3)) {
      const sd = execFileSync("identify", ["-format", "%[fx:standard_deviation]", `/tmp/${p}`], { encoding: "utf8" });
      expect(Number(sd), `page ${p} non-empty (σ=${sd})`).toBeGreaterThan(0.01);
    }
    const txt = execFileSync("pdftotext", ["/tmp/tg-load-redline.pdf", "-"], { encoding: "utf8", maxBuffer: 8_000_000 });
    expect(txt).toContain("REV-E2E");
  });

  test("native redline in the editor: inline compare rendered from the baseline", async ({ page }) => {
    await page.goto("/");
    await waitReady(page);
    await page.locator(".docselect").selectOption("DD-D001");
    await page.waitForTimeout(800);
    // v0.1.15 — the real user path: loadCompare from the store (same code
    // as the Baselines modal "Compare" click). The raw DTO injection
    // (0.1.14) bypassed CompareState{data} and rendered no diff — hence the
    // absence of REV-E2E in .docpage.
    await page.evaluate(() => (window.__tg as { loadCompare: (f: string) => Promise<void> }).loadCompare("v1.0-load"));
    await expect(page.locator(".cmp-banner")).toContainText("v1.0-load", { timeout: 120_000 });
    await expect(page.locator("a.cmp-pdf")).toBeVisible({ timeout: 30_000 });
    // The title PATCHed in t4 shows up in plain text in the cards'
    // diff badges/segments (rendered text, not an input value).
    await expect(page.locator(".docpage")).toContainText("REV-E2E", { timeout: 120_000 });
  });

  test("Tantivy search on 20k: relevant hits", async ({ page }) => {
    await page.goto("/");
    await waitReady(page);
    await page.keyboard.press("Control+k");
    await page.getByPlaceholder(/Search/).first().fill("load");
    await expect(page.locator(".searchhit").first()).toBeVisible({ timeout: 30_000 });
  });
});
