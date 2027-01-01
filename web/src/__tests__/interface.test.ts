// @vitest-environment jsdom
/** The interface as a person uses it: the whole application, in front of a
 * small server kept in memory. */
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App.vue";
import { boot, store } from "../store";

const attr = (id: string, label: string) => ({ id, label, type: "text", options: [], target: "", required: false, default: "", help: "", column: false });
const type = (id: string, label: string, prefix: string, ...attrs: unknown[]) => ({ id, label, plural: "", prefix, color: "", icon: "", attrs, card: "" });
const item = (id: string, kind: string, title: string, status: string, doc: string, section: string, ...to: string[]) => ({
  id, uid: id, kind, title, status, doc, section, revision: 1, owner: "", context: "", body_md: `Text of ${title}.`, links: to.map((t) => ({ rel: "verified_by", to: t })), attrs: {},
});

function newServer() {
  return {
    projects: [{ id: "brakes", name: "Brakes", default: true }, { id: "plant", name: "Plant" }],
    settings: { name: "Brakes", key: "BRK", accent: "blue", accents: ["blue", "green", "plum", "slate"], version: "0.2.0" },
    schema: {
      types: [type("requirement", "Requirement", "REQ", attr("priority", "Priority")), type("testcase", "Test case", "TC")],
      links: [{ id: "verified_by", label: "Verified by", inverse: "", from: ["requirement"], to: ["testcase"], cardinality: "many", help: "", required_from: [] }],
      branding: { header_left: "", header_center: "", header_right: "", footer_left: "", footer_center: "", footer_right: "", paper: "a4", logo: "", accent: "#0e4d5c", draft_banner: "DRAFT" },
      counts: { requirement: 2, testcase: 1 },
    },
    workflow: { default: { draft: ["in_review"], in_review: ["draft", "approved"], approved: ["draft"] }, types: { requirement: { own: false, map: {} } } } as Record<string, unknown>,
    items: [
      item("REQ-1", "requirement", "Stop within 35 m", "draft", "SRS", "1. Braking", "TC-1"),
      item("REQ-2", "requirement", "Warn the driver", "in_review", "SRS", "2. Warning"),
      item("TC-1", "testcase", "Braking distance", "approved", "STP", "1. Tests"),
    ],
    doctree: { nodes: [] as unknown[] },
    baselines: [{ name: "rev-a" }],
    trash: [{ kind: "item", id: "REQ-9", title: "Old one", label: "" }],
    /** Rows of one answer, at most. */
    page: 200,
    /** Every write: method, path, body. */
    writes: [] as [string, string, unknown][],
    /** Path whose next write fails. */
    refuse: "",
  };
}
let server = newServer();

/** The answer of the server: the links are followed in both directions. */
function linked(q: URLSearchParams): unknown {
  const others = (q.get("others") ?? "").split(",");
  const rows = server.items.filter((i) => i.kind === q.get("kind")).map((i) => ({
    ...i,
    linked: server.items.filter((o) => others.includes(o.kind) && (i.links.some((l) => l.to === o.id) || o.links.some((l) => l.to === i.id))),
  }));
  const gaps = rows.filter((r) => others.some((k) => !r.linked.some((o) => o.kind === k)));
  const matching = q.get("missing") ? gaps : rows;
  const from = Number(q.get("offset"));
  return { total: matching.length, missing: gaps.length, items: matching.slice(from, from + Math.min(server.page, Number(q.get("limit")))) };
}

