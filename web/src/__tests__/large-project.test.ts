// @vitest-environment jsdom
/** The screens of a project that is too large to be shown whole. */
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { nextTick } from "vue";
import Palette from "../components/Palette.vue";
import PropertiesPanel from "../components/PropertiesPanel.vue";
import SidebarLeft from "../components/SidebarLeft.vue";
import DocumentView from "../views/DocumentView.vue";
import GridView from "../views/GridView.vue";
import { routing, type ItemDto } from "../api";
import { loadRows, openItem, store } from "../store";

const DOCS = 300;
const docId = (n: number): string => `DOC-${String(n).padStart(3, "0")}`;
const docs = Array.from({ length: DOCS }, (_, n) => ({ id: docId(n), title: `Document ${n}` }));

const item = (id: string, doc: string, extra: Partial<ItemDto> = {}): ItemDto => ({
  id, uid: `uid-${id}`, kind: "requirement", title: `title ${id}`, status: "draft", revision: 1, owner: "",
  doc, section: "Scope", context: "", links: [], attrs: {}, body_md: `body ${id}`, ...extra,
});
const all = [
  item("A1", docId(0), { links: [{ rel: "covers", to: "B1" }] }),
  item("A2", docId(0)),
  item("B1", docId(250)),
];

let asked: string[] = [];
/** Rows of one answer. */
let page = 2_000;

function answer(url: string): unknown {
  const u = new URL(url, "http://x");
  const path = u.pathname.replace("/api/", "");
  const last = path.split("/").pop() ?? "";
  if (path === "items") {
    const doc = u.searchParams.get("doc");
    const rows = all.filter((i) => !doc || i.doc === doc);
    return { total: rows.length, items: rows.slice(Number(u.searchParams.get("offset") ?? 0)).slice(0, page) };
  }
  if (path.startsWith("item/")) return all.find((i) => i.id === last);
  if (path.startsWith("doc/")) {
    return { id: last, title: last, sections: [{ name: "Scope", items: all.filter((i) => i.doc === last) }] };
  }
  if (path === "suggest") return { rows: [{ id: "B1", title: "title B1" }] };
  if (path === "trace/analysis") return { cycles: 2, orphans: 754_405 };
  return { rows: [], items: [] };
}

// The editor keeps a timer: it must not outlive the page of the test.
enableAutoUnmount(afterEach);
afterEach(() => vi.unstubAllGlobals());

beforeEach(async () => {
  asked = [];
  page = 2_000;
  vi.stubGlobal("fetch", async (url: string) => {
    asked.push(url);
    const found = answer(url);
    return new Response(JSON.stringify(found ?? { error: "unknown" }), { status: found ? 200 : 404 });
  });
  routing.projectId = "";
  Object.assign(store, {
    projectId: "p", boot: { docs, statuses: ["draft"], kind_counts: { requirement: 3 }, project: { name: "P" } },
    items: [], bodies: {}, bodyRevs: {}, uidmap: {}, doc: null, docId: "", selectedId: null, reveal: null,
    doctree: { nodes: [] }, view: "document", gridScope: "doc", kindFilter: "", statusFilter: "", searchOpen: false,
    linkRels: [{ rel: "covers", from: "", to: "" }], pending: [], pendingLinks: [], pendingAttrs: [],
  });
  await openItem("A1");
});

describe("sidebar", () => {
  it("shows a part of a long list, and the rest on request", async () => {
    const side = mount(SidebarLeft);
    await flushPromises();
    expect(side.findAll(".docrow")).toHaveLength(200);
    await side.find(".docmore").trigger("click");
    expect(side.findAll(".docrow")).toHaveLength(DOCS);
    expect(side.find(".docmore").exists()).toBe(false);
    expect(side.find(".trace-sum").text()).toContain("orphans: 754405");
  });

  it("folds a large tree, but for the way to the open document", async () => {
    const group = (n: number) => ({ id: `g${n}`, name: `Group ${n}`, docs: docs.slice(n * 100, n * 100 + 100).map((d) => d.id), children: [] });
    store.doctree = { nodes: [{ id: "top", name: "Top", docs: [], children: [group(0), group(1), group(2)] }] };
    const side = mount(SidebarLeft);
    expect(side.findAll(".docrow").map((r) => r.text())[0]).toContain(docId(0));
    expect(side.findAll(".docrow")).toHaveLength(100);
    // Elsewhere, through a link or a search.
    await openItem("B1");
    await nextTick();
    expect(side.findAll(".docrow")).toHaveLength(200);
    // The list of workspaces is filled when it is about to be used.
    const select = side.find("select.docmove");
    expect(select.findAll("option")).toHaveLength(2);
    await select.trigger("pointerenter");
    expect(select.findAll("option").map((o) => o.text())).toContain("→ Top / Group 2");
    expect((select.element as HTMLSelectElement).value).toBe("g0");
  });

  it("fills the workspaces of an unclassified document in the same way", async () => {
    store.doctree = { nodes: [{ id: "top", name: "Top", docs: [], children: [] }] };
    const side = mount(SidebarLeft);
    const select = side.find("select.docmove");
    expect(select.findAll("option")).toHaveLength(1);
    await select.trigger("focus");
    expect(select.findAll("option")).toHaveLength(2);
  });
});

