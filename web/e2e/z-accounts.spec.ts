/** A server with accounts: the first administrator opens the invitation,
 * gives a role, invites a reader, and each of them sees what they may do. */
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { cpSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test, expect, type Page } from "@playwright/test";

const ROOT = resolve(process.cwd(), "..");
const BIN = join(ROOT, "target/release/tessagraph");
const PASSWORD = "a quiet river at dawn";
const dir = mkdtempSync(join(tmpdir(), "tg-accounts-"));
const accounts = join(dir, "accounts.sqlite");
let server: ChildProcess;
let url = "";
let invitation = "";

test.beforeAll(async ({}, info) => {
  const port = Number(new URL(info.project.use.baseURL ?? "").port) + 100;
  url = `http://127.0.0.1:${port}`;
  cpSync(join(ROOT, "examples/acme-aeb"), join(dir, "projects/brakes"), { recursive: true });
  for (const args of [["init", "-q"], ["add", "-A"], ["-c", "user.email=e2e@local", "-c", "user.name=e2e", "-c", "commit.gpgsign=false", "commit", "-qm", "e2e"]])
    execFileSync("git", ["-C", join(dir, "projects/brakes"), ...args]);
  const said = execFileSync(BIN, ["account", "--accounts", accounts, "add", "anna", "--name", "Anna Ames", "--admin", "--url", url], { encoding: "utf8" });
  invitation = /http\S+#invite=\S+/.exec(said)?.[0] ?? "";
  server = spawn(BIN, ["serve", "--projects-dir", join(dir, "projects"), "--accounts", accounts, "--port", String(port)], { stdio: "ignore" });
  await expect.poll(() => fetch(`${url}/api/auth/me`).then((r) => r.status, () => 0), { timeout: 30_000 }).toBe(200);
});
test.afterAll(() => {
  server?.kill();
  rmSync(dir, { recursive: true, force: true });
});

async function accept(page: Page, link: string): Promise<void> {
  await page.goto(link);
  await page.locator("#signin-password").fill(PASSWORD);
  await page.locator("#signin-again").fill(PASSWORD);
  await page.locator(".signin-submit").click();
}

test("from the first administrator to a reader", async ({ page, browser }) => {
  await accept(page, invitation);
  await expect(page.locator(".noproject")).toContainText("You administer this server");
  await page.locator(".openadmin").click();
  await page.locator(".otherproject").fill("brakes");
  await page.locator(".showproject").click();
  await page.locator(".grantsubject").fill("anna");
  await page.locator(".newrole").selectOption("admin");
  await page.locator(".addrole").click();
  await expect(page.locator("[data-subject=anna] .grantrole")).toHaveValue("admin");

  await page.locator(".adminpage", { hasText: "People" }).click();
  await page.locator(".personname").fill("Bo Reed");
  await page.locator(".personlogin").fill("bo");
  await page.locator(".addperson").click();
  const link = await page.locator(".secretvalue").inputValue();
  await page.locator(".adminpage", { hasText: "Roles" }).click();
  await page.locator(".grantsubject").fill("bo");
  await page.locator(".newrole").selectOption("reader");
  await page.locator(".addrole").click();
  await expect(page.locator("[data-subject=bo]")).toContainText("Bo Reed");

  await page.locator(".adminpage", { hasText: "My access tokens" }).click();
  await page.locator(".tokenname").fill("Export");
  await page.locator(".addtoken").click();
  const token = await page.locator(".secretvalue").inputValue();
  const listed = await fetch(`${url}/api/p/brakes/items`, { headers: { Authorization: `Bearer ${token}` } });
  expect(listed.status).toBe(200);

  await page.locator(".adminpage", { hasText: "Journal" }).click();
  await expect(page.locator(".journal")).toContainText("bo");
  await page.locator(".verify").click();
  await expect(page.locator(".verdict")).toContainText("each one follows");

  // The project was not loaded before the first role: it opens now.
  await page.locator(".leaveadmin").click();
  await expect(page.locator(".oxyside .openadmin")).toBeVisible();
  await expect(page.locator(".projectname")).not.toHaveText("Tessagraph");

  const other = await browser.newContext();
  const reader = await other.newPage();
  await accept(reader, link);
  await expect(reader.locator(".docpage")).toBeVisible();
  await expect(reader.locator(".openadmin")).toHaveCount(0);
  await expect(reader.locator(".additem")).toHaveCount(0);
  await expect(reader.locator(".item-title").first()).toHaveAttribute("readonly", "");
  await other.close();
});
