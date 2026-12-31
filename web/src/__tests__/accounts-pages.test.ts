// @vitest-environment jsdom
/** Accounts, roles, journal and tokens in the administration. */
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import AdminConsole from "../admin/AdminConsole.vue";
import type { AccountDto, GrantDto, JournalRowDto, Role, TokenDto } from "../api";
import { once } from "../admin/attempt";
import { admin } from "../admin/settings";
import { session } from "../session";
import { administers, openAdmin, store } from "../store";

const anna = { login: "anna", name: "Anna Ames", server_admin: true, external: false };
let people: AccountDto[];
let grants: Record<string, GrantDto[]>;
let tokens: TokenDto[];
let journal: JournalRowDto[];
let refused: string;
let broken: number | null;
/** While set, the answers to the requests it accepts wait for `release`. */
let held: ((method: string, url: string) => boolean) | null;
let release: (() => void)[] = [];
const calls: { method: string; url: string; body: unknown }[] = [];

function answer(method: string, url: string, body: Record<string, unknown>): unknown {
  const at = new URL(url, "http://server");
  const [, , area, kind, login = "", what] = at.pathname.split("/");
  if (area === "projects") return { multi_project_mode: true, default_id: "brakes", projects: store.projects };
  if (kind === "users") {
    if (method === "GET") return { rows: people };
    if (method === "POST") {
      if (!what) people.push({ login: String(body.login), name: String(body.name), server_admin: !!body.server_admin, external: false, active: true, invited: true });
      return { login: login || body.login, invitation: "s3cret" };
    }
    Object.assign(people.find((p) => p.login === decodeURIComponent(login)) ?? {}, body);
  } else if (kind === "roles") {
    const project = at.searchParams.get("project") ?? String(body.project);
    if (method === "GET") return { rows: grants[project] ?? [] };
    const others = (grants[project] ?? []).filter((g) => g.subject !== body.subject);
    grants[project] = body.role ? [...others, body as unknown as GrantDto] : others;
  } else if (kind === "tokens") {
    if (method === "GET") return { rows: tokens };
    if (method === "DELETE") tokens = tokens.filter((t) => String(t.id) !== login);
    else {
      tokens.push({ id: 7, name: String(body.name), project: String(body.project), role: body.role as Role, expires_at: new Date(2027, 2, 1).getTime() });
      return { token: "tgp_once" };
    }
  } else if (login === "verification") return { entries: journal.length, last_hash: "ab12", broken_at: broken };
  else if (kind === "journal") {
    const before = Number(at.searchParams.get("before") ?? Infinity);
    const actor = at.searchParams.get("actor");
    return { rows: journal.filter((r) => r.seq < before && (!actor || r.actor === actor)).slice(0, 100) };
  }
  return { ok: true };
}

let app: VueWrapper;
enableAutoUnmount(afterEach);
beforeEach(() => {
  people = [
    { ...anna, active: true, invited: false },
    { login: "bo", name: "Bo", server_admin: false, external: false, active: true, invited: true },
    { login: "cy", name: "", server_admin: false, external: true, active: true, invited: false },
  ];
  grants = { brakes: [{ kind: "user", subject: "bo", project: "brakes", role: "reader" }, { kind: "group", subject: "testers", project: "brakes", role: "author" }] };
  tokens = [];
  journal = [{ seq: 1, at: 0, actor: "anna", action: "sign-in", project: "", target: "", outcome: "ok" }];
  refused = "";
  broken = null;
  calls.length = 0;
  held = null;
  release = [];
  Object.assign(once, { invitation: null, token: "" });
  vi.stubGlobal("confirm", vi.fn(() => true));
  vi.stubGlobal("fetch", vi.fn(async (url: string, init?: RequestInit) => {
    const method = init?.method ?? "GET";
    const body = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : {};
    if (method !== "GET") calls.push({ method, url, body });
    if (refused && method !== "GET") return new Response(JSON.stringify({ error: refused }), { status: 400 });
    const reply = JSON.stringify(answer(method, url, body));
    if (held?.(method, url)) await new Promise<void>((done) => release.push(done));
    return new Response(reply, { status: 200 });
  }));
  Object.assign(session, { accounts: true, provider: false, user: { ...anna }, expired: false });
  Object.assign(store, { projects: [{ id: "brakes", name: "Brakes", role: "reviewer" }, { id: "doors", name: "Doors", role: "admin" }], projectId: "brakes", multiProjectMode: true, boot: { project: { name: "Brakes" }, docs: [] }, adminOpen: true });
});

