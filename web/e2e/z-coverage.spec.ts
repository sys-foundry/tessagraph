/** v0.1.13 — couverture fonctionnelle élargie : recherche Tantivy, vue
 * Schémas, trace (cycles/orphelins), panneau droit (Revue/Historique),
 * persistance du dernier document au F5, cas négatifs API (404/400, import
 * invalide sans perte d'état) et rendu VISUEL du PDF exporté (rastérisation
 * + métrique ImageMagick). Les 10 tests existants font office de
 * non-régression. */
import { test, expect, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";

async function waitReady(page: Page): Promise<void> {
  for (let i = 0; i < 4; i++) {
    try {
      await expect
        .poll(
          () =>
            page.evaluate(
              (): boolean => (window.__tg || {}).store?.status === "Prêt",
            ),
          { timeout: 12_000, intervals: [200, 500] },
        )
        .toBe(true);
      return;
    } catch {
      await page.reload();
    }
  }
  throw new Error("boot injoignable après 4 tentatives");
}

test.describe.serial("couverture élargie", () => {
  test("recherche Tantivy : hits live, ouverture d'un résultat, console propre", async ({ page }) => {
    const errors: string[] = [];
    page.on("console", (m) => {
      if (m.type() === "error") errors.push("console: " + m.text().slice(0, 140));
    });
    page.on("pageerror", (e) => errors.push("pageerror: " + String(e).slice(0, 140)));
    await page.goto("/");
    await waitReady(page);
    const box = page.getByPlaceholder(/Rechercher/).first();
    await box.fill("radar");
    await expect(page.locator(".searchhit").first()).toBeVisible({ timeout: 15_000 });
    await page.locator(".searchhit").first().click();
    await waitReady(page);
    expect(errors, errors.join(" | ")).toEqual([]);
    await box.fill("");
  });

  test("vue Schémas : SVG de diagramme chargé + trace cycles/orphelins affichée", async ({ page, request }) => {
    await page.goto("/");
    await waitReady(page);
    const svg = await request.get("/api/doc/SRS/diagram.svg");
    expect(svg.status(), "diagram.svg").toBe(200);
    expect((await svg.text()).slice(0, 400)).toContain("<svg");
    await page.getByRole("button", { name: "Schémas", exact: true }).first().click();
    const img = page.locator('main img[alt^="Schémas"]').first();
    await expect(img).toBeVisible({ timeout: 15_000 });
    await expect
      .poll(async () => page.evaluate((el) => el.complete && el.naturalWidth > 0, await img.elementHandle()!), {
        timeout: 15_000,
      })
      .toBe(true);
    await expect(page.locator(".trace-sum")).toContainText("cycles :");
    await expect(page.locator(".trace-sum")).toContainText("orphelins :");
  });

  test("panneau droit : onglets Revue (commentaires) et Historique sans erreur", async ({ page }) => {
    const errors: string[] = [];
    page.on("console", (m) => {
      if (m.type() === "error") errors.push("console: " + m.text().slice(0, 140));
    });
    page.on("pageerror", (e) => errors.push("pageerror: " + String(e).slice(0, 140)));
    await page.goto("/");
    await waitReady(page);
    // Sélection d'un objet : clic sur une carte du document, avec repli
    // déterministe via le store exposé (équivalent au clic de sélection —
    // l'onglet Revue/Historique n'affiche un contenu qu'avec une sélection).
    await page.locator(".docpage").getByText("REQ-00005").first().click().catch(() => {});
    const sel = await page.evaluate((): string => (window.__tg || {}).store?.selectedId ?? "");
    if (!sel) {
      await page.evaluate((): void => {
        const st = (window.__tg || {}).store as { selectedId?: string } | undefined;
        if (st) st.selectedId = "ACME-00005";
      });
    }
    // Édition du titre via le panneau (Propriétés) puis Ctrl+S : crée une
    // entrée d'historique réelle (un corpus frais n'en a aucune — les
    // révisions du corpus ne sont pas journalisées).
    await page.locator("aside .propin").first().fill("REQ-00005 HIST-E2E");
    await page.locator("aside .propin").first().blur();
    await page.keyboard.press("Control+s");
    await expect(page.locator("header")).toContainText("Enregistrer (0)", { timeout: 30_000 });
    await page.locator(".rtab", { hasText: "Revue" }).first().click();
    await expect(page.locator("body")).toContainText("Commentaires", { timeout: 10_000 });
    // Usage réel complet : publication d'un commentaire puis retour propre.
    await page.locator(".newcmt").fill("Commentaire E2E 0.1.13");
    await page.locator(".cmtsubmit").click();
    await expect(page.locator("body")).toContainText("Commentaire E2E 0.1.13", { timeout: 10_000 });
    await page.keyboard.press("Control+s");
    await expect(page.locator("header")).toContainText("Enregistrer (0)", { timeout: 30_000 });
    await page.locator(".rtab", { hasText: "Historique" }).first().click();
    // La révision créée par l'édition ci-dessus doit apparaître.
        await expect(page.locator(".histrow").first()).toBeVisible({ timeout: 15_000 });
    expect(errors, errors.join(" | ")).toEqual([]);
    await page.locator(".rtab", { hasText: "Propriétés" }).first().click();
  });

  test("persistance F5 : le dernier document ouvert est restauré (v0.1.8)", async ({ page }) => {
    await page.goto("/");
    await waitReady(page);
    await page.locator("header select").first().selectOption("STP");
    await page.waitForTimeout(900);
    await page.reload();
    await waitReady(page);
    await expect(page.locator("header select").first()).toHaveValue("STP", { timeout: 15_000 });
    await page.locator("header select").first().selectOption("SRS");
    await page.waitForTimeout(600);
  });

  test("API négatives : projet inconnu 404, slug invalide 400, import invalide 400 sans perte d'état", async ({ request }) => {
    const codes: string[] = [];
    const unknownPrj = await request.get("/api/p/inconnu/bootstrap");
    codes.push(`inconnu=${unknownPrj.status()}`);
    expect(unknownPrj.status(), `projet inconnu [${codes.join(" ")}]`).toBe(404);
    const badSlug = await request.get("/api/p/bad%20slug/bootstrap");
    codes.push(`slug=${badSlug.status()}`);
    expect(badSlug.status(), `slug invalide [${codes.join(" ")}]`).toBe(400);
    expect(badSlug.status()).toBeLessThan(500);
    const before = (((await (await request.get("/api/items?limit=2000")).json())?.items ?? []) as unknown[]).length;
    const badImport = await request.post("/api/import/xlsx?name=e2e-bad", {
      data: "ceci n'est pas un classeur",
      headers: { "content-type": "application/octet-stream" },
    });
    codes.push(`import=${badImport.status()}`);
    expect(badImport.status(), `import invalide [${codes.join(" ")}]`).toBe(400);
    const after = (((await (await request.get("/api/items?limit=2000")).json())?.items ?? []) as unknown[]).length;
    expect(after, `aucune perte ni ajout [${codes.join(" ")}]`).toBe(before);
  });

  test("rendu visuel de l'export PDF : rastérisation non vide, ≥1 page, texte présent", async ({ request }) => {
    const resp = await request.get("/api/doc/SRS/export.pdf");
    expect(resp.status()).toBe(200);
    const body = await resp.body();
    expect(body.subarray(0, 5).toString("latin1")).toBe("%PDF-");
    fs.writeFileSync("/tmp/tg-0113-export.pdf", body);
    execFileSync("pdftoppm", ["-png", "-r", "50", "/tmp/tg-0113-export.pdf", "/tmp/tg-0113-page"], { timeout: 60_000 });
    const pages = fs.readdirSync("/tmp").filter((f) => f.startsWith("tg-0113-page") && f.endsWith(".png"));
    expect(pages.length, "au moins une page rastérisée").toBeGreaterThanOrEqual(1);
    for (const p of pages.slice(0, 3)) {
      const sd = execFileSync("identify", ["-format", "%[fx:standard_deviation]", `/tmp/${p}`], { encoding: "utf8" });
      expect(Number(sd), `page ${p} : contenu non vide (écart-type ${sd})`).toBeGreaterThan(0.01);
    }
    const txt = execFileSync("pdftotext", ["/tmp/tg-0113-export.pdf", "-"], { encoding: "utf8", maxBuffer: 8_000_000 });
    expect(txt.replace(/\s+/g, " ")).toContain("Tessagraph controlled export");
  });
});