function answer(method: string, path: string, body: Record<string, unknown>): unknown {
  const s = server;
  const [route = "", query = ""] = path.split("?");
  if (method !== "GET") {
    s.writes.push([method, route, body]);
    if (s.refuse && route.startsWith(s.refuse)) return null;
    if (route === "/settings") Object.assign(s.settings, body);
    if (route === "/schema") Object.assign(s.schema, body);
    if (route === "/workflow") s.workflow = { default: body.default, types: Object.fromEntries(Object.entries(body.types as Record<string, unknown>).map(([k, map]) => [k, { own: !!map, map: map ?? {} }])) };
    if (route === "/doctree") s.doctree = body as typeof s.doctree;
    if (route === "/baselines") s.baselines.push({ name: String(body.name) });
    if (route === "/trash/restore") s.trash = [];
    if (route === "/trash") s.trash.push({ kind: String(body.kind), id: String(body.id), title: "", label: "" });
    if (method === "DELETE" && route === "/projects") s.projects = s.projects.filter((p) => query !== `id=${p.id}`);
    if (route === "/item") {
      s.items.push(item("REQ-3", String(body.kind), String(body.title), "draft", String(body.doc), "3. New"));
      return { id: "REQ-3" };
    }
    return { ok: true };
  }
  const docs = [
    { id: "SRS", title: "Requirements", kinds: ["requirement"] },
    { id: "STP", title: "Test plan", kinds: ["testcase"] },
    { id: "TRC", title: "Matrix", synthetic: true },
  ];
  const doc = /^\/doc\/(\w+)$/.exec(route)?.[1];
  if (doc) {
    const mine = s.items.filter((i) => i.doc === doc);
    const sections = [...new Set(mine.map((i) => i.section))].map((name) => ({ name, items: mine.filter((i) => i.section === name) }));
    return { doc: docs.find((d) => d.id === doc), sections };
  }
  const one = /^\/item\/([\w-]+)$/.exec(route)?.[1];
  if (one) return s.items.find((i) => i.id === one);
  if (route.startsWith("/docspec/")) return { spec: { template: "specification" } };
  const count = (key: "kind" | "status") => Object.fromEntries([...new Set(s.items.map((i) => i[key]))].map((v) => [v, s.items.filter((i) => i[key] === v).length]));
  const routes: Record<string, unknown> = {
    "/projects": { multi_project_mode: true, default_id: "brakes", projects: s.projects },
    "/bootstrap": {
      project: { name: s.settings.name, key: "BRK", accent: s.settings.accent }, kinds: s.schema.types.map((t) => ({ kind: t.id, label: t.label, prefix: t.prefix })),
      statuses: ["draft", "in_review", "approved"], workflow: s.workflow.default, docs, attr_keys: [], total: s.items.length, kind_counts: count("kind"), by_status: count("status"),
    },
    "/items": { items: s.items, total: s.items.length },
    "/trace/linked": linked(new URLSearchParams(query)),
    "/linkrels": { rows: s.schema.links.map((l) => ({ rel: l.id, label: l.label, from: l.from[0], to: l.to[0] })), total: s.schema.links.length },
    "/doctree": s.doctree,
    "/baselines": { rows: s.baselines },
    "/trash": { items: s.trash },
    "/settings": s.settings,
    "/schema": s.schema,
    "/workflow": s.workflow,
    "/doctypes": { types: [{ id: "spec", label: "Specification", template: "specification" }, { id: "report", label: "Test report", template: "report" }], templates: [] },
    "/trace/analysis": { cycles: 0, orphans: 1 },
    "/search": { rows: s.items.filter((i) => i.title.toLowerCase().includes(decodeURIComponent(query.slice(2)).toLowerCase())).map((i) => ({ id: i.id, title: i.title, snippet: "" })) },
    "/comments": { threads: [] },
    "/links/state": { rows: [] },
    "/history": { id: "", fields: {}, revisions: [] },
  };
  return routes[route];
}

let app: VueWrapper;
enableAutoUnmount(afterEach);

/** The answers of the server arrive one after the other. */
async function settle(): Promise<void> {
  for (let i = 0; i < 12; i++) await flushPromises();
}
const click = async (selector: string, text = ""): Promise<void> => {
  const found = app.findAll(selector).find((e) => e.text().includes(text));
  if (!found) throw new Error(`nothing to click: ${selector} ${text}`);
  await found.trigger("click");
  await settle();
};
const key = async (init: KeyboardEventInit): Promise<void> => {
  window.dispatchEvent(new KeyboardEvent("keydown", init));
  await settle();
};
const texts = (selector: string): string[] => app.findAll(selector).map((e) => e.text());
const written = (route: string): unknown[] => server.writes.filter((w) => w[1] === route).map((w) => w[2]);

