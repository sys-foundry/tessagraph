/** v0.1.11 — parcours multi-projets E2E : bascule sans fuite, création de
 * projet via l'UI, persistance, garde-fou PENDING. Serveur lancé en mode
 * `--projects-dir` (acme-aeb + plant-ic) par scripts/e2e-serve.sh. */
import { test, expect, type Page } from "@playwright/test";

async function waitReady(page: Page, want?: string): Promise<void> {
  // v0.1.11 — `want` : on n'accepte « Prêt » que du projet attendu. Sondage
  // par `expect.poll` (évaluations horodatées dans `window.__poll`) : le
  // comportement de `waitForFunction` s'est révélé insondable ici (retour
  // immédiat sans évaluation visible, cf. polls:[] du run fix4).
  for (let i = 0; i < 4; i++) {
    try {
      await expect
        .poll(
          () =>
            page.evaluate((w: string): boolean => {
              const s = (window.__tg || {}).store || {};
              const poll = (window.__poll = window.__poll || []);
              poll.push(`${Date.now()} projet=${s.projectId ?? "?"} status=${s.status ?? "?"}`);
              return s.status === "Prêt" && (!w || s.projectId === w);
            }, want ?? ""),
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

async function ensureReady(page: Page): Promise<void> {
  await page.goto("/");
  await waitReady(page);
}

test.describe.serial("multi-projets", () => {
  test("bascule acme-aeb → plant-ic sans fuite", async ({ page }) => {
    // v0.1.11 — capture console/erreurs/requêtes avortées : le dump d'échec
    // doit montrer POURQUOI un boot est resté en `status:""`.
    const errs: string[] = [];
    page.on("console", (m) => {
      if (m.type() === "error" || m.type() === "warning") errs.push(m.text().slice(0, 160));
    });
    page.on("pageerror", (e) => errs.push(`PAGEERROR ${String(e).slice(0, 160)}`));
    page.on("requestfailed", (r) =>
      errs.push(`REQFAIL ${r.url().slice(-60)} ${r.failure()?.errorText?.slice(0, 60) ?? ""}`),
    );
    await ensureReady(page);
    // projet par défaut = premier du tri alphabétique
    await expect(page.locator(".projectselect")).toHaveValue("acme-aeb");
    await expect(page.locator(".docpage")).toContainText("SRS");
    // bascule : documents/objets changent, aucune fuite
    await page.locator(".projectselect").selectOption("plant-ic");
    await waitReady(page, "plant-ic");
    await expect(page.locator(".projectselect")).toHaveValue("plant-ic");
    await expect(page.locator(".sideproject")).toContainText("Plant IC");
    const leaked = await page.evaluate((): number => {
      const s = (window.__tg || {}).store;
      return ((s?.items || []) as Array<{ id: string }>).filter((i) => i.id.startsWith("ACME")).length;
    });
    expect(leaked, "objets ACME visibles dans plant-ic").toBe(0);
    // retour acme-aeb : contenu restauré
    await page.locator(".projectselect").selectOption("acme-aeb");
    await waitReady(page, "acme-aeb");
    const back = await page.evaluate((): number => {
      const s = (window.__tg || {}).store;
      return ((s?.items || []) as unknown[]).length;
    });
    // v0.1.11 — instrumentation : au moindre échec, on veut l'état complet
    // du store (projectId vs boot affiché vs routing réel) pour trancher
    // early-return / boot périmé / données du mauvais projet côté serveur.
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
    expect(back, `état store au échec : ${dbg}`).toBeGreaterThan(0);
  });

  test("création « test-proj » via + Projet, objet, Ctrl+S, F5 persisté", async ({ page, request }) => {
    await ensureReady(page);
    await page.locator(".newproject").click();
    await page.locator(".projname").fill("Test Proj");
    await expect(page.locator(".projid")).toHaveValue("test-proj");
    await page.locator(".projsubmit").click();
    await waitReady(page, "test-proj");
    await expect(page.locator(".projectselect")).toHaveValue("test-proj");
    // création d'un objet dans le nouveau projet
    await page.getByRole("button", { name: "+ Objet" }).first().click();
    await page.locator(".objtitle").fill("Objet Multi-Projet");
    await page.locator(".objsubmit").click();
    await page.waitForTimeout(900);
    await page.keyboard.press("Control+s");
    await expect(page.locator("header")).toContainText("Enregistrer (0)", { timeout: 30_000 });
    // F5 : persistance (route scopée)
    await page.reload();
    await waitReady(page);
    const items = await request.get("/api/p/test-proj/items");
    expect(items.status()).toBe(200);
    expect(await items.text()).toContain("Objet Multi-Projet");
  });

  test("garde-fou PENDING : alerte, aucune perte silencieuse", async ({ page }) => {
    await ensureReady(page);
    await expect(page.locator(".projectselect")).toHaveValue("acme-aeb");
    const editor = page.locator(".tiptap-body .ProseMirror").first();
    await editor.waitFor({ state: "visible", timeout: 30_000 });
    await editor.click();
    await page.keyboard.type(" GARDE-PENDING");
    await expect(page.locator("header")).toContainText("Enregistrer (1)");
    // tentative de changement → modale de garde
    await page.locator(".projectselect").selectOption("plant-ic");
    await expect(page.locator(".guardmodal")).toBeVisible();
    // « Rester ici » : pas de bascule, PENDING intact
    await page.locator(".guard-stay").click();
    await expect(page.locator(".projectselect")).toHaveValue("acme-aeb");
    await expect(page.locator("header")).toContainText("Enregistrer (1)");
    // « Annuler les modifications » : bascule propre, PENDING vidé
    await page.locator(".projectselect").selectOption("plant-ic");
    await page.locator(".guard-discard").click();
    await waitReady(page, "plant-ic");
    await expect(page.locator(".projectselect")).toHaveValue("plant-ic");
    await expect(page.locator("header")).toContainText("Enregistrer (0)");
  });
});
