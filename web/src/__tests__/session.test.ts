// @vitest-environment jsdom
/** Signing in, and what each role sees. */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { api, routing } from "../api";
import { session, signInNeeded, startSession, welcome } from "../session";
import { boot, can, editField, saveNow, store } from "../store";
import SignIn from "../components/SignIn.vue";

const anna = { login: "anna", name: "Anna A.", server_admin: false, external: false };
let answers: Record<string, [number, unknown]>;
const calls: { url: string; body: unknown }[] = [];

beforeEach(() => {
  answers = {};
  calls.length = 0;
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    calls.push({ url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    const [status, body] = answers[url] ?? [404, { error: "not found" }];
    return new Response(JSON.stringify(body), { status });
  });
  Object.assign(session, { accounts: false, provider: false, user: null, expired: false, invitation: "", error: "" });
  store.projects = [];
  store.projectId = "";
  history.replaceState(null, "", "/");
});

describe("start", () => {
  it("asks for nothing on a server without accounts", async () => {
    answers["/api/auth/me"] = [200, { accounts: false }];
    expect(await startSession()).toBe(true);
    expect(signInNeeded()).toBe(false);
  });

  it("shows the form first, and loads nothing", async () => {
    answers["/api/auth/me"] = [200, { accounts: true, provider: true, user: null }];
    expect(await startSession()).toBe(false);
    expect(signInNeeded()).toBe(true);
    expect(mount(SignIn).find(".signin-provider").attributes("href")).toBe("/api/auth/oidc/start");
  });

  it("takes the invitation out of the address", async () => {
    answers["/api/auth/me"] = [200, { accounts: true, user: anna }];
    history.replaceState(null, "", "/#invite=s3cret");
    expect(await startSession()).toBe(false);
    expect(location.hash).toBe("");
    answers["/api/auth/invitation"] = [200, { user: anna }];
    const form = mount(SignIn);
    await form.find("#signin-password").setValue("a long password");
    await form.find("#signin-again").setValue("another password");
    await form.find("form").trigger("submit");
    expect(form.find(".signin-error").text()).toContain("differ");
    await form.find("#signin-again").setValue("a long password");
    await form.find("form").trigger("submit");
    await flushPromises();
    expect(calls.at(-1)?.body).toEqual({ invitation: "s3cret", password: "a long password" });
    expect(form.emitted("ready")).toHaveLength(1);
    expect(signInNeeded()).toBe(false);
  });

  it("says why the identity provider let nobody in", async () => {
    answers["/api/auth/me"] = [200, { accounts: true, provider: true, user: null }];
    history.replaceState(null, "", "/#sign-in-error=this%20account%20is%20blocked");
    await startSession();
    expect(mount(SignIn).find(".signin-error").text()).toBe("this account is blocked");
  });
});

describe("a session that ends", () => {
  it("keeps the edits for the same person only", async () => {
    Object.assign(session, { accounts: true, user: anna });
    answers["/api/items?limit=2000"] = [401, { error: "sign in first" }];
    await api.items().catch(() => null);
    expect(session.expired).toBe(true);
    const form = mount(SignIn);
    answers["/api/auth/login"] = [200, { user: anna }];
    await form.find("#signin-password").setValue("a long password");
    await form.find("form").trigger("submit");
    await flushPromises();
    expect(form.emitted("ready")).toBeUndefined();
    expect(signInNeeded()).toBe(false);

    session.expired = true;
    expect(welcome({ ...anna, login: "bob" })).toBe("restart");
  });

  it("shows a refusal of the server as it is written", async () => {
    session.accounts = true;
    answers["/api/auth/login"] = [401, { error: "wrong login or password" }];
    const form = mount(SignIn);
    await form.find("#signin-login").setValue("anna");
    await form.find("#signin-password").setValue("x");
    await form.find("form").trigger("submit");
    await flushPromises();
    expect(form.find(".signin-error").text()).toBe("wrong login or password");
    expect(session.expired).toBe(false);
  });
});

describe("roles", () => {
  it("lets everyone edit without accounts, and a reader only read", () => {
    store.projects = [{ id: "p", name: "P" }];
    store.projectId = "p";
    expect(can("admin")).toBe(true);
    store.projects = [{ id: "p", name: "P", role: "author" }];
    expect([can("reader"), can("author"), can("reviewer")]).toEqual([true, true, false]);

    store.projects = [{ id: "p", name: "P", role: "reader" }];
    store.items = [{ id: "R-1", uid: "", kind: "requirement", title: "T", status: "draft", revision: 1, owner: "", doc: "", section: "", context: "" }];
    store.pending = [];
    editField("R-1", "title", "Changed");
    expect(store.pending).toEqual([]);
  });

  it("waits for a project without failing", async () => {
    answers["/api/projects"] = [200, { multi_project_mode: true, default_id: "", projects: [] }];
    await boot();
    expect(store.status).toBe("No project");
    expect(calls.map((c) => c.url)).toEqual(["/api/projects"]);
  });
});

describe("saving after the session ended", () => {
  it("keeps every edit, as not yet sent", async () => {
    Object.assign(session, { accounts: true, user: anna });
    store.projects = [{ id: "p", name: "P", role: "author" }];
    store.projectId = "p";
    routing.projectId = "p";
    store.items = ["R-1", "R-2"].map((id) => ({ id, uid: "", kind: "requirement", title: "T", status: "draft", revision: 1, owner: "", doc: "", section: "", context: "" }));
    editField("R-1", "title", "One");
    editField("R-2", "title", "Two");
    answers["/api/p/p/item/R-1"] = [401, { error: "sign in first" }];
    expect(await saveNow()).toBe(false);
    expect(store.pending.map((e) => [e.id, e.refused])).toEqual([["R-1", undefined], ["R-2", undefined]]);
    expect(calls.map((c) => c.url)).toEqual(["/api/p/p/item/R-1"]);
    expect(session.expired).toBe(true);
  });
});
