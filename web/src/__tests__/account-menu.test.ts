// @vitest-environment jsdom
/** The account menu, and the page of someone without a project. */
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import AccountMenu from "../components/AccountMenu.vue";
import App from "../App.vue";
import { session } from "../session";
import { store } from "../store";

const anna = { login: "anna", name: "Anna Ames", server_admin: false, external: false };
let answers: Record<string, [number, unknown]>;
const calls: { url: string; body: unknown }[] = [];
const reload = vi.fn();

enableAutoUnmount(afterEach);

beforeEach(() => {
  answers = {};
  calls.length = 0;
  reload.mockClear();
  vi.stubGlobal("location", { hash: "", pathname: "/", search: "", reload });
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    calls.push({ url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    const [status, body] = answers[url] ?? [404, { error: "not found" }];
    return new Response(JSON.stringify(body), { status });
  });
  Object.assign(session, { accounts: true, provider: false, user: { ...anna }, expired: false, unreachable: false, invitation: "", error: "" });
  store.projects = [{ id: "p", name: "P", role: "author" }];
  store.projectId = "p";
  store.adminOpen = false;
  store.pending = [];
});

async function opened() {
  const menu = mount(AccountMenu, { attachTo: document.body });
  await menu.find(".accountbtn").trigger("click");
  return menu;
}

describe("account menu", () => {
  it("says who is signed in, and with which role", async () => {
    const menu = await opened();
    expect(menu.find(".accountbtn").text()).toBe("AA");
    expect(menu.find(".accountmenu").text()).toContain("author in this project");
    document.body.click();
    await flushPromises();
    expect(menu.find(".accountmenu").exists()).toBe(false);
  });

  it("does not sign out over unsaved edits without asking", async () => {
    store.pending = [{ id: "R-1", field: "title", value: "x", baseRevision: 1 }];
    const ask = vi.fn(() => false);
    vi.stubGlobal("confirm", ask);
    window.confirm = ask;
    const menu = await opened();
    await menu.find(".signout").trigger("click");
    expect([ask.mock.calls.length, calls.length]).toEqual([1, 0]);

    store.pending = [];
    answers["/api/auth/logout"] = [200, { ok: true }];
    await menu.find(".signout").trigger("click");
    await flushPromises();
    expect(calls.map((c) => c.url)).toEqual(["/api/auth/logout"]);
    expect(reload).toHaveBeenCalledOnce();
  });

  it("signs out of a session that ended already", async () => {
    answers["/api/auth/logout"] = [401, { error: "sign in first" }];
    await (await opened()).find(".signout").trigger("click");
    await flushPromises();
    expect(reload).toHaveBeenCalledOnce();
  });

  it("offers to sign in when the session ended before a new password", async () => {
    const menu = await opened();
    await menu.find(".accountmenu button").trigger("click");
    await menu.find("#pw-current").setValue("the old password");
    await menu.find("#pw-next").setValue("the new password");
    answers["/api/auth/password"] = [401, { error: "sign in first" }];
    await menu.find("form").trigger("submit");
    await flushPromises();
    expect(session.expired).toBe(true);
  });

  it("changes the password, and shows why it was refused", async () => {
    const menu = await opened();
    await menu.find(".accountmenu button").trigger("click");
    await menu.find("#pw-current").setValue("the old password");
    await menu.find("#pw-next").setValue("the new password");
    answers["/api/auth/password"] = [400, { error: "wrong password" }];
    await menu.find("form").trigger("submit");
    await flushPromises();
    expect(menu.find("[role=alert]").text()).toBe("wrong password");
    answers["/api/auth/password"] = [200, { user: anna }];
    await menu.find("form").trigger("submit");
    await flushPromises();
    expect(calls.at(-1)?.body).toEqual({ current: "the old password", password: "the new password" });
    expect(menu.find(".accountmenu").exists()).toBe(false);
  });

  it("offers no password to someone of the identity provider", async () => {
    session.user = { ...anna, external: true };
    expect((await opened()).find(".accountmenu").text()).not.toContain("Change password");
  });
});

describe("a session that ends in the administration", () => {
  it("keeps the keyboard in the sign-in form", async () => {
    store.adminOpen = true;
    const page = mount(App);
    // jsdom does not know `inert`: Vue writes it as text.
    const inert = (): string | undefined => page.find(".adminconsole").attributes("inert");
    expect(inert()).toBe("false");
    session.expired = true;
    await flushPromises();
    expect(page.find(".signin").exists()).toBe(true);
    expect(inert()).toBe("true");
  });
});

describe("someone without a project", () => {
  it("learns what to ask for, and can look again", async () => {
    store.projects = [];
    store.status = "No project";
    answers["/api/projects"] = [200, { multi_project_mode: true, default_id: "", projects: [] }];
    const page = mount(App);
    expect(page.find(".noproject main").text()).toContain("give them your login: anna");
    expect(page.find(".noproject main").text()).not.toContain("administer");
    session.user = { ...anna, server_admin: true };
    await flushPromises();
    expect(page.find(".noproject main").text()).toContain("You administer this server");
    await page.find(".noproject main button").trigger("click");
    await flushPromises();
    expect(calls.map((c) => c.url)).toEqual(["/api/projects"]);
  });

  it("can try again after an error", async () => {
    store.projects = [];
    store.status = "Loading error: HTTP 500";
    const page = mount(App);
    expect(page.find(".noproject main").text()).toContain("HTTP 500");
    expect(page.find(".noproject main button").exists()).toBe(true);
    session.unreachable = true;
    await flushPromises();
    await page.find(".unreachable button").trigger("click");
    expect(reload).toHaveBeenCalledOnce();
  });

  it("shows only the form to someone who is not signed in", () => {
    session.user = null;
    const page = mount(App);
    expect(page.find(".signin").exists()).toBe(true);
    expect(page.find("header").exists()).toBe(false);
  });
});
