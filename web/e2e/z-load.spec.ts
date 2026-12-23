/** v0.1.14 — épreuve de charge : corpus démo 20 000 objets (corpora/load-20k,
 * régénérable par scripts/gen-load-corpus.py, seed 42). Mono-projet port 8150
 * (config playwright.load.config.ts). Coupure volontaire : les échanges API
 * lourds (baseline, PATCH, redline) passent SANS page navigateur (la coexistence
 * navigateur chargé + capture serveur sature la sandbox — ECONNRESET observés) ;
 * la vue native (redline inline) est testée par la vraie voie `loadCompare`
 * du store (v0.1.15 — même code que le clic « Comparer » des Baselines). */
import { test, expect, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

async function waitReady(page: Page, timeoutMs = 240_000): Promise<void> {
  for (let i = 0; i < 3; i++) {
    try {
      await expect
        .poll(() => page.evaluate((): boolean => (window.__tg || {}).store?.status === "Prêt"), { timeout: timeoutMs, intervals: [500, 1_000] })
        .toBe(true);
      return;
    } catch {
      await page.reload();
    }
  }
  throw new Error("boot injoignable (charge)");
}

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

test.describe.serial("charge 20k", () => {
  test("boot des 20 000 objets : comptages exacts, console propre", async ({ page, request }) => {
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
    // v0.1.15 — grille exhaustive : auto-pagination client (pages de 2 000,
    // borne serveur respectée) jusqu'à épuiser le total ; RevoGrid virtualise
    // les lignes. La page max API 2 000 reste prouvée ci-dessous.
    expect(st.items, "grille exhaustive (auto-pagination v0.1.15)").toBe(20000);
    expect(st.total, "bootstrap total").toBe(20000);
    for (const k of ["need", "requirement", "testcase", "designdecision"]) {
      expect(st.kinds[k], `kind_counts.${k}`).toBe(5000);
    }
    expect(errors, errors.join(" | ")).toEqual([]);
    const all = await request.get("/api/items?limit=2000", { timeout: 180_000 });
    expect(all.status(), "items paginés").toBe(200);
    expect(((await all.json()).items ?? []).length, "page max API (2 000)").toBe(2000);
    // v0.1.16 — accès direct par identifiant : tout objet est joignable
    // (avant, le scan borné à 5 000 lignes — que des DD en ordre id —
    // renvoyait 404 pour tout NED/REQ/TC) ; le cache projet rend le GET rapide.
    for (const id of ["NED-00001", "TC-02500"]) {
      const tt = Date.now();
      const deep = await request.get(`/api/item/${id}`, { timeout: 120_000 });
      console.log(`ITEM_GET_MS ${id}=${Date.now() - tt}`);
      expect(deep.status(), `GET ${id} au-delà de la ligne 5 000`).toBe(200);
    }
  });

  test("gros document (167 objets) : titre, table des matières, rendu complet", async ({ page }) => {
    await page.goto("/");
    await waitReady(page);
    await page.locator("header select").first().selectOption("DD-D001");
    await expect(page.locator(".doctitle")).toContainText("Design decision", { timeout: 60_000 });
    await expect(page.locator(".docpage")).toContainText("DD-00167", { timeout: 60_000 });
    for (const s of [1, 2, 3, 4]) {
      await expect(page.locator(".docpage")).toContainText(`partie ${s}`, { timeout: 30_000 });
    }
  });

  test("tracabilité graphique : diagram.svg riche + badges cycles/orphelins + API impact", async ({ page, request }) => {
    await page.goto("/");
    await waitReady(page);
    const imp = await request.get("/api/trace/impact?id=DD-00042", { timeout: 120_000 });
    expect(imp.status(), "trace/impact").toBe(200);
    expect(Object.keys(await imp.json()).length, "impact : charge utile non vide").toBeGreaterThan(0);
    const svg = await request.get("/api/doc/DD-D001/diagram.svg", { timeout: 240_000 });
    expect(svg.status(), "diagram.svg").toBe(200);
    const svgText = await svg.text();
    expect(svgText).toContain("<svg");
    expect((svgText.match(/DD-\d+/g) ?? []).length, "nœuds DD dans le schéma").toBeGreaterThanOrEqual(5);
    await page.getByRole("button", { name: "Schémas", exact: true }).first().click();
    const img = page.locator('main img[alt^="Schémas"]').first();
    await expect(img).toBeVisible({ timeout: 60_000 });
    const handle = await img.elementHandle();
    await expect.poll(async () => page.evaluate((el) => el.complete && el.naturalWidth > 0, handle), { timeout: 60_000 }).toBe(true);
    await expect(page.locator(".trace-sum")).toContainText("cycles :");
    await expect(page.locator(".trace-sum")).toContainText("orphelins :");
  });

  test("baseline document + PATCH + redline JSON et PDF — sans navigateur", async ({ request }) => {
    console.log(`MEM_T4=${execFileSync("sh", ["-c", "free -m | grep Mem"], { encoding: "utf8" }).trim()}`);
    // Le premier boot du serveur régénère des fichiers : commit d'échauffement
    // idempotent (sinon « arbre VCS modifié » refuse la baseline).
    const corpus = path.resolve(process.cwd(), "../corpora/load-20k");
    execFileSync("git", ["-C", corpus, "add", "-A", "-f"], { stdio: "pipe" });
    try {
      execFileSync("git", ["-C", corpus, "-c", "user.email=e2e@local", "-c", "user.name=e2e", "commit", "-qm", "warmup e2e"], { stdio: "pipe" });
    } catch { /* arbre déjà propre */ }
    console.log(`GIT_T4=${execFileSync("git", ["-C", corpus, "status", "--porcelain"], { encoding: "utf8" }).split("\n").filter(Boolean).slice(0, 4).join(" ; ") || "propre"}`);
    let it: { revision?: number } | null = null;
    for (let a = 0; a < 4 && !it; a++) {
      it = await request.get("/api/item/DD-00001", { timeout: 60_000 }).then((r) => r.json()).catch(() => null);
      if (!it) await sleep(8_000);
    }
    expect(it, "GET item DD-00001 (après reprises)").toBeTruthy();
    let bl: { status(): number; text(): Promise<string> } | null = null;
    for (let a = 0; a < 3; a++) {
      bl = await request.post("/api/baselines", { data: JSON.stringify({ name: "v1.0-load", scope: "doc", doc: "DD-D001" }), headers: { "Content-Type": "application/json" }, timeout: 180_000 }).catch(() => null);
      if (bl && bl.status() === 200) break;
      const b = bl ? await bl.text().catch(() => "") : "erreur réseau";
      console.log(`baseline reprise ${a} : ${bl?.status() ?? "?"} ${b.slice(0, 160)}`);
      if (b.toLowerCase().includes("vcs")) {
        try {
          execFileSync("git", ["-C", corpus, "add", "-A", "-f"], { stdio: "pipe" });
          execFileSync("git", ["-C", corpus, "-c", "user.email=e2e@local", "-c", "user.name=e2e", "commit", "-qm", `warmup e2e ${a}`], { stdio: "pipe" });
        } catch { /* déjà propre */ }
      }
      await sleep(6_000);
    }
    expect(bl?.status(), "POST /api/baselines (doc)").toBe(200);
    await sleep(2_000);
    for (const id of ["DD-00001", "DD-00002"]) {
      const gr = await request.get(`/api/item/${id}`, { timeout: 60_000 }).catch(() => null);
      const obj = gr ? await gr.json().catch(() => null) : null;
      let done = false;
      for (let a = 0; a < 3 && !done; a++) {
        const pr = await request.patch(`/api/item/${id}`, {
          data: JSON.stringify({ actor: "e2e", base_revision: obj?.revision ?? 1, title: `Design decision ${id} — REV-E2E` }),
          headers: { "Content-Type": "application/json" },
          timeout: 60_000,
        }).catch(() => null);
        done = !!pr && pr.status() === 200;
        if (!done) {
          const b = pr ? await pr.text().catch(() => "") : "erreur réseau";
          console.log(`PATCH ${id} reprise ${a} : ${pr?.status() ?? "?"} ${b.slice(0, 120)}`);
          await sleep(8_000);
        }
      }
      expect(done, `PATCH ${id} (après reprises)`).toBe(true);
    }
    let dto: { counts?: Record<string, number> } | null = null;
    for (let a = 0; a < 3 && !dto; a++) {
      const rl = await request.get("/api/doc/DD-D001/redline?from=v1.0-load&to=worktree", { timeout: 240_000 }).catch(() => null);
      if (rl && rl.status() === 200) {
        dto = await rl.json().catch(() => null);
      } else {
        const b = rl ? await rl.text().catch(() => "") : "erreur réseau";
        console.log(`redline JSON reprise ${a} : ${rl?.status() ?? "?"} ${b.slice(0, 160)}`);
        await sleep(8_000);
      }
    }
    expect(dto, "redline JSON (après reprises)").toBeTruthy();
    const c = (dto!.counts ?? {}) as Record<string, number>;
    expect((c.changed ?? 0) + (c.added ?? 0) + (c.removed ?? 0), "objets en diff").toBeGreaterThanOrEqual(2);
    let body: Buffer | null = null;
    for (let a = 0; a < 3 && !body; a++) {
      const rp = await request.get("/api/doc/DD-D001/redline.pdf?from=v1.0-load&to=worktree", { timeout: 240_000 }).catch(() => null);
      if (rp && rp.status() === 200) body = await rp.body().catch(() => null);
      else await sleep(8_000);
    }
    expect(body, "redline.pdf (après reprises)").toBeTruthy();
    expect(body!.subarray(0, 5).toString("latin1"), "magie %PDF").toBe("%PDF-");
    fs.writeFileSync("/tmp/tg-load-redline.pdf", body!);
    for (const f of fs.readdirSync("/tmp")) if (f.startsWith("tg-load-rl")) fs.rmSync(`/tmp/${f}`);
    execFileSync("pdftoppm", ["-png", "-r", "50", "/tmp/tg-load-redline.pdf", "/tmp/tg-load-rl"], { timeout: 120_000 });
    const pages = fs.readdirSync("/tmp").filter((f) => f.startsWith("tg-load-rl") && f.endsWith(".png"));
    expect(pages.length, "pages rastérisées").toBeGreaterThanOrEqual(1);
    for (const p of pages.slice(0, 3)) {
      const sd = execFileSync("identify", ["-format", "%[fx:standard_deviation]", `/tmp/${p}`], { encoding: "utf8" });
      expect(Number(sd), `page ${p} non vide (σ=${sd})`).toBeGreaterThan(0.01);
    }
    const txt = execFileSync("pdftotext", ["/tmp/tg-load-redline.pdf", "-"], { encoding: "utf8", maxBuffer: 8_000_000 });
    expect(txt).toContain("REV-E2E");
  });

  test("redline natif dans l'éditeur : compare inline rendue depuis la baseline", async ({ page }) => {
    await page.goto("/");
    await waitReady(page);
    await page.locator("header select").first().selectOption("DD-D001");
    await page.waitForTimeout(800);
    // v0.1.15 — la vraie voie utilisateur : loadCompare du store (même code
    // que le clic « Comparer » de la modale Baselines). L'injection brute du
    // DTO (0.1.14) court-circuitait CompareState{data} et ne rendait aucun
    // diff — d'où l'absence de REV-E2E dans .docpage.
    await page.evaluate(() => (window.__tg as { loadCompare: (f: string) => Promise<void> }).loadCompare("v1.0-load"));
    await expect(page.locator(".cmp-banner")).toContainText("v1.0-load", { timeout: 120_000 });
    await expect(page.locator("a.cmp-pdf")).toBeVisible({ timeout: 30_000 });
    // Le titre PATCHé en t4 ressort en clair dans les badges/segments de diff
    // des cartes (texte rendu, pas un value d'input).
    await expect(page.locator(".docpage")).toContainText("REV-E2E", { timeout: 120_000 });
  });

  test("recherche Tantivy sur 20k : hits pertinents", async ({ page }) => {
    await page.goto("/");
    await waitReady(page);
    await page.getByPlaceholder(/Rechercher/).first().fill("charge");
    await expect(page.locator(".searchhit").first()).toBeVisible({ timeout: 30_000 });
    await page.getByPlaceholder(/Rechercher/).first().fill("");
  });
});