describe("grid of all items", () => {
  it("says what is loaded, and loads more", async () => {
    page = 1;
    store.view = "grid";
    const grid = mount(GridView, { global: { stubs: { RevoGrid: true } } });
    expect(grid.find(".gridmore").exists()).toBe(false);
    await grid.find(".scope-all").trigger("click");
    await flushPromises();
    // The rows of the open document, and the first page.
    expect(grid.find(".gridcount").text()).toBe("2 of 3 item(s)");
    await grid.find(".gridmore").trigger("click");
    await flushPromises();
    await grid.find(".gridmore").trigger("click");
    await flushPromises();
    expect(grid.find(".gridcount").text()).toBe("3 item(s)");
    expect(grid.find(".gridmore").exists()).toBe(false);
  });

  it("says why rows are missing", async () => {
    store.view = "grid";
    const grid = mount(GridView, { global: { stubs: { RevoGrid: true } } });
    vi.stubGlobal("fetch", async () => new Response("{\"error\":\"index busy\"}", { status: 500 }));
    await grid.find(".scope-all").trigger("click");
    await flushPromises();
    expect(store.status).toContain("Rows not loaded: HTTP 500: index busy");
  });
});

describe("side panel", () => {
  it("follows a link to an item that is not loaded", async () => {
    const panel = mount(PropertiesPanel);
    await panel.find(".linkgo").trigger("click");
    await flushPromises();
    expect(store.selectedId).toBe("B1");
    expect((panel.find("#prop-title").element as HTMLInputElement).value).toBe("title B1");
  });

  it("proposes targets for what is typed", async () => {
    const panel = mount(PropertiesPanel);
    await panel.find(".linknewto").setValue("B");
    await flushPromises();
    expect(panel.findAll("datalist option").map((o) => o.attributes("value"))).toEqual(["B1"]);
    await panel.find(".linknewto").setValue("");
    await flushPromises();
    expect(panel.findAll("datalist option")).toHaveLength(0);
    expect(asked.filter((u) => u.includes("suggest"))).toEqual(["/api/suggest?q=B"]);
    // Those of another project are not proposed.
    await panel.find(".linknewto").setValue("B1");
    await flushPromises();
    expect(panel.findAll("datalist option")).toHaveLength(1);
    store.projectId = "other";
    await flushPromises();
    expect(panel.findAll("datalist option")).toHaveLength(0);
    expect((panel.find(".linknewto").element as HTMLInputElement).value).toBe("");
  });
});

it("the palette shows the first documents that match", async () => {
  const palette = mount(Palette);
  store.searchOpen = true;
  await nextTick();
  expect(palette.findAll("li button")).toHaveLength(50);
  await palette.find("input").setValue(docId(299));
  await flushPromises();
  expect(palette.findAll("li button").map((b) => b.text())).toEqual([`Open ${docId(299)} — Document 299`]);
});

describe("document", () => {
  it("builds the cards near the screen, and shows the others as text", async () => {
    const seen: ((entries: Partial<IntersectionObserverEntry>[]) => void)[] = [];
    vi.stubGlobal("IntersectionObserver", class {
      constructor(callback: (entries: Partial<IntersectionObserverEntry>[]) => void) {
        seen.push(callback);
      }
      observe = (): void => undefined;
      unobserve = (): void => undefined;
      disconnect = (): void => undefined;
    });
    vi.stubGlobal("CSS", { escape: (id: string) => id });
    const shown: (string | null)[] = [];
    Element.prototype.scrollIntoView = function (this: Element) {
      shown.push(this.getAttribute("data-item"));
    };
    const view = mount(DocumentView);
    await flushPromises();
    // The item that a search led to is brought into view.
    expect(shown).toEqual(["A1"]);
    expect(store.reveal).toBeNull();
    expect(view.findAll(".card")).toHaveLength(0);
    expect(view.findAll(".farcard").map((c) => c.text())).toEqual(["uid-A1 title A1body A1", "uid-A2 title A2body A2"]);
    seen[0]?.([
      { isIntersecting: true, target: view.find('[data-item="A2"]').element },
      { isIntersecting: false, target: view.find('[data-item="A1"]').element },
    ]);
    await nextTick();
    expect(view.findAll(".card").map((c) => c.attributes("data-item"))).toEqual(["A2"]);
    expect(view.findAll(".farcard")).toHaveLength(1);
    // A comparison shows its text in both.
    const segments = [{ op: "delete", text: "old " }, { op: "insert", text: "new " }, { op: "equal", text: "text" }];
    store.compare = {
      docId: docId(0), from: "BL-1", to: "worktree", baselineView: true,
      data: { added: [], removed: [], changed: [{ id: "A1", fields: [], segments }], counts: {} },
    } as unknown as typeof store.compare;
    await nextTick();
    expect(view.find(".farcard").text()).toBe("uid-A1 title A1old text");
    store.compare = null;
  });

  it("shows every card without an observer", async () => {
    const view = mount(DocumentView);
    await flushPromises();
    expect(view.findAll(".card")).toHaveLength(2);
  });
});

it("the grid is not read while no grid shows all items", async () => {
  store.gridScope = "all";
  await openItem("B1");
  expect(asked.filter((u) => u.includes("bodies=1"))).toEqual([]);
  store.view = "grid";
  await loadRows();
  expect(asked.filter((u) => u.includes("bodies=1"))).toHaveLength(1);
});
