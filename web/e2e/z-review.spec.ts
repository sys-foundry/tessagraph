import { expect, test } from "@playwright/test";

/** A decision and the acceptance of a link, through the real server: what the
 * page shows must be what the approvals and the item file hold. */
test("a decision and an accepted link reach the server", async ({ page, request }) => {
  const api = "/api/p/acme-aeb";
  const { items } = (await (await request.get(`${api}/items?limit=2000`)).json()) as {
    items: { id: string; revision: number; links: { rel: string; to: string }[] }[];
  };
  await page.goto("/");
  await page.waitForFunction(() => !!window.__tg?.store);
  // The panel shows what is loaded: an object of the document that is open.
  const loaded = (): Promise<string[]> =>
    page.evaluate(() => (window.__tg as { store: { items: { id: string }[] } }).store.items.map((i) => i.id));
  await expect.poll(async () => (await loaded()).length).toBeGreaterThan(0);
  const here = await loaded();
  const known = (id: string): boolean => items.some((t) => t.id === id);
  const source = items.find((i) => here.includes(i.id) && i.links.some((l) => known(l.to)))!;
  const target = items.find((i) => i.id === source.links.find((l) => known(l.to))!.to)!;
  const title = "Target edited by the review test";
  const edit = await request.patch(`${api}/item/${target.id}`, {
    data: { actor: "e2e", base_revision: target.revision, title },
  });
  expect(edit.ok()).toBe(true);
  const suspects = async (): Promise<string[]> =>
    ((await (await request.get(`${api}/suspects`)).json()) as { rows: { id: string }[] }).rows.map((r) => r.id);
  expect(await suspects()).toContain(source.id);

  await page.evaluate((id) => {
    (window.__tg as { store: { selectedId: string } }).store.selectedId = id;
  }, source.id);
  if (!(await page.locator("button.rtab").count())) await page.locator(".righttoggle").click();

  const note = page.locator(".linknote").filter({ hasText: "has changed since" }).first();
  await note.locator("button.linkread").click();
  await expect(page.locator(".linktarget")).toContainText(title);
  await note.locator("button.linkaccept").click();
  await expect(page.locator(".linknote").filter({ hasText: "has changed since" })).toHaveCount(0);
  expect(await suspects()).not.toContain(source.id);

  await page.locator("button.rtab", { hasText: "Review" }).click();
  await page.locator("button.dec-approve").click();
  await expect(page.locator(".decision").first()).toContainText(`on revision ${source.revision + 1}`);
  const { approvals } = (await (await request.get(`${api}/comments?id=${source.id}`)).json()) as {
    approvals: { meaning: string; revision: number }[];
  };
  expect(approvals).toMatchObject([{ meaning: "approved", revision: source.revision + 1 }]);
});
