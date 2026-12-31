import { beforeEach, describe, expect, it } from "vitest";
import { gridAfterEdit, gridRows, type GridRow } from "../grid";
import { store } from "../store";

/** v0.1.9 — Grid View filtering: scope "Current document" vs
 * "All items", status/kind filters, statement = body_md, composite
 * UID, readonly locking (tabular rows). */

function mkItem(id: string, doc: string, extra: Partial<GridRow> = {}) {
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
    links: [],
    attrs: {},
    ...extra,
  } as GridRow;
}

beforeEach(() => {
  store.items = [mkItem("A1", "SRS"), mkItem("A2", "SRS"), mkItem("T1", "STP")];
  store.docId = "SRS";
  store.gridScope = "doc";
  store.statusFilter = "";
  store.kindFilter = "";
  store.bodies = { A1: "corps A1" };
  store.uidmap = { A1: "REQ-ACME-0001" };
  store.pending = [];
  store.pendingAttrs = [];
  store.doc = null;
  store.split.doc = null;
});

describe("filtrage grille", () => {
  it("scope `doc`: only the current document's rows", () => {
    const rows = gridRows();
    expect(rows.map((r) => r.id)).toEqual(["A1", "A2"]);
  });

  it("scope `all`: all rows", () => {
    store.gridScope = "all";
    expect(gridRows().map((r) => r.id)).toEqual(["A1", "A2", "T1"]);
  });

  it("status/kind filters combined with the scope", () => {
    store.items[1]!.status = "approved";
    store.statusFilter = "approved";
    expect(gridRows().map((r) => r.id)).toEqual(["A2"]);
    store.statusFilter = "";
    store.kindFilter = "arch";
    expect(gridRows()).toEqual([]);
  });

  it("statement = real body (bodies cache), composite UID via uidmap", () => {
    const [a1] = gridRows();
    expect(a1!.statement).toBe("corps A1");
    expect(a1!.uid).toBe("REQ-ACME-0001");
    expect(a2().uid).toBe("A2"); // falls back to id
    function a2(): GridRow {
      return gridRows().find((r) => r.id === "A2")!;
    }
  });

  it("readonly: locked tabular row — afteredit refused, empty PENDING", () => {
    store.items[0]!.readonly = true;
    const rows = gridRows();
    expect(rows[0]!.readonly).toBe(true);
    const ok = gridAfterEdit({ val: "pirate", prop: "title", rowIndex: 0 });
    expect(ok).toBe(false);
    expect(store.pending).toHaveLength(0);
    expect(store.items[0]!.title).toBe("t-A1");
  });

  it("afteredit champ scalaire : miroir + PENDING ; statement → body_md", () => {
    expect(gridAfterEdit({ val: "new", prop: "title", rowIndex: 0 })).toBe(true);
    expect(store.items[0]!.title).toBe("new");
    expect(store.pending).toEqual([{ id: "A1", field: "title", value: "new", baseRevision: 1 }]);
    expect(gridAfterEdit({ val: "edited body", prop: "statement", rowIndex: 0 })).toBe(true);
    expect(store.bodies["A1"]).toBe("edited body");
    expect(store.pending.some((p) => p.field === "body_md")).toBe(true);
  });

  it("afteredit hors bornes ou sans prop : refus silencieux", () => {
    expect(gridAfterEdit({ val: "x", prop: "title", rowIndex: 99 })).toBe(false);
    expect(gridAfterEdit({ val: "x" })).toBe(false);
  });
});
