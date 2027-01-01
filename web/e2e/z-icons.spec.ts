/** The icon of a type: chosen in the library, written in the project, and
 * shown in the text, the menu and the table. */
import { test, expect } from "@playwright/test";

test("choose the icon of a type", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator(".docpage")).toBeVisible();
  await page.locator(".openadmin").click();
  await page.locator(".adminpage", { hasText: "Item types" }).click();
  const type = page.locator("[data-type=requirement]");
  await type.locator("button").first().click();
  await type.locator(".chooseicon").click();
  await page.locator(".iconsearch").fill("steering");
  await page.locator('.iconchoice[title="steering-wheel"]').click();
  await expect(page.locator(".applybar")).toContainText("Requirement: icon “steering-wheel”");
  const path = type.locator(".typeicon path").first();
  await expect(path).toHaveAttribute("d", /^M/);
  const drawn = await path.getAttribute("d");
  await page.locator(".applyadmin").click();
  await expect(page.locator(".applied")).toBeVisible();
  await page.locator(".leaveadmin").click();

  await page.reload();
  for (const place of [".card .typeicon path", ".outline-item .typeicon path"]) await expect(page.locator(place).first()).toHaveAttribute("d", drawn ?? "");
  await page.locator(".docbar").getByRole("button", { name: "Table", exact: true }).click();
  const row = page.locator("revo-grid [role=gridcell]", { hasText: "Requirement" }).first();
  await expect(row.locator("svg path")).toHaveAttribute("d", drawn ?? "");

  const id = await page.evaluate(() => (window.__tg || {}).store?.projectId as string);
  const schema = await page.request.get(`/api/p/${id}/schema`).then((r) => r.json());
  expect(schema.types.find((t: { id: string }) => t.id === "requirement").icon).toBe("steering-wheel");
});
