/** v0.1.20 — creation / edit of outgoing links: the local mirror
 * and the PENDING queue carry the COMPLETE list of the item's links,
 * deduped per item (one entry per item, not per link). */
import { describe, it, expect, vi, beforeEach } from "vitest";
import { store, pushLinks, removeLink } from "../store";

beforeEach(() => {
  vi.stubGlobal("fetch", vi.fn());
  store.pendingLinks = [];
  store.items = [{ id: "A1", links: [] } as unknown as (typeof store.items)[number]];
});

describe("traceability: create / edit a link", () => {
  it("create a link: mirror + one PENDING entry with the up-to-date list", () => {
    pushLinks("A1", "verified_by", "TC-0001");
    const it1 = store.items.find((i) => i.id === "A1");
    expect(it1?.links).toEqual([{ rel: "verified_by", to: "TC-0001" }]);
    expect(store.pendingLinks).toHaveLength(1);
    expect(store.pendingLinks[0]!.links).toContainEqual({ rel: "verified_by", to: "TC-0001" });
  });

  it("duplicate refused: no second entry nor duplicated link", () => {
    pushLinks("A1", "verified_by", "TC-0001");
    pushLinks("A1", "verified_by", "TC-0001");
    expect(store.items.find((i) => i.id === "A1")?.links).toHaveLength(1);
    expect(store.pendingLinks).toHaveLength(1);
  });

  it("edit a link (remove + add): ONE PENDING entry, final list", () => {
    pushLinks("A1", "derived_from", "A2");
    removeLink("A1", "derived_from", "A2");
    pushLinks("A1", "verified_by", "A3");
    expect(store.pendingLinks).toHaveLength(1);
    expect(store.pendingLinks[0]!.links).toEqual([{ rel: "verified_by", to: "A3" }]);
  });

  it("removing a missing link creates no empty PENDING entry", () => {
    removeLink("A1", "derived_from", "NOPE-0001");
    expect(store.pendingLinks.filter((p) => p.id === "A1" && p.links.length === 0)).toHaveLength(0);
  });
});
