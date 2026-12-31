/** What a save keeps, sends and shows: nothing typed is lost, nothing is sent
 * twice, to another project or on behalf of someone who did not ask. */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api, routing, type ItemDto } from "../api";
import { gridAfterEdit, gridRows } from "../grid";
import {
  cancelPending,
  clipboard,
  doSwitchProject,
  editField,
  loadCompare,
  loadRows,
  moveItem,
  openDoc,
  openItem,
  openSplitDoc,
  pushAttr,
  pushLinks,
  pushSectionRename,
  refreshDoc,
  refreshSplit,
  removeLink,
  saveDoctree,
  saveNow,
  selectItem,
  staleBody,
  store,
} from "../store";

type Patch = Record<string, unknown> & { base_revision: number };

/** A server in memory, with revisions by item and by field. */
const db = {
  items: new Map<string, ItemDto & { body_md: string }>(),
  fieldRevs: new Map<string, number>(),
  /** Most rows of one answer. */
  page: 2_000,
  patches: [] as { url: string; id: string; body: Patch }[],
  /** Called before each answer: to wait, or to fail. */
  gate: (async () => undefined) as (method: string, url: string) => Promise<Response | undefined>,
};

function item(id: string, doc: string, extra: Partial<ItemDto> = {}): ItemDto & { body_md: string } {
  return {
    id, uid: id, kind: "requirement", title: `title ${id}`, status: "draft", revision: 1, owner: "ana",
    doc, section: "Scope", context: "", links: [], attrs: {}, body_md: `body ${id}`, ...extra,
  };
}

const json = (value: unknown, status = 200): Response => new Response(JSON.stringify(value), { status });

function patch(url: string, id: string, body: Patch): Response {
  db.patches.push({ url, id, body });
  const it = db.items.get(id);
  if (!it) return json({ error: "unknown item" }, 404);
  const conflicts: unknown[] = [];
  const applied: string[] = [];
  const fields: Record<string, unknown> = { ...body, ...Object.fromEntries(Object.entries(body.attrs ?? {}).map(([k, v]) => [`attr:${k}`, v])) };
  for (const [name, value] of Object.entries(fields)) {
    if (["actor", "base_revision", "attrs"].includes(name)) continue;
    const field = name === "body_md" ? "body" : name;
    const since = db.fieldRevs.get(`${id} ${field}`) ?? 0;
    if (since > body.base_revision) conflicts.push({ field, changed_at_revision: since, current: (it as unknown as Record<string, unknown>)[name] });
    else if (field === "status" && value === "approved") conflicts.push({ field, reason: "transition refused" });
    else {
      if (name.startsWith("attr:")) it.attrs = { ...it.attrs, [name.slice(5)]: String(value) };
      else Object.assign(it, { [name]: value });
      applied.push(field);
    }
  }
  if (!applied.length && conflicts.length) return json({ error: "conflict", message: "conflict", current: { conflicts } }, 409);
  it.revision++;
  for (const f of applied) db.fieldRevs.set(`${id} ${f}`, it.revision);
  return json({ ok: true, id, revision: it.revision, applied, conflicts });
}

function answer(url: string, init: RequestInit = {}): Response {
  const u = new URL(url, "http://x");
  const path = u.pathname.replace(/^\/api\/p\/[^/]+/, "/api");
  const last = decodeURIComponent(path.split("/").pop() ?? "");
  if (init.method === "PATCH") return patch(url, last, JSON.parse(String(init.body)) as Patch);
  if (path === "/api/projects") return json({ multi_project_mode: true, default_id: "p1", projects: [{ id: "p1", name: "P1" }, { id: "p2", name: "P2" }] });
  if (path === "/api/bootstrap") return json({ project: { name: "P", key: "P" }, statuses: ["draft", "in_review", "approved"], docs: store.boot?.docs ?? [] });
  if (path === "/api/items") {
    const [doc, kind, status, offset] = ["doc", "kind", "status", "offset"].map((name) => u.searchParams.get(name));
    const kinds = store.boot?.docs.find((d) => d.id === doc)?.kinds ?? [];
    const all = [...db.items.values()].filter(
      (i) =>
        (!doc || (i.doc ? i.doc.toLowerCase() === doc.toLowerCase() : kinds.includes(i.kind))) &&
        (!kind || i.kind === kind) &&
        (!status || i.status === status),
    );
    const page = all.slice(Number(offset ?? 0)).slice(0, db.page);
    return json({ total: all.length, items: page.map((i) => ({ ...i, body_md: u.searchParams.get("bodies") ? i.body_md : undefined })) });
  }
  if (path === "/api/item" && init.method === "POST") return json({ id: "NEW-1" });
  if (path.startsWith("/api/item/")) return db.items.has(last) ? json(db.items.get(last)) : json({ error: "unknown item" }, 404);
  if (path.endsWith("/redline")) return json({ added: [], removed: [], changed: [], counts: {} });
  if (path.startsWith("/api/doc/")) {
    const items = [...db.items.values()].filter((i) => i.doc === last);
    const names = [...new Set(items.map((i) => i.section))];
    return json({ doc: { id: last, title: last }, sections: names.map((name) => ({ name, items: items.filter((i) => i.section === name) })) });
  }
  return json({});
}