const scrolled = vi.fn();
beforeEach(async () => {
  server = newServer();
  localStorage.clear();
  scrolled.mockClear();
  Element.prototype.scrollIntoView = scrolled;
  vi.stubGlobal("CSS", { escape: (s: string) => s });
  vi.stubGlobal("innerWidth", 1440);
  vi.stubGlobal("confirm", vi.fn(() => true));
  vi.stubGlobal("prompt", vi.fn(() => ""));
  vi.stubGlobal("fetch", vi.fn(async (url: string, init?: RequestInit) => {
    const path = String(url).replace(/^\/api(\/p\/\w+)?/, "");
    const raw = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : {};
    const found = answer(init?.method ?? "GET", path, raw);
    return found === null ? new Response('{"error":"refused by the server"}', { status: 409 }) : new Response(JSON.stringify(found ?? {}), { status: 200 });
  }));
  Object.assign(store, { view: "document", gridScope: "doc", kindFilter: "", statusFilter: "", docId: "", selectedId: null, pending: [], adminOpen: false, searchOpen: false, helpOpen: false, leftOpen: true, rightOpen: true, projectModalOpen: false });
  store.split.open = false;
  app = mount(App, { attachTo: document.body, global: { stubs: { "revo-grid": true } } });
  await boot("brakes");
  await settle();
});

