import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  applyLocal,
  cancelPending,
  coalesce,
  pushAttr,
  pushEdit,
  pushLinks,
  removeLink,
  saveNow,
  store,
} from "../store";

/** v0.1.9 — global PENDING queue: coalescing per id, local mirror
 * Document ↔ Grid, kept on network failure, fields + links merged into
 * ONE PATCH per item. */

function mkItem(id: string, doc = "SRS") {
  return {
    id,
    uid: id,
    kind: "requirement",
    title: "t-" + id,
    status: "draft",
    revision: 1,
    owner: "x",
    doc,
    section: "s",
    context: "",
    links: [] as { rel: string; to: string }[],
    attrs: {} as Record<string, string>,
  };
}

beforeEach(() => {
  store.pending = [];
  store.pendingLinks = [];
  store.pendingAttrs = [];
  store.items = [mkItem("A1"), mkItem("A2", "STP")];
  store.doc = {
    id: "SRS",
    title: "SRS",
    sections: [{ name: "s", items: [mkItem("A1")] }],
  } as never;
  store.split.doc = null;
  store.bodies = {};
  store.uidmap = {};
  store.saving = false;
  store.status = "";
  vi.unstubAllGlobals();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("PENDING queue", () => {
  it("coalesce: one item = one entry, the last value wins, fields merged", () => {
    pushEdit("A1", "title", "x", 1);
    pushEdit("A1", "title", "y", 2);
    pushEdit("A1", "status", "in_review", 2);
    const merged = coalesce();
    expect(merged.size).toBe(1);
    const entry = merged.get("A1")!;
    expect(entry.fields).toEqual({ title: "y", status: "in_review" });
  });

  it("local mirror: the edit is visible in store.items AND in the document sections", () => {
    applyLocal("A1", "title", "new title");
    expect(store.items[0]!.title).toBe("new title");
    const secItem = store.doc!.sections[0]!.items.find((i) => i.id === "A1")!;
    expect(secItem.title).toBe("new title");
  });

  it("links: stacking + removal (full list reflected locally)", () => {
    pushLinks("A1", "verified_by", "A2");
    expect(store.items[0]!.links).toEqual([{ rel: "verified_by", to: "A2" }]);
    expect(store.pendingLinks).toHaveLength(1);
    removeLink("A1", "verified_by", "A2");
    expect(store.items[0]!.links).toEqual([]);
    expect(store.pendingLinks).toHaveLength(1); // the empty list goes out on save
  });

  it("network failure: PENDING kept, explicit status", async () => {
    vi.stubGlobal("fetch", () => Promise.reject(new Error("net down")));
    pushEdit("A1", "title", "x", 1);
    await saveNow();
    expect(store.pending).toHaveLength(1);
    expect(store.status).toContain("Failed");
    expect(store.status).toContain("kept");
  });

  it("one PATCH per item: fields + links + attrs merged", async () => {
    const calls: { url: string; init?: RequestInit }[] = [];
    vi.stubGlobal("fetch", (url: string, init: RequestInit = {} as RequestInit) => {
      calls.push({ url, init });
      const u = String(url);
      let body = "{}";
      if (u.includes("/api/items?")) body = JSON.stringify({ items: store.items, total: store.items.length });
      else if (u.includes("/api/item/")) body = JSON.stringify({ ...mkItem("A1"), body_md: "" });
      else if (u.includes("/api/doc/")) body = JSON.stringify({ id: "SRS", title: "SRS", sections: [] });
      return Promise.resolve(new Response(body, { status: 200 }));
    });
    pushEdit("A1", "title", "x", 1);
    pushLinks("A1", "verified_by", "A2");
    pushAttr("A1", { rationale: "safety" });
    await saveNow();
    const patches = calls.filter((c) => (c.init?.method ?? "GET") === "PATCH");
    expect(patches.length).toBe(1);
    const sent = JSON.parse(String(patches[0]?.init?.body ?? "{}"));
    expect(sent.title).toBe("x");
    expect(sent.links).toEqual([{ rel: "verified_by", to: "A2" }]);
    expect(sent.attrs.rationale).toBe("safety");
    // queue drained after success
    expect(store.pending).toHaveLength(0);
    expect(store.pendingLinks).toHaveLength(0);
    expect(store.pendingAttrs).toHaveLength(0);
  });

  it("cancelPending: drains the queue without touching the content", () => {
    pushEdit("A1", "title", "x", 1);
    cancelPending();
    expect(store.pending).toHaveLength(0);
    expect(store.items[0]!.title).toBe("t-A1");
  });
});