const card = (id: string): ItemDto | undefined => store.doc?.sections.flatMap((s) => s.items).find((i) => i.id === id);

beforeEach(async () => {
  cancelPending();
  db.items = new Map([item("A1", "SRS"), item("A2", "SRS"), item("T1", "STP")].map((i) => [i.id, i]));
  db.fieldRevs.clear();
  db.patches = [];
  db.page = 2_000;
  db.gate = async () => undefined;
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const early = await db.gate(init.method ?? "GET", url);
    return early ?? answer(url, init);
  });
  routing.projectId = "p1";
  store.projectId = "p1";
  store.boot = {
    statuses: ["draft", "in_review", "approved"],
    docs: [{ id: "SRS", title: "S", kinds: ["requirement"] }, { id: "STP", title: "T", kinds: ["testcase"] }],
  } as never;
  store.bodies = {};
  store.compare = null;
  store.split.open = false;
  store.split.doc = null;
  store.gridScope = "doc";
  store.view = "document";
  store.kindFilter = "";
  store.statusFilter = "";
  await openDoc("SRS");
});

describe("saving", () => {
  it("keeps what is typed while the save is under way", async () => {
    editField("A1", "title", "first");
    pushLinks("A1", "relates_to", "A2");
    pushAttr("A1", { rationale: "one" });
    db.gate = async (method) => {
      if (method !== "PATCH") return undefined;
      db.gate = async () => undefined;
      editField("A1", "title", "second");
      pushLinks("A1", "relates_to", "T1");
      pushAttr("A1", { rationale: "two", note: "n" });
      return undefined;
    };
    expect(await saveNow()).toBe(false);
    expect(store.pending).toMatchObject([{ id: "A1", field: "title", value: "second", baseRevision: 2 }]);
    expect(store.pendingLinks[0]?.links).toHaveLength(2);
    // The note was not sent: its author still saw the first revision.
    expect(store.pendingAttrs).toMatchObject([
      { attrs: { rationale: "two" }, baseRevision: 2 },
      { attrs: { note: "n" }, baseRevision: 1 },
    ]);
    expect(card("A1")?.title).toBe("second");
    expect(await saveNow()).toBe(true);
    expect(db.items.get("A1")).toMatchObject({ title: "second", attrs: { rationale: "two", note: "n" } });
    expect(db.items.get("A1")?.links).toHaveLength(2);
  });

  it("a value typed back during its save is saved too", async () => {
    editField("A1", "title", "B");
    db.gate = async (method) => {
      if (method !== "PATCH") return undefined;
      db.gate = async () => undefined;
      editField("A1", "title", "title A1");
      return undefined;
    };
    expect(await saveNow()).toBe(false);
    expect(card("A1")?.title).toBe("title A1");
    expect(await saveNow()).toBe(true);
    expect(db.items.get("A1")?.title).toBe("title A1");
  });

  it("an attribute that was not sent keeps the revision its author saw", async () => {
    pushAttr("A1", { rationale: "mine" });
    db.gate = async (method) => {
      if (method !== "PATCH") return undefined;
      db.gate = async () => undefined;
      pushAttr("A1", { note: "mine" });
      // Someone else writes the same note just before.
      Object.assign(db.items.get("A1")!, { attrs: { note: "theirs" }, revision: 2 });
      db.fieldRevs.set("A1 attr:note", 2);
      return undefined;
    };
    await saveNow();
    expect(await saveNow()).toBe(false);
    expect(db.items.get("A1")?.attrs).toEqual({ rationale: "mine", note: "theirs" });
    expect(store.status).toContain("attr:note");
  });

  it("shows what a save wrote when it was cancelled too late", async () => {
    editField("A1", "title", "B");
    let release = (): void => undefined;
    db.gate = (method) =>
      method === "PATCH" ? new Promise((ok) => (release = () => ok(undefined))) : Promise.resolve(undefined);
    const saving = saveNow();
    await new Promise((ok) => setTimeout(ok));
    cancelPending();
    expect(card("A1")?.title).toBe("title A1");
    release();
    await saving;
    await vi.waitFor(() => expect(card("A1")?.title).toBe("B"));
    expect(store.pending).toEqual([]);
  });

  it("a statement never goes with the revision of another one", async () => {
    let release = (): void => undefined;
    const old = json({ total: 1, items: [{ ...db.items.get("A1") }] });
    db.gate = (_m, url) =>
      url.includes("bodies=1") ? new Promise((ok) => (release = () => ok(old))) : Promise.resolve(undefined);
    const slow = loadRows();
    await new Promise((ok) => setTimeout(ok));
    Object.assign(db.items.get("A1")!, { body_md: "theirs", revision: 2 });
    db.fieldRevs.set("A1 body", 2);
    await refreshDoc();
    release();
    await slow;
    expect(store.bodies.A1).toBe("theirs");
    // The row alone is newer: the edit is still based on what was read.
    Object.assign(db.items.get("A1")!, { body_md: "theirs again", revision: 3 });
    db.fieldRevs.set("A1 body", 3);
    store.items.find((i) => i.id === "A1")!.revision = 3;
    expect(store.items.filter(staleBody).map((i) => i.id)).toEqual(["A1"]);
    editField("A1", "body_md", "mine");
    expect(await saveNow()).toBe(false);
    expect(db.items.get("A1")?.body_md).toBe("theirs again");
  });

  it("an old statement does not come back between a save and its refresh", async () => {
    let release = (): void => undefined;
    let refresh = (): void => undefined;
    const old = json({ total: 1, items: [{ ...db.items.get("A1") }] });
    let patched = false;
    db.gate = (method, url) => {
      if (method === "PATCH") patched = true;
      else if (url.includes("bodies=1")) return new Promise((ok) => (release = () => ok(old)));
      else if (patched && url.includes("/doc/")) return new Promise((ok) => (refresh = () => ok(undefined)));
      return Promise.resolve(undefined);
    };
    const slow = loadRows();
    editField("A1", "body_md", "mine");
    const saving = saveNow();
    await vi.waitFor(() => expect(store.bodyRevs.A1).toBe(2));
    release();
    await slow;
    expect(store.bodies.A1).toBe("mine");
    expect(store.bodyRevs.A1).toBe(2);
    await new Promise((ok) => setTimeout(ok));
    refresh();
    expect(await saving).toBe(true);
    expect(card("A1")?.body_md).toBe("mine");
    // Once refreshed, an item that did go back to a former revision is shown.
    db.gate = async () => undefined;
    Object.assign(db.items.get("A1")!, { body_md: "restored", revision: 1 });
    await refreshDoc();
    expect(store.bodies.A1).toBe("restored");
  });

  it("a section and a copy are made in one project, whatever is opened meanwhile", async () => {
    for (const make of [() => api.createSection("New", "requirement", "SRS"), () => api.duplicateItem("A1")]) {
      const urls: string[] = [];
      routing.projectId = "p1";
      db.items.set("NEW-1", item("NEW-1", "SRS"));
      db.gate = async (_m, url) => {
        urls.push(url);
        routing.projectId = "p2";
        return undefined;
      };
      await make();
      expect(urls.length).toBeGreaterThan(1);
      expect(urls.every((u) => u.startsWith("/api/p/p1/"))).toBe(true);
    }
  });

  it("links changed by two people are all kept", async () => {
    const link = (to: string): { rel: string; to: string } => ({ rel: "relates_to", to });
    Object.assign(db.items.get("A1") ?? {}, { links: [link("OLD"), link("KEPT")] });
    await openDoc("SRS");
    removeLink("A1", "relates_to", "OLD");
    pushLinks("A1", "relates_to", "A2");
    // Someone else adds a link meanwhile.
    patch("", "A1", { base_revision: 1, links: [link("OLD"), link("KEPT"), link("T1")] });
    expect(await saveNow()).toBe(false);
    expect(store.status).toContain("A1 links: changed by someone else in revision 2");
    const both = [link("KEPT"), link("T1"), link("A2")];
    expect(card("A1")?.links).toEqual(both);
    pushLinks("A1", "relates_to", "A3");
    expect(await saveNow()).toBe(true);
    expect(db.items.get("A1")?.links).toEqual([...both, link("A3")]);
  });

  it.each([true, false])("a link touched again during its save stays as it was left (answer lost: %s)", async (lost) => {
    const link = (to: string): { rel: string; to: string } => ({ rel: "relates_to", to });
    Object.assign(db.items.get("A1") ?? {}, { links: [link("OLD")] });
    await openDoc("SRS");
    pushLinks("A1", "relates_to", "A2");
    removeLink("A1", "relates_to", "OLD");
    db.gate = async (method, url) => {
      if (method !== "PATCH") return undefined;
      db.gate = async () => undefined;
      // The server has written, the document is read again, and only then does
      // the answer arrive.
      const out = answer(url, { method, body: JSON.stringify({ base_revision: 1, links: [link("A2")] }) });
      removeLink("A1", "relates_to", "A2");
      pushLinks("A1", "relates_to", "OLD");
      await openDoc("SRS");
      if (lost) throw new TypeError("network");
      return out;
    };
    expect(await saveNow()).toBe(false);
    expect(card("A1")?.links).toEqual([link("OLD")]);
    expect(await saveNow()).toBe(true);
    expect(db.items.get("A1")?.links).toEqual([link("OLD")]);
  });

  it.each([true, false])("a saved link follows the server, even with another edit waiting (read meanwhile: %s)", async (read) => {
    const link = (to: string): { rel: string; to: string } => ({ rel: "relates_to", to });
    Object.assign(db.items.get("A1") ?? {}, { links: [link("OLD")] });
    await openDoc("SRS");
    pushLinks("A1", "relates_to", "A2");
    removeLink("A1", "relates_to", "OLD");
    db.gate = async (method, url) => {
      if (method !== "PATCH") return undefined;
      db.gate = async () => undefined;
      const out = answer(url, { method, body: JSON.stringify({ base_revision: 1, links: [link("A2")] }) });
      pushLinks("A1", "relates_to", "T1");
      // Someone else undoes both changes before the document is read again.
      patch("", "A1", { base_revision: 2, links: [link("OLD")] });
      if (read) await openDoc("SRS");
      return out;
    };
    expect(await saveNow()).toBe(false);
    expect(await saveNow()).toBe(true);
    expect(db.items.get("A1")?.links).toEqual([link("OLD"), link("T1")]);
  });

  it("keeps the refused fields of a save accepted in part, with the reason", async () => {
    editField("A1", "title", "taken");
    editField("A1", "status", "approved");
    expect(await saveNow()).toBe(false);
    expect(db.items.get("A1")).toMatchObject({ title: "taken", status: "draft" });
    expect(store.pending).toMatchObject([{ field: "status", value: "approved", refused: "transition refused" }]);
    expect(store.status).toContain("A1 status: transition refused");
    // Another choice is a new edit, on what the author now sees.
    editField("A1", "status", "in_review");
    expect(await saveNow()).toBe(true);
    expect(db.items.get("A1")?.status).toBe("in_review");
  });

  it("a value typed back stays, unless the server holds it", async () => {
    for (const theirs of ["title A1", "theirs"]) {
      cancelPending();
      db.items.set("A1", item("A1", "SRS"));
      db.fieldRevs.clear();
      await openDoc("SRS");
      editField("A1", "title", "B");
      db.gate = async (method) => {
        if (method !== "PATCH") return undefined;
        db.gate = async () => undefined;
        editField("A1", "title", "title A1");
        Object.assign(db.items.get("A1")!, { title: theirs, revision: 2 });
        db.fieldRevs.set("A1 title", 2);
        return undefined;
      };
      const same = theirs === "title A1";
      expect(await saveNow()).toBe(same);
      expect(store.pending.map((e) => e.value)).toEqual(same ? [] : ["title A1"]);
    }
  });

  it("does not overwrite someone else's change without a word", async () => {
    editField("A1", "title", "mine");
    Object.assign(db.items.get("A1")!, { title: "theirs", revision: 4 });
    db.fieldRevs.set("A1 title", 4);
    await refreshDoc();
    // Still shown, still based on the revision that was in front of them.
    expect(card("A1")?.title).toBe("mine");
    editField("A1", "title", "mine too");
    expect(await saveNow()).toBe(false);
    expect(db.items.get("A1")?.title).toBe("theirs");
    expect(store.status).toContain("revision 4");
    cancelPending();
    expect(card("A1")?.title).toBe("theirs");
  });

  it("retires each saved item, whatever happens to the next ones", async () => {
    editField("A1", "title", "a");
    editField("A2", "title", "b");
    let calls = 0;
    db.gate = async (method) => {
      if (method === "PATCH" && ++calls === 2) throw new TypeError("network down");
      return undefined;
    };
    expect(await saveNow()).toBe(false);
    expect(store.pending.map((e) => e.id)).toEqual(["A2"]);
    expect(store.status).toContain("network down");
    db.gate = async () => undefined;
    expect(await saveNow()).toBe(true);
    expect(db.patches.map((p) => p.id)).toEqual(["A1", "A2"]);
  });

  it("never sends a write twice when the answer is late", async () => {
    vi.useFakeTimers();
    try {
      let sent = 0;
      vi.stubGlobal("fetch", (_url: string, init: RequestInit) => {
        sent++;
        return new Promise((_ok, fail) => {
          init.signal?.addEventListener("abort", () => fail(new DOMException("late", "AbortError")));
        });
      });
      const done = api.addComment({ item: "A1" }).catch((e: Error) => e.name);
      await vi.advanceTimersByTimeAsync(120_000);
      expect(await done).toBe("AbortError");
      expect(sent).toBe(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("stops at the first item when the edits are discarded for another project", async () => {
    pushLinks("A1", "relates_to", "T1");
    pushLinks("A2", "relates_to", "T1");
    clipboard.value = { id: "A1" };
    let release = (): void => undefined;
    db.gate = (method) =>
      method === "PATCH" ? new Promise((ok) => (release = () => ok(undefined))) : Promise.resolve(undefined);
    const saving = saveNow();
    await vi.waitFor(() => expect(store.saving).toBe(true));
    await new Promise((ok) => setTimeout(ok));
    const switching = doSwitchProject("p2");
    // Typed while the last request of the former project is waited for.
    expect(editField("A1", "title", "too late")).toBe(false);
    expect(pushAttr("A1", { rationale: "too late" })).toBe(false);
    pushLinks("A2", "relates_to", "A1");
    expect(store.status).toContain("not taken");
    release();
    await Promise.all([saving, switching]);
    expect(db.patches.map((p) => p.url)).toEqual(["/api/p/p1/item/A1"]);
    expect(routing.projectId).toBe("p2");
    expect(clipboard.value).toBeNull();
    expect([store.pending, store.pendingLinks, store.pendingAttrs]).toEqual([[], [], []]);
    // The new project takes edits.
    await openDoc("SRS");
    expect(editField("A1", "title", "in p2")).toBe(true);
  });
});

describe("local values", () => {
  it("cancelling shows the committed values again, for good", async () => {
    pushLinks("A1", "relates_to", "A2");
    editField("A1", "body_md", "typed");
    pushAttr("A1", { rationale: "r" });
    cancelPending();
    expect(card("A1")).toMatchObject({ links: [], attrs: {}, body_md: "body A1" });
    expect(store.bodies.A1).toBe("body A1");
    pushLinks("A1", "relates_to", "T1");
    expect(store.pendingLinks[0]?.links).toEqual([{ rel: "relates_to", to: "T1" }]);
  });

  it("typing the former value back leaves nothing to save", () => {
    editField("A1", "title", "Edited");
    editField("A1", "title", "title A1");
    expect(store.pending).toHaveLength(0);
  });

  it("waiting edits survive a visit to another document", async () => {
    editField("A1", "title", "waiting");
    editField("A1", "body_md", "typed");
    await openDoc("STP");
    await openDoc("SRS");
    expect(card("A1")).toMatchObject({ title: "waiting", body_md: "typed" });
    expect(store.bodies.A1).toBe("typed");
    cancelPending();
    expect(card("A1")).toMatchObject({ title: "title A1", body_md: "body A1" });
  });

  it("the rows of a table are never queued", async () => {
    db.items.set("R1", item("R1", "SRS", { readonly: true }));
    await refreshDoc();
    expect(editField("R1", "title", "x")).toBe(false);
    pushAttr("R1", { ord: "1" });
    pushLinks("R1", "relates_to", "A1");
    expect([store.pending, store.pendingAttrs, store.pendingLinks]).toEqual([[], [], []]);
  });

  it("a moved card keeps its place among the ones without a number", async () => {
    db.items.set("A3", item("A3", "SRS"));
    await refreshDoc();
    moveItem("A3", -1);
    const order = (): string[] => store.doc!.sections[0]!.items.map((i) => i.id);
    expect(order()).toEqual(["A1", "A3", "A2"]);
    expect(store.pendingAttrs.map((p) => [p.id, p.attrs.ord])).toEqual([["A1", "1"], ["A3", "2"], ["A2", "3"]]);
    await refreshDoc();
    expect(order()).toEqual(["A1", "A3", "A2"]);
  });
});

describe("two panels, several documents", () => {
  it("shows the last document asked for, not the last one received", async () => {
    let release = (): void => undefined;
    db.gate = (_m, url) =>
      url.endsWith("/doc/STP") ? new Promise((ok) => (release = () => ok(undefined))) : Promise.resolve(undefined);
    const slow = openDoc("STP");
    await openDoc("SRS");
    release();
    await slow;
    expect([store.docId, store.doc?.id]).toEqual(["SRS", "SRS"]);
  });

  it("the second panel has its own statements, rows and sections", async () => {
    store.split.open = true;
    await openSplitDoc("STP");
    expect(store.bodies.T1).toBe("body T1");
    expect(gridRows("STP").map((r) => r.id)).toEqual(["T1"]);
    pushSectionRename("Scope", "Purpose", "SRS");
    expect(store.pending.map((e) => e.id)).toEqual(["A1", "A2"]);
  });

  it("opens the document that holds the item, by name or by kind", async () => {
    db.items.set("TC1", item("TC1", "", { kind: "testcase" }));
    await refreshDoc();
    await openItem("TC1");
    expect([store.docId, store.doc?.id, store.selectedId]).toEqual(["STP", "STP", "TC1"]);
  });

  it("a comparison names its document", async () => {
    await loadCompare("rev-a");
    expect(store.compare?.docId).toBe("SRS");
    await openDoc("STP");
    expect(store.compare).toBeNull();
  });
});

describe("grid", () => {
  it("queues each value of a pasted range, found by id", () => {
    const taken = gridAfterEdit({
      data: { 0: { title: "two" }, 1: { title: "one", section: "New" } },
      models: { 0: { id: "A2" }, 1: { id: "A1" } },
    });
    expect(taken).toBe(true);
    expect(store.pending.map((e) => [e.id, e.field, e.value])).toEqual([
      ["A2", "title", "two"], ["A1", "title", "one"], ["A1", "section", "New"],
    ]);
  });

  it("refuses an unknown status and a statement that is not there yet", async () => {
    expect(gridAfterEdit({ val: "nope", prop: "status", rowIndex: 0 })).toBe(false);
    const edit = { val: "x", prop: "statement", rowIndex: 0, model: { id: "A1" } };
    // The row moves on, its statement not yet: what is shown is out of date.
    store.items.find((i) => i.id === "A1")!.revision = 2;
    expect(gridAfterEdit(edit)).toBe(false);
    expect(store.status).toContain("still loading");
    Object.assign(db.items.get("A1")!, { body_md: "newer A1", revision: 2 });
    await refreshDoc();
    expect(gridRows().find((r) => r.id === "A1")?.statement).toBe("newer A1");
    expect(gridAfterEdit(edit)).toBe(true);
  });

  it("follows the membership of the document, whatever the case", async () => {
    db.items.set("B1", item("B1", "srs"));
    db.items.set("B2", item("B2", ""));
    await refreshDoc();
    expect(gridRows().map((r) => r.id)).toEqual(["A1", "A2", "B1", "B2"]);
  });
});

describe("a project too large to be loaded", () => {
  /** Shows the grid of all items, as the view does. */
  const showAll = async (): Promise<void> => {
    store.view = "grid";
    store.gridScope = "all";
    await loadRows();
  };
  const ids = (): string[] => gridRows().map((r) => r.id);
  const loaded = (): string[] => store.items.map((i) => i.id).sort();

  it("a document brings its own rows only", async () => {
    const urls: string[] = [];
    db.gate = async (_m, url) => void urls.push(url);
    await openDoc("STP");
    expect(loaded()).toEqual(["T1"]);
    expect(urls.map((u) => u.replace("/api/p/p1", ""))).toEqual(["/doc/STP", "/items?limit=2000&doc=STP"]);
    // More rows than one answer holds.
    db.page = 1;
    await openDoc("SRS");
    expect(loaded()).toEqual(["A1", "A2"]);
  });

  it("all items are read page after page, statements included", async () => {
    db.page = 1;
    await openDoc("STP");
    await showAll();
    expect(store.listed).toEqual({ total: 3, loaded: 1 });
    expect(ids()).toEqual(["A1", "T1"]);
    await loadRows(true);
    expect(ids()).toEqual(["A1", "A2", "T1"]);
    expect(gridRows().map((r) => r.statement)).toEqual(["body A1", "body A2", "body T1"]);
    // A save reads again what was read, no more, and keeps it on screen.
    editField("A2", "title", "edited");
    expect(await saveNow()).toBe(true);
    expect(store.listed).toEqual({ total: 3, loaded: 2 });
    expect(store.items.find((i) => i.id === "A2")).toMatchObject({ title: "edited", revision: 2 });
  });

  it("the server filters the rows of all items", async () => {
    db.items.set("TC1", item("TC1", "STP", { kind: "testcase" }));
    db.page = 1;
    store.kindFilter = "testcase";
    await showAll();
    expect(store.listed).toEqual({ total: 1, loaded: 1 });
    expect(ids()).toEqual(["TC1"]);
  });

  it("the answer to a former filter is not shown", async () => {
    let release = (): void => undefined;
    db.gate = (_m, url) =>
      url.includes("status=old") ? new Promise((ok) => (release = () => ok(undefined))) : Promise.resolve(undefined);
    store.statusFilter = "old";
    const slow = showAll();
    store.statusFilter = "";
    await loadRows();
    release();
    await slow;
    expect(store.listed.total).toBe(3);
    expect(ids()).toEqual(["A1", "A2", "T1"]);
  });

  it("rows listed while a document loads stay", async () => {
    let release = (): void => undefined;
    db.gate = (_m, url) =>
      url.endsWith("/doc/STP") ? new Promise((ok) => (release = () => ok(undefined))) : Promise.resolve(undefined);
    const slow = openDoc("STP");
    await showAll();
    release();
    await slow;
    expect(ids()).toEqual(["A1", "A2", "T1"]);
  });

  it("a link or a search leads to an item that is not loaded", async () => {
    await selectItem("T1");
    expect([store.docId, store.selectedId]).toEqual(["SRS", "T1"]);
    editField("T1", "title", "edited");
    expect(await saveNow()).toBe(true);
    // Still selected, and on the revision that the save produced.
    expect(store.items.find((i) => i.id === "T1")).toMatchObject({ title: "edited", revision: 2 });
    await openItem("T1");
    expect([store.docId, store.selectedId]).toEqual(["STP", "T1"]);
    await selectItem("GONE");
    expect(store.selectedId).toBe("T1");
    expect(store.status).toContain("Cannot open GONE");
  });

  it("the last item asked for is the one selected", async () => {
    let release = (): void => undefined;
    db.gate = (_m, url) =>
      url.endsWith("/item/T1") ? new Promise((ok) => (release = () => ok(undefined))) : Promise.resolve(undefined);
    const slow = openItem("T1");
    await openItem("A2");
    release();
    await slow;
    expect([store.docId, store.selectedId]).toEqual(["SRS", "A2"]);
  });

  /** Holds the first answer to a URL that ends so: what the server knew when it
   * was asked, or `late`. */
  const hold = (end: string, late?: () => Response): (() => void) => {
    let release = (): void => undefined;
    let held = false;
    db.gate = (method, url) => {
      if (held || method !== "GET" || !url.endsWith(end)) return Promise.resolve(undefined);
      held = true;
      const known = late?.() ?? answer(url);
      return new Promise((ok) => (release = () => ok(known)));
    };
    return () => release();
  };
  const settled = (): Promise<void> => new Promise((ok) => setTimeout(ok));

  it("no row is skipped when one leaves between two pages", async () => {
    for (const id of ["A3", "A4", "A5"]) db.items.set(id, item(id, "SRS"));
    db.items.delete("T1");
    db.page = 2;
    await openDoc("STP");
    await showAll();
    expect(ids()).toEqual(["A1", "A2"]);
    db.items.delete("A1");
    while (store.listed.loaded < store.listed.total) await loadRows(true);
    expect(ids()).toEqual(["A2", "A3", "A4", "A5"]);
  });

  it("more rows are those of the filters on screen", async () => {
    for (const id of ["T2", "T3"]) db.items.set(id, item(id, "STP", { status: "old" }));
    db.page = 1;
    await showAll();
    const release = hold("status=old");
    store.statusFilter = "old";
    const first = loadRows();
    await loadRows(true);
    release();
    await first;
    expect(ids()).toEqual(["T2"]);
    expect(store.listed).toEqual({ total: 2, loaded: 1 });
  });

  it("the failure of a former list is not reported", async () => {
    const release = hold("status=old", () => json({ error: "busy" }, 500));
    store.statusFilter = "old";
    const slow = showAll();
    store.statusFilter = "";
    await loadRows();
    release();
    await expect(slow).resolves.toBeUndefined();
  });

  it("a list and a selection made while the selected item is read again stay", async () => {
    db.items.set("T2", item("T2", "STP", { status: "old" }));
    await selectItem("T1");
    store.view = "grid";
    store.gridScope = "all";
    store.statusFilter = "draft";
    // Not in the list any more: read apart.
    db.items.set("T1", item("T1", "STP", { status: "old" }));
    const release = hold("/item/T1");
    const slow = refreshDoc();
    await settled();
    store.statusFilter = "old";
    await loadRows();
    await selectItem("T2");
    release();
    await slow;
    expect(store.listed.total).toBe(2);
    expect(ids()).toEqual(["T1", "T2"]);
    expect(store.selectedId).toBe("T2");
    store.gridScope = "doc";
    await refreshDoc();
    expect(loaded()).toEqual(["A1", "A2", "T2"]);
  });

  it("the selected item stays when the server does not answer, and leaves when it is gone", async () => {
    await selectItem("T1");
    const release = hold("/item/T1", () => json({ error: "busy" }, 500));
    const slow = refreshDoc();
    await settled();
    release();
    await slow;
    expect(loaded()).toEqual(["A1", "A2", "T1"]);
    db.items.delete("T1");
    await refreshDoc();
    expect(loaded()).toEqual(["A1", "A2"]);
  });

  it("an item that comes late does not undo what was chosen since", async () => {
    let release = hold("/item/T1");
    let slow = openItem("T1");
    store.selectedId = "A2";
    release();
    await slow;
    expect([store.docId, store.selectedId]).toEqual(["SRS", "A2"]);
    await openDoc("SRS");
    db.items.set("T2", item("T2", "STP"));
    release = hold("/item/T2");
    slow = selectItem("T2");
    store.selectedId = "A1";
    release();
    await slow;
    expect(store.selectedId).toBe("A1");
  });

  it("an item read before a save is read again", async () => {
    await selectItem("T1");
    editField("T1", "title", "edited");
    await openDoc("SRS");
    expect(loaded()).toEqual(["A1", "A2"]);
    const release = hold("/item/T1");
    const slow = selectItem("T1");
    expect(await saveNow()).toBe(true);
    release();
    await slow;
    expect(store.items.find((i) => i.id === "T1")).toMatchObject({ title: "edited", revision: 2 });
  });

  it("the second panel does not bring back what the first one replaced, nor the reverse", async () => {
    store.split.open = true;
    store.split.docId = "SRS";
    for (const [late, early] of [[refreshSplit, refreshDoc], [refreshDoc, refreshSplit]] as const) {
      const release = hold("/items?limit=2000&doc=SRS");
      const slow = late();
      const a1 = db.items.get("A1")!;
      db.items.set("A1", { ...a1, title: `${a1.title}+`, revision: a1.revision + 1 });
      await early();
      release();
      await slow;
      const now = { title: `${a1.title}+`, revision: a1.revision + 1 };
      expect(store.items.find((i) => i.id === "A1")).toMatchObject(now);
      for (const doc of [store.doc, store.split.doc]) {
        expect(doc?.sections[0]?.items.find((i) => i.id === "A1")).toMatchObject(now);
      }
    }
    store.split.open = false;
  });

  it("edits of an item that is no longer loaded are saved, or kept with what the server holds", async () => {
    const link = (to: string): { rel: string; to: string } => ({ rel: "relates_to", to });
    pushLinks("A1", "relates_to", "A2");
    await openDoc("STP");
    patch("", "A1", { base_revision: 1, links: [link("T1")] });
    expect(await saveNow()).toBe(false);
    expect(store.status).toContain("A1 links");
    // Saved again, over what the other person wrote.
    expect(await saveNow()).toBe(true);
    expect(db.items.get("A1")?.links).toEqual([link("T1"), link("A2")]);
    expect(loaded()).toEqual(["T1"]);
  });
});

it("a refused filing is said, and the tree stays", async () => {
  store.doctree = { nodes: [{ id: "w", name: "W", docs: [], children: [] }] };
  db.gate = async (_m, url) => (url.endsWith("/doctree") ? json({ error: "disk full" }, 500) : undefined);
  expect(await saveDoctree()).toBe(false);
  expect(store.status).toContain("disk full");
  expect(store.doctree.nodes).toHaveLength(1);
});

it("every export of a project names it", () => {
  for (const url of [api.diagramPdfUrl("SRS", "a4"), api.redlineUrl("SRS", "a", "b"), api.diagramSvgUrl("SRS", 2)]) {
    expect(url).toMatch(/^\/api\/p\/p1\/doc\/SRS\//);
  }
});