describe("navigation", () => {
  it("shows the outline of the document, and goes to a part of it", async () => {
    expect(texts(".outline-section")).toEqual(["1. Braking", "2. Warning"]);
    await click(".outline-item", "Warn");
    expect(store.selectedId).toBe("REQ-2");
    expect(app.find('.outline-item[class*="font-medium"]').text()).toBe("Warn the driver");
    scrolled.mockClear();
    await click(".outline-section", "2.");
    expect(scrolled).toHaveBeenCalled();
  });

  it("leads to the four places", async () => {
    await click(".place", "Home");
    expect(app.find("h1").text()).toBe("What would you like to do?");
    expect(app.find(".docbar").exists()).toBe(false);
    expect(texts(".waiting")).toEqual(["Items still in draft 1", "Items waiting for a review 1"]);
    await click(".waiting", "review");
    expect([store.view, store.gridScope, store.statusFilter]).toEqual(["grid", "all", "in_review"]);
    expect(app.find('.place[aria-current="page"]').text()).toBe("All items");
    // The list of everything is no document: nothing to choose nor to export.
    expect(app.find(".docselect").exists()).toBe(false);
    await click(".place", "All items");
    expect(store.statusFilter).toBe("");
    await click(".place", "Documents");
    expect([store.view, store.gridScope]).toEqual(["document", "doc"]);
  });

  it("goes on from the home page", async () => {
    await click(".place", "Home");
    await click(".kindrow", "Test case");
    expect(store.kindFilter).toBe("testcase");
    await click(".place", "Home");
    await click("main button", "Test plan");
    expect([store.docId, store.view]).toEqual(["STP", "document"]);
    await click(".place", "Home");
    await click(".resume");
    expect([store.docId, store.view]).toEqual(["STP", "document"]);
    await click(".place", "Home");
    await click("main button", "not covered");
    expect(store.view).toBe("trace");
  });

  it("says in words what has no link yet", async () => {
    await click(".place", "Traceability");
    expect(app.find(".trace-sum").text()).toBe("No circular link, 1 item without any link");
    expect(texts(".tracetable tbody tr")).toHaveLength(2);
    await app.find(".onlymissing").setValue(true);
    await settle();
    expect(texts(".tracetable tbody tr")).toEqual([expect.stringMatching(/Warn the driver.*None yet/)]);
    await settle();
    expect(app.find(".tracetable").text()).toContain("Warn");
    await app.find(".tracekind").setValue("testcase");
    await settle();
    expect(app.find(".tracetable").text()).toContain("Requirement");
    await app.find(".onlymissing").setValue(false);
    await settle();
    await click(".tracetable button", "Stop within");
    expect([store.view, store.docId, store.selectedId]).toEqual(["document", "SRS", "REQ-1"]);
  });

  it("reads the traceability by pages, and says when it cannot", async () => {
    server.page = 1;
    await click(".place", "Traceability");
    expect(app.find(".tracemore").text()).toBe("Show 1 more of 2");
    await click(".tracemore");
    expect(texts(".tracetable tbody tr")).toHaveLength(2);
    expect(app.find(".tracemore").exists()).toBe(false);
    vi.stubGlobal("fetch", async () => new Response('{"error":"index busy"}', { status: 500 }));
    await app.find(".onlymissing").setValue(true);
    await settle();
    expect(app.find('main [role="alert"]').text()).toContain("index busy");
    // The rows of the former question are gone: nothing can be added to them.
    expect(texts(".tracetable tbody tr")).toEqual([]);
    expect(app.find(".tracemore").exists()).toBe(false);
  });

  it("closes the menu once a choice is made on a phone", async () => {
    vi.stubGlobal("innerWidth", 390);
    await click(".docrow", "Test plan");
    expect(store.docId).toBe("STP");
    expect(app.find(".oxyside").exists()).toBe(false);
    await click('header button[title="Menu"]');
    expect(app.find(".oxyside").exists()).toBe(true);
  });

  it("files a document in folders", async () => {
    await click(".addfolder");
    await app.find("input.folder-name").setValue("System");
    await app.find("input.folder-name").trigger("keydown", { key: "Enter" });
    await settle();
    await click(".wsadd");
    await app.find("input.folder-name").setValue("Tests");
    await app.find("input.folder-name").trigger("keydown", { key: "Enter" });
    await settle();
    const line = app.findAll(".docline").find((l) => l.text().includes("Test plan"));
    const select = line?.find("select.docmove");
    await select?.trigger("focus"); // its list is filled when it is about to be used
    const choice = select?.findAll("option").find((o) => o.text() === "System / Tests");
    await select?.setValue(choice?.attributes("value"));
    await settle();
    expect(app.findAll(".wsnode .docrow").map((d) => d.text())).toEqual(["Test plan"]);
    await click(".wsnode .docrow");
    expect(store.docId).toBe("STP");
    await app.find(".wsnode select.docmove").setValue("");
    await settle();
    expect(app.findAll(".wsnode .docrow")).toHaveLength(0);
    await click(".foldx");
    expect(JSON.stringify(server.doctree)).not.toContain("System");
  });

  it("freezes a version, and restores from the trash", async () => {
    await click(".baselines");
    await click(".addbaseline");
    expect(store.status).toBe("Baseline: give it a name");
    await app.find(".baseline-name").setValue("rev-b");
    await click(".addbaseline");
    expect(texts(".baseline-row")).toEqual(["rev-a", "rev-b"]);
    server.refuse = "/baselines";
    await app.find(".baseline-name").setValue("rev-c");
    await click(".addbaseline");
    expect(store.status).toContain("refused by the server");
    await click(".trashhead", "Trash (1)");
    await click(".trashrestore");
    expect(written("/trash/restore")).toEqual([{ kind: "item", id: "REQ-9" }]);
    await click(".doctrash");
    expect(written("/trash")).toEqual([{ kind: "doc", id: "SRS" }]);
  });
});

