/** v0.1.11 — multi-project E2E path: leak-free switching, project
 * creation via the UI, persistence, PENDING guard. Server started in
 * `--projects-dir` mode (acme-aeb + plant-ic) by scripts/e2e-serve.sh. */
import { test, expect, type Page } from "@playwright/test";

async function waitReady(page: Page, want?: string): Promise<void> {
  // v0.1.11 — `want`: "Ready" is only accepted from the expected project.
  // Polling via `expect.poll` (timestamped evaluations in `window.__poll`):
  // `waitForFunction` behaviour proved unprobeable here (immediate return
  // without a visible evaluation, cf. polls:[] of run fix4).
  for (let i = 0; i < 4; i++) {
    try {
      await expect
        .poll(
          () =>
            page.evaluate((w: string): boolean => {
              const s = (window.__tg || {}).store || {};
              const poll = (window.__poll = window.__poll || []);
              poll.push(`${Date.now()} project=${s.projectId ?? "?"} status=${s.status ?? "?"}`);
              return s.status === "Ready" && (!w || s.projectId === w);
            }, want ?? ""),
          { timeout: 12_000, intervals: [200, 500] },
        )
        .toBe(true);
      return;
    } catch {
      await page.reload();
    }
  }
  throw new Error("boot unreachable after 4 attempts");
}

async function ensureReady(page: Page): Promise<void> {
  await page.goto("/");
  await waitReady(page);
}

test.describe.serial("multi-project", () => {
  test("switch acme-aeb -> plant-ic without leaks", async ({ page }) => {
    // v0.1.11 — capture console/errors/aborted requests: the failure dump
    // must show WHY a boot stayed in `status:""`.
    const errs: string[] = [];
    page.on("console", (m) => {
      if (m.type() === "error" || m.type() === "warning") errs.push(m.text().slice(0, 160));
    });
    page.on("pageerror", (e) => errs.push(`PAGEERROR ${String(e).slice(0, 160)}`));
    page.on("requestfailed", (r) =>
      errs.push(`REQFAIL ${r.url().slice(-60)} ${r.failure()?.errorText?.slice(0, 60) ?? ""}`),
    );
    await ensureReady(page);
    // default project = first in alphabetical order
    await expect(page.locator(".projectselect")).toHaveValue("acme-aeb");
    await expect(page.locator(".docpage")).toContainText("SRS");
    // switch: documents/items change, no leak
    await page.locator(".projectselect").selectOption("plant-ic");
    await waitReady(page, "plant-ic");
    await expect(page.locator(".projectselect")).toHaveValue("plant-ic");
    await expect(page.locator(".projectselect option:checked")).toHaveText("Plant IC");
    const leaked = await page.evaluate((): number => {
      const s = (window.__tg || {}).store;
      return ((s?.items || []) as Array<{ id: string }>).filter((i) => i.id.startsWith("ACME")).length;
    });
    expect(leaked, "ACME items visible in plant-ic").toBe(0);
    // back to acme-aeb: content restored
    await page.locator(".projectselect").selectOption("acme-aeb");
    await waitReady(page, "acme-aeb");
    const back = await page.evaluate((): number => {
      const s = (window.__tg || {}).store;
      return ((s?.items || []) as unknown[]).length;
    });
    // v0.1.11 — instrumentation: on the slightest failure we want the full
    // store state (projectId vs displayed boot vs actual routing) to settle
    // early-return / stale boot / wrong-project data server-side.
    const dbg = await page.evaluate(
      (errList: string[]): string => {
        const t = window.__tg || {};
        const s = t.store || {};
        return JSON.stringify({
          projectId: s.projectId,
          routing: t.routing?.projectId,
          bootName: s.boot?.project?.name,
          status: s.status,
          items: (s.items || []).length,
          docId: s.docId,
          errs: errList.slice(-8),
          polls: (window.__poll || []).slice(-12),
        });
      },
      errs,
    );
    expect(back, `store state on failure: ${dbg}`).toBeGreaterThan(0);
  });

  test("creation of \"test-proj\" from the administration, item, Ctrl+S, persisted F5", async ({ page, request }) => {
    await ensureReady(page);
    await page.locator(".openadmin").click();
    await page.locator(".adminpage", { hasText: "Projects" }).click();
    await page.locator(".newproject").click();
    await page.locator(".projname").fill("Test Proj");
    await expect(page.locator(".projid")).toHaveValue("test-proj");
    await page.locator(".projsubmit").click();
    await waitReady(page, "test-proj");
    await expect(page.locator(".projectselect")).toHaveValue("test-proj");
    // creation of an item in the new project
    await page.locator(".additem").click();
    await page.locator(".objtitle").fill("Multi-Project Item");
    await page.locator(".objsubmit").click();
    await page.waitForTimeout(900);
    await page.keyboard.press("Control+s");
    await expect(page.locator("header")).toContainText("All changes saved", { timeout: 30_000 });
    // F5: persistence (scoped route)
    await page.reload();
    await waitReady(page);
    const items = await request.get("/api/p/test-proj/items");
    expect(items.status()).toBe(200);
    expect(await items.text()).toContain("Multi-Project Item");
  });

  test("PENDING guard: warning, no silent loss", async ({ page }) => {
    await ensureReady(page);
    await expect(page.locator(".projectselect")).toHaveValue("acme-aeb");
    const editor = page.locator(".tiptap-body .ProseMirror[contenteditable=true]").first();
    await editor.waitFor({ state: "visible", timeout: 30_000 });
    await editor.click();
    await page.keyboard.type(" GARDE-PENDING");
    await expect(page.locator("header")).toContainText("1 unsaved change");
    // switch attempt -> guard modal
    await page.locator(".projectselect").selectOption("plant-ic");
    await expect(page.locator(".guardmodal")).toBeVisible();
    // "Stay here": no switch, PENDING intact
    await page.locator(".guard-stay").click();
    await expect(page.locator(".projectselect")).toHaveValue("acme-aeb");
    await expect(page.locator("header")).toContainText("1 unsaved change");
    // "Discard changes": clean switch, PENDING drained
    await page.locator(".projectselect").selectOption("plant-ic");
    await page.locator(".guard-discard").click();
    await waitReady(page, "plant-ic");
    await expect(page.locator(".projectselect")).toHaveValue("plant-ic");
    await expect(page.locator("header")).toContainText("All changes saved");
  });
});