async function open(page: string): Promise<void> {
  openAdmin(page);
  app = mount(AdminConsole, { attachTo: document.body });
  await flushPromises();
}
async function click(selector: string): Promise<void> {
  await app.get(selector).trigger("click");
  await flushPromises();
}
async function submit(selector: string): Promise<void> {
  await app.get(selector).trigger("submit");
  await flushPromises();
}
const menu = (): string[] => app.findAll(".adminpage").map((e) => e.text());

describe("what each person finds in the administration", () => {
  it("shows the server to its administrators, and the project to those of the project", async () => {
    await open("general");
    expect(menu()).toEqual(["Projects", "People", "Roles", "Journal", "My access tokens"]);
    expect(app.get("h1").text()).toBe("Projects");
    session.user = { ...anna, server_admin: false };
    await flushPromises();
    expect(menu()).toEqual(["Roles", "My access tokens"]);
    expect(administers()).toBe(false);
    store.projectId = "doors";
    await flushPromises();
    expect(menu()).toEqual(["General", "Item types", "Life cycle", "Links", "Documents and PDF", "Roles", "My access tokens", "Server"]);
    expect(administers()).toBe(true);
  });

  it("has nothing about accounts on a server without them", async () => {
    Object.assign(session, { accounts: false, user: null });
    store.projects = [{ id: "brakes", name: "Brakes" }];
    await open("people");
    expect(menu()).toEqual(["General", "Item types", "Life cycle", "Links", "Documents and PDF", "Projects", "Server"]);
  });
});