describe("search", () => {
  beforeEach(() => vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] }));
  afterEach(() => vi.useRealTimers());

  const search = async (words: string): Promise<void> => {
    await key({ key: "k", ctrlKey: true });
    await app.find(".palette input").setValue(words);
    await vi.advanceTimersByTimeAsync(200);
    await settle();
  };

  it("finds an item by its words, and goes to it with the keyboard", async () => {
    await search("braking");
    expect(texts(".searchhit")).toEqual([expect.stringContaining("Braking distance")]);
    await app.find(".palette input").trigger("keydown", { key: "ArrowDown" });
    await app.find(".palette input").trigger("keydown", { key: "ArrowUp" });
    await app.find(".palette input").trigger("keydown", { key: "Enter" });
    await settle();
    expect([store.searchOpen, store.docId, store.selectedId]).toEqual([false, "STP", "TC-1"]);
  });

  it("finds documents and places, and says when nothing matches", async () => {
    await search("test plan");
    await click('[role="option"]', "Test plan");
    expect(store.docId).toBe("STP");
    await search("traceab");
    await click('[role="option"]', "Traceability");
    expect(store.view).toBe("trace");
    await search("zzz");
    expect(app.find(".nohit").text()).toContain("zzz");
    await app.find(".palette input").setValue("");
    expect(app.find(".nohit").exists()).toBe(false);
    await app.find(".palette input").trigger("keydown", { key: "Escape" });
    expect(app.find(".palette").exists()).toBe(false);
  });
});

describe("document bar and top bar", () => {
  it("creates an item and a section", async () => {
    await click(".additem");
    await click(".objsubmit");
    expect(store.status).toBe("Create: enter a title");
    await app.find(".objtitle").setValue("Stay on the road");
    await click(".objsubmit");
    expect(store.selectedId).toBe("REQ-3");
    expect(app.find(".objmenu").exists()).toBe(false);
    expect(texts(".outline-item")).toContain("Stay on the road");
    await click(".addsection");
    await click(".secsubmit");
    expect(store.status).toBe("Section: enter a name");
    server.refuse = "/item";
    await app.find(".secname").setValue("4. Limits");
    await click(".secsubmit");
    expect(store.status).toContain("Cannot create section");
    await click(".additem");
    await app.find(".objtitle").setValue("Refused");
    await click(".objsubmit");
    expect(store.status).toContain("Cannot create: HTTP 409");
  });

  it("changes document, view and layout", async () => {
    await app.find(".docselect").setValue("STP");
    await settle();
    expect(store.docId).toBe("STP");
    for (const [label, view] of [["Table", "grid"], ["Diagram", "diagram"], ["Text", "document"]] as const) {
      await click('.docbar [role="group"] button', label);
      expect(store.view).toBe(view);
    }
    await click(".righttoggle");
    expect(store.rightOpen).toBe(false);
    await key({ key: "s", altKey: true });
    expect(app.find(".righttoggle").exists()).toBe(false);
    await click(".splittoggle");
    expect(store.split.open).toBe(false);
    // The matrix is made from the other documents: nothing to add to it.
    await app.find(".docselect").setValue("TRC");
    await settle();
    expect(app.find(".additem").exists()).toBe(false);
  });

  it("opens one menu at a time, and closes it on a click elsewhere", async () => {
    await click(".exportmenu");
    await click(".additem");
    expect(app.findAll(".docbar .shadow-lg")).toHaveLength(1);
    await click("main");
    expect(app.findAll(".docbar .shadow-lg")).toHaveLength(0);
    await click(".exportmenu");
    await click(".menulink", "Changes between");
    expect(store.redlineOpen).toBe(true);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(store.redlineOpen).toBe(false);
    await click(".exportmenu");
    await click(".menulink", "Import");
    expect(store.importOpen).toBe(true);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(store.importOpen).toBe(false);
  });

  it("counts what is not saved, and drops it on request", async () => {
    expect(app.find(".savestate").text()).toBe("All changes saved");
    await click(".outline-item", "Warn");
    await app.find("aside .propin").setValue("Warn the driver early");
    await app.find("aside .propin").trigger("change");
    await settle();
    expect(app.find(".savestate").text()).toBe("1 unsaved change");
    const closing = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(closing);
    expect(closing.defaultPrevented).toBe(true);
    await click(".discard");
    expect(app.find(".savestate").text()).toBe("All changes saved");
  });

  it("explains itself", async () => {
    await click('button[aria-label="Help"]');
    expect(app.find(".help").text()).toContain("Getting around");
    await click('button[aria-label="Close the help"]');
    expect(app.find(".help").exists()).toBe(false);
  });
});

describe("administration", () => {
  const page = (name: string): Promise<void> => click(".adminpage", name);
  const apply = (): Promise<void> => click(".applyadmin");
  beforeEach(() => click(".openadmin"));

  it("finds a setting by what it does", async () => {
    await app.find(".adminsearch").setValue("backup");
    expect(texts(".adminpage")).toEqual(["Server"]);
    await page("Server");
    expect(app.find(".serverfacts").text()).toContain("Version 0.2.0");
    await app.find(".adminsearch").setValue("zzz");
    expect(app.find("nav").text()).toContain("No setting has this name.");
  });

  it("changes the name and the colour of the project", async () => {
    await app.find(".setname").setValue("Safe brakes");
    await app.find("input[value=plum]").setValue(true);
    expect(app.find(".applybar").text()).toContain("2 changes to apply");
    expect(written("/settings")).toEqual([]);
    await apply();
    expect(written("/settings")).toEqual([{ name: "Safe brakes", accent: "plum" }]);
    expect(app.find(".applied").exists()).toBe(true);
    expect(document.documentElement.dataset.accent).toBe("plum");
    expect(store.projects.length).toBe(2);
  });

  it("asks before it leaves changes behind", async () => {
    await app.find(".setname").setValue("Other");
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await click(".leaveadmin");
    expect(store.adminOpen).toBe(true);
    await click(".canceladmin");
    await click(".leaveadmin");
    expect(store.adminOpen).toBe(false);
  });

  it("gives the keyboard back to the button once an icon is chosen", async () => {
    await page("Item types");
    await app.find("[data-type=requirement] button").trigger("click");
    for (const leave of [() => click(".iconclose"), () => click(".iconchoice"), () => app.find(".iconpicker").trigger("keydown", { key: "Escape" })]) {
      await click(".chooseicon");
      expect(document.activeElement?.className).toContain("iconsearch");
      await leave();
      await flushPromises();
      expect(app.find(".iconpicker").exists()).toBe(false);
      expect(document.activeElement?.className).toContain("chooseicon");
    }
  });

  it("adds a type, a field and a link", async () => {
    await page("Item types");
    await app.find(".newtypelabel").setValue("Safety goal");
    await app.find(".newtypeprefix").setValue("REQ");
    await app.findAll("form").at(-1)?.trigger("submit");
    expect(app.find('[role="alert"]').text()).toBe("“Requirement” already uses this prefix.");
    await app.find(".newtypeprefix").setValue("sg");
    await app.findAll("form").at(-1)?.trigger("submit");
    const added = app.find('[data-type="safety_goal"]');
    await added.find("form").trigger("submit");
    expect(added.find('[role="alert"]').text()).toBe("Give the field a name.");
    await added.find(".fieldlabel").setValue("Level");
    await added.find(".fieldtype").setValue("enum");
    await added.find("form").trigger("submit");
    expect(added.find('[role="alert"]').text()).toContain("separated by commas");
    await added.find(".fieldoptions").setValue("low, high,");
    await added.find("form").trigger("submit");
    await added.find(".attrrequired").setValue(true);

    await page("Links");
    await app.find("form").trigger("submit");
    expect(app.find('[role="alert"]').text()).toBe("Give the link a name.");
    await app.find(".newlinklabel").setValue("Refined by");
    await app.find("form").trigger("submit");
    expect(app.find('[role="alert"]').text()).toBe("Choose the types at both ends.");
    await app.find(".newlinkfrom").setValue("safety_goal");
    await app.find(".newlinkto").setValue("requirement");
    await app.find("form").trigger("submit");
    expect(texts(".linktable tbody tr")).toHaveLength(2);
    await apply();

    const [schema] = written("/schema") as [typeof server.schema];
    expect(schema.types.at(-1)).toMatchObject({ id: "safety_goal", prefix: "SG", attrs: [{ id: "level", type: "enum", options: ["low", "high"], required: true }] });
    expect(schema.links.at(-1)).toMatchObject({ id: "refined_by", from: ["safety_goal"], to: ["requirement"] });
    expect(store.linkRels.at(-1)).toEqual({ rel: "refined_by", label: "Refined by", from: "safety_goal", to: "requirement" });
    expect(written("/settings")).toEqual([]);
  });

  it("takes back a new type, field or link before it is applied", async () => {
    await page("Links");
    await app.find(".newlinklabel").setValue("Refined by");
    await app.find(".newlinkfrom").setValue("requirement");
    await app.find(".newlinkto").setValue("requirement");
    await app.find("form").trigger("submit");
    await click(".linktable button", "Remove");
    await page("Item types");
    await click('[data-type="requirement"] > button');
    await app.find(".fieldlabel").setValue("Origin");
    await app.find('[data-type="requirement"] form').trigger("submit");
    await click('[data-type="requirement"] td button', "Remove");
    await app.find(".newtypelabel").setValue("Safety goal");
    await app.find(".newtypeprefix").setValue("SG");
    await app.findAll("form").at(-1)?.trigger("submit");
    await click('[data-type="safety_goal"] button', "Remove this new type");
    expect(app.find(".applybar").exists()).toBe(false);
  });

  it("changes the life cycle of one type only", async () => {
    await page("Life cycle");
    const box = (name: string) => app.find(`input[aria-label="${name}"]`);
    await box("Draft to Approved").setValue(true);
    await box("Draft to Approved").setValue(false);
    expect(app.find(".applybar").exists()).toBe(false);
    await app.find(".flowkind").setValue("requirement");
    expect(box("Draft to Approved").attributes("disabled")).toBeDefined();
    await app.find(".flowown").setValue(true);
    await box("Draft to Approved").setValue(true);
    await apply();
    expect(written("/workflow")).toEqual([
      { default: { draft: ["in_review"], in_review: ["draft", "approved"], approved: ["draft"] }, types: { requirement: { draft: ["in_review", "approved"], in_review: ["draft", "approved"], approved: ["draft"] } } },
    ]);
    await app.find(".flowown").setValue(false);
    await apply();
    expect(written("/workflow").at(-1)).toMatchObject({ types: { requirement: null } });
  });

  it("changes the template of a document and the PDF layout", async () => {
    await page("Documents and PDF");
    expect(texts(".doctable tbody tr")[2]).toContain("Made from the other documents");
    await app.find(".doctemplate").setValue("report");
    await app.find(".zone-footer_center").setValue("Internal");
    expect(app.find(".applybar").text()).toContain("SRS: PDF template “report”");
    await apply();
    expect(written("/docspec/SRS")).toEqual([{ id: "SRS", template: "report" }]);
    expect(written("/schema")).toMatchObject([{ branding: { footer_center: "Internal" } }]);
  });

  it("says what was not saved", async () => {
    await app.find(".setname").setValue("Other");
    server.refuse = "/settings";
    await apply();
    expect(app.find(".refusal").text()).toBe("Not everything was saved: refused by the server");
  });

  it("creates a project only once the changes are settled", async () => {
    await app.find(".setname").setValue("Other");
    await page("Projects");
    await click(".newproject");
    expect(app.find('[role="alert"]').text()).toBe("Apply or cancel your changes first.");
    await click(".canceladmin");
    await click(".newproject");
    expect([store.adminOpen, store.projectModalOpen]).toEqual([false, true]);
  });

  it("deletes a project only when its identifier is typed", async () => {
    await page("Projects");
    await click(".delproject");
    expect(store.projects).toHaveLength(2);
    vi.mocked(window.prompt).mockReturnValue("plant");
    await click(".projectline:last-child .delproject");
    expect(texts(".projectline")).toEqual(["Brakesbrakes, open"]);
  });
});