describe("people", () => {
  beforeEach(() => open("people"));

  it("invites someone, and shows the link once", async () => {
    await app.get(".personname").setValue("Dee");
    await app.get(".personlogin").setValue(" dee ");
    await submit("main form");
    expect(calls).toEqual([{ method: "POST", url: "/api/admin/users", body: { login: "dee", name: "Dee", server_admin: false } }]);
    expect((app.get(".secretvalue").element as HTMLInputElement).value).toMatch(/\/#invite=s3cret$/);
    expect(app.get("[data-login=dee] .personstate").text()).toBe("Has not signed in yet");
    await click(".closesecret");
    expect(app.find(".secret").exists()).toBe(false);
  });

  it("copies the link, or says nothing when the browser has no clipboard", async () => {
    await click("[data-login=bo] > button");
    await click(".invite");
    await click(".copysecret");
    expect(app.get(".copysecret").text()).toBe("Copy");
    const writeText = vi.fn(async () => {});
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    await click(".copysecret");
    expect(app.get(".copysecret").text()).toBe("Copied");
    expect(writeText).toHaveBeenCalledOnce();
    vi.unstubAllGlobals();
  });

  it("blocks after a question, and lets in again", async () => {
    await click("[data-login=bo] > button");
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await click(".block");
    expect(calls).toEqual([]);
    await click(".block");
    expect(app.get("[data-login=bo] .personstate").text()).toBe("Blocked");
    await click(".block");
    await click(".makeadmin");
    await click(".endsessions");
    expect(calls.map((c) => [c.method, c.url, c.body])).toEqual([
      ["PATCH", "/api/admin/users/bo", { active: false }],
      ["PATCH", "/api/admin/users/bo", { active: true }],
      ["PATCH", "/api/admin/users/bo", { server_admin: true }],
      ["DELETE", "/api/admin/users/bo/sessions", {}],
    ]);
  });

  it("keeps people from shutting themselves out, and says what the server refused", async () => {
    await click("[data-login=anna] > button");
    expect(app.get(".block").attributes("disabled")).toBeDefined();
    expect(app.get(".makeadmin").attributes("disabled")).toBeDefined();
    await click("[data-login=cy] > button");
    expect(app.find(".invite").exists()).toBe(false);
    refused = "this login is taken";
    await app.get(".personlogin").setValue("bo");
    await submit("main form");
    expect(app.get("[role=alert]").text()).toBe("this login is taken");
  });
});

describe("roles", () => {
  it("changes, gives and takes back a role", async () => {
    await open("roles");
    expect(app.findAll(".roletable tbody strong").map((e) => e.text())).toEqual(["Bo", "testers"]);
    await app.get("[data-subject=bo] .grantrole").setValue("reviewer");
    await flushPromises();
    await app.get(".grantkind").setValue("group");
    await app.get(".grantsubject").setValue("pilots");
    await app.get(".newrole").setValue("reader");
    await app.get(".addrole").element.closest("form")?.dispatchEvent(new Event("submit"));
    await flushPromises();
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await click("[data-subject=testers] .takeback");
    await click("[data-subject=testers] .takeback");
    expect(calls.map((c) => c.body)).toEqual([
      { project: "brakes", kind: "user", subject: "bo", role: "reviewer" },
      { project: "brakes", kind: "group", subject: "pilots", role: "reader" },
      { project: "brakes", kind: "group", subject: "testers", role: null },
    ]);
    expect(app.findAll("[data-subject]").map((e) => e.attributes("data-subject"))).toEqual(["bo", "pilots"]);
  });

  it("opens a project by its folder, for an administrator of the server only", async () => {
    store.projects = [];
    store.projectId = "";
    await open("roles");
    expect(app.find(".roletable").exists()).toBe(false);
    await app.get(".otherproject").setValue("engines");
    await submit("main form");
    expect(app.get(".roletable").text()).toContain("Nobody has a role in “engines” yet");
    app.unmount();
    session.user = { ...anna, server_admin: false };
    store.projects = [{ id: "brakes", name: "Brakes", role: "author" }, { id: "doors", name: "Doors", role: "admin" }];
    store.projectId = "brakes";
    await open("roles");
    expect(app.find(".otherproject").exists()).toBe(false);
    expect(app.findAll(".roleproject option").map((o) => o.text())).toEqual(["Doors"]);
  });

  it("shows the role that is still in force after a refusal", async () => {
    await open("roles");
    refused = "unknown account";
    await app.get("[data-subject=bo] .grantrole").setValue("admin");
    await flushPromises();
    expect(app.get("[role=alert]").text()).toBe("unknown account");
    expect((app.get("[data-subject=bo] .grantrole").element as HTMLSelectElement).value).toBe("reader");
  });
});

describe("journal", () => {
  it("reads page after page, with the same question", async () => {
    journal = Array.from({ length: 130 }, (_, i) => ({ seq: 130 - i, at: 0, actor: i % 2 ? "bo" : "anna", action: "PUT /api/schema", project: "brakes", target: "", outcome: ["ok", "200", "refused", "409"][i % 4] ?? "" }));
    await open("journal");
    expect(app.findAll(".journal tbody tr").length).toBe(100);
    expect(app.findAll(".journal tbody tr").slice(0, 4).map((r) => r.findAll("td")[5]?.text())).toEqual(["Done", "Done", "Refused", "Failed (409)"]);
    await click(".older");
    expect(app.findAll(".journal tbody tr").length).toBe(130);
    expect(app.find(".older").exists()).toBe(false);
    await app.get(".journalactor").setValue("bo");
    await submit("main form");
    expect(app.findAll(".journal tbody tr").length).toBe(65);
    expect(app.get(".journalcsv").attributes("href")).toBe("/api/admin/journal.csv?actor=bo");
  });

  it("says whether an entry was altered", async () => {
    await open("journal");
    await click(".verify");
    expect(app.get(".verdict").text()).toContain("1 entry, each one follows");
    expect(app.get(".verdict").text()).toContain("ab12");
    broken = 1;
    await click(".verify");
    expect(app.get(".verdict").text()).toContain("Entry 1 does not follow");
  });
});

describe("access tokens", () => {
  it("proposes a project to someone who was just given their first role", async () => {
    store.projectId = "";
    await open("tokens");
    expect((app.get(".tokenproject").element as HTMLSelectElement).value).toBe("brakes");
  });

  it("tells people of an identity provider how long the role of a group lasts", async () => {
    await open("tokens");
    expect(app.find(".groupnote").exists()).toBe(false);
    session.provider = true;
    await flushPromises();
    expect(app.get(".groupnote").text()).toContain("7 days after your last sign-in");
    session.provider = false;
  });

  it("creates one that does no more than the person, shows it once, and deletes it", async () => {
    await open("tokens");
    expect(app.findAll(".tokenrole option").map((o) => o.text())).toEqual(["Reader", "Author", "Reviewer"]);
    await app.get(".tokenproject").setValue("doors");
    await app.get(".tokenrole").setValue("admin");
    await app.get(".tokenproject").setValue("brakes");
    await app.get(".tokenname").setValue("Nightly export");
    await submit("main form");
    expect(calls[0]?.body).toEqual({ name: "Nightly export", project: "brakes", role: "reader", days: 90 });
    expect((app.get(".secretvalue").element as HTMLInputElement).value).toBe("tgp_once");
    expect(app.get(".tokenrow").text()).toContain("Reader in Brakes, until 1 Mar 2027");
    await click(".revoke");
    expect(app.find(".tokenrow").exists()).toBe(false);
  });
});

describe("an answer that takes its time", () => {
  const posts = (method: string): boolean => method === "POST" || method === "PUT";
  const answered = async (n = 0): Promise<void> => {
    release[n]?.();
    await flushPromises();
  };

  it("keeps what is typed meanwhile", async () => {
    held = posts;
    await open("people");
    await app.get(".personlogin").setValue("dee");
    await submit("main form");
    await app.get(".personlogin").setValue("eve");
    await answered();
    expect(app.get(".secret").text()).toContain("Link for dee");
    expect((app.get(".personlogin").element as HTMLInputElement).value).toBe("eve");
  });

  it("still shows a secret when another page was opened before it came", async () => {
    held = posts;
    await open("tokens");
    await app.get(".tokenname").setValue("Nightly export");
    await submit("main form");
    store.adminPage = "roles";
    await flushPromises();
    await answered();
    store.adminPage = "tokens";
    await flushPromises();
    expect((app.get(".secretvalue").element as HTMLInputElement).value).toBe("tgp_once");
    await click(".closesecret");
    expect(app.find(".secret").exists()).toBe(false);
  });

  it("shows the roles of the last question only", async () => {
    await open("roles");
    held = (_, url) => url.includes("project=brakes");
    await app.get(".roleproject").setValue("doors");
    await app.get(".roleproject").setValue("brakes");
    grants.brakes = [];
    await app.get(".roleproject").setValue("doors");
    await app.get(".roleproject").setValue("brakes");
    await answered(1);
    expect(app.find("[data-subject=bo]").exists()).toBe(false);
    await answered(0);
    expect(app.get(".roletable").text()).toContain("Nobody has a role");
  });
});

describe("an error without anything left to apply", () => {
  it("is shown, and the settings can be read again", async () => {
    await open("tokens");
    const nothing = { name: "", accent: "", schema: { types: [], links: [], branding: {} }, workflow: {}, own: {}, templates: {} };
    Object.assign(admin, { former: nothing, draft: structuredClone(nothing), error: "Everything was saved, but…" });
    await flushPromises();
    expect(app.get(".readerror").text()).toContain("Everything was saved");
    await click(".readagain");
    expect(admin.error).not.toContain("Everything was saved");
    Object.assign(admin, { former: null, draft: null, error: "" });
  });
});
