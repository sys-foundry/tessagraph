// @vitest-environment jsdom
/** Decisions and links to check, in the panel of the selected object. */
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import PropertiesPanel from "../components/PropertiesPanel.vue";
import { routing, type ItemDto, type ItemFullDto, type LinkStateDto, type Role } from "../api";
import { editField, store } from "../store";

const sent: { path: string; body: Record<string, unknown> }[] = [];
let refusal = "";
let approvals: Record<string, unknown>[] = [];
let states: LinkStateDto[] = [];
/** What the server holds. */
let held: Record<string, Partial<ItemFullDto>> = {};

const json = (body: unknown, status = 200): Response =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });

function answer(url: string, init: RequestInit = {}): Response {
  const path = new URL(url, "http://x").pathname.replace(/^\/api\/p\/[^/]+/, "");
  if (init.method === "POST") {
    const body = JSON.parse(String(init.body)) as Record<string, unknown>;
    sent.push({ path, body });
    if (refusal) return json({ error: refusal }, 400);
    if (path === "/approvals") approvals = [{ ...body, revision: held["REQ-1"]?.revision, at: "1767180000000" }];
    if (path === "/links/accept") {
      states = states.map((s) => ({ ...s, state: "accepted" }));
      held["REQ-1"] = { ...held["REQ-1"], revision: 4 };
      return json({ ok: true, id: body.item, revision: 4 });
    }
    return json({ ok: true });
  }
  if (path === "/comments") return json({ id: "REQ-1", threads: [], approvals });
  if (path.startsWith("/item/")) {
    const found = held[path.slice("/item/".length)];
    return found ? json(found) : json({ error: "no item" }, 404);
  }
  if (path === "/links/state") return json({ id: "REQ-1", rows: states });
  return json({});
}

const item = (over: Partial<ItemDto> = {}): ItemDto =>
  ({
    id: "REQ-1", kind: "requirement", uid: "REQ-1", title: "Brake", status: "draft", revision: 3,
    owner: "", doc: "SRS", section: "", context: "", attrs: {},
    links: [{ rel: "verified_by", to: "TC-1" }], ...over,
  }) as ItemDto;

async function panel(tab = "Properties") {
  const view = mount(PropertiesPanel);
  await view.findAll("button.rtab").find((b) => b.text() === tab)!.trigger("click");
  await flushPromises();
  return view;
}

enableAutoUnmount(afterEach);

beforeEach(() => {
  sent.length = 0;
  refusal = "";
  approvals = [];
  states = [];
  held = {
    "REQ-1": { ...item(), body_md: "It stops.", content: "r3@sha384-req" },
    "TC-1": { ...item({ id: "TC-1", title: "Press", attrs: { bench: "B2" } }), body_md: "Press twice.", content: "r2@sha384-x" },
  };
  store.bodies = { "REQ-1": "It stops." };
  store.bodyRevs = { "REQ-1": 3 };
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => answer(url, init));
  routing.projectId = store.projectId = "p1";
  store.pending = [];
  store.pendingAttrs = [];
  store.pendingLinks = [];
  store.items = [item()];
  store.selectedId = "REQ-1";
});

describe("decision", () => {
  it("goes to the approvals, with the digest of what is on screen", async () => {
    const view = await panel("Review");
    expect(view.text()).toContain("No decision yet");
    await view.find("button.dec-approve").trigger("click");
    await flushPromises();
    expect(sent).toEqual([
      { path: "/approvals", body: { item: "REQ-1", actor: "local", meaning: "approved", seen: "r3@sha384-req" } },
    ]);
    expect(store.pendingAttrs).toEqual([]);
    expect(view.find(".decision").text()).toContain("Approved by local on revision 3");
    expect(view.find(".decision").text()).not.toContain("now");
  });

  it.each([
    ["title", { title: "Brakes" }],
    ["statement", { body_md: "It never stops." }],
    ["attribute", { attrs: { sil: "2" } }],
  ])("waits until a new %s has been read", async (_what, change) => {
    held["REQ-1"] = { ...held["REQ-1"], ...change };
    const view = await panel("Review");
    await view.find("button.dec-approve").trigger("click");
    await flushPromises();
    expect(sent).toEqual([]);
    expect(store.status).toContain("read it again before you decide");
    expect({ ...store.items[0], body_md: store.bodies["REQ-1"] }).toMatchObject(change);
    await view.find("button.dec-approve").trigger("click");
    await flushPromises();
    expect(sent).toHaveLength(1);
  });

  it("does not go when an edit starts meanwhile", async () => {
    const view = await panel("Review");
    await view.find("button.dec-approve").trigger("click");
    editField("REQ-1", "title", "Brakes");
    await flushPromises();
    expect(sent).toEqual([]);
    expect(store.items[0]?.title).toBe("Brakes");
  });

  it("is possible on a row of a table, whose file does not change", async () => {
    store.items = [item({ readonly: true })];
    const view = await panel("Review");
    await view.find("button.dec-refuse").trigger("click");
    await flushPromises();
    expect(sent[0]?.body.meaning).toBe("rejected");
  });

  it("waits until the edits are saved", async () => {
    const view = await panel("Review");
    editField("REQ-1", "title", "Brakes");
    await view.find("button.dec-relu").trigger("click");
    await flushPromises();
    expect(sent).toEqual([]);
    expect(store.status).toContain("Save your edits of REQ-1");
  });

  it("says why the server refuses it, and which revision an old one is about", async () => {
    approvals = [{ actor: "zoe", meaning: "approved", revision: 1, at: "?" }];
    refusal = "read it again";
    const view = await panel("Review");
    expect(view.find(".decision").text()).toContain("on revision 1 (now 3)");
    await view.find("button.dec-approve").trigger("click");
    await flushPromises();
    expect(store.status).toContain("read it again");
  });
});

describe("link to check", () => {
  beforeEach(() => {
    states = [{ rel: "verified_by", to: "TC-1", state: "changed", accepted_revision: 1, current: "r2@sha384-x" }];
  });

  const read = async (view: Awaited<ReturnType<typeof panel>>): Promise<void> => {
    expect(view.find("button.linkaccept").exists()).toBe(false);
    await view.find("button.linkread").trigger("click");
    await flushPromises();
  };

  it("is accepted as it was read", async () => {
    const view = await panel();
    expect(view.find(".linknote").text()).toContain("The target has changed since revision 1");
    await read(view);
    for (const text of ["Press", "Press twice.", "Bench: B2"]) expect(view.find(".linktarget").text()).toContain(text);
    // The target changes again, and somebody else changes the source.
    held["TC-1"] = { ...held["TC-1"], content: "r3@sha384-y" };
    held["REQ-1"] = { ...held["REQ-1"], title: "Brakes" };
    await view.find("button.linkaccept").trigger("click");
    await flushPromises();
    expect(sent).toEqual([
      { path: "/links/accept", body: { item: "REQ-1", actor: "local", rel: "verified_by", to: "TC-1", seen: "r2@sha384-x" } },
    ]);
    expect(view.find(".linknote").exists()).toBe(false);
    expect(store.items[0]).toMatchObject({ revision: 4, title: "Brakes" });
  });

  it("keeps the former revision when the source cannot be read again", async () => {
    const view = await panel();
    await read(view);
    delete held["REQ-1"];
    await view.find("button.linkaccept").trigger("click");
    await flushPromises();
    expect(sent).toHaveLength(1);
    expect(store.items[0]?.revision).toBe(3);
  });

  it("says why the target cannot be read", async () => {
    delete held["TC-1"];
    const view = await panel();
    await read(view);
    expect(store.status).toContain("Cannot read TC-1");
    expect(view.find("button.linkaccept").exists()).toBe(false);
  });

  it("keeps its warning after a refusal, or with edits to save", async () => {
    const view = await panel();
    await read(view);
    refusal = "has changed since you read it";
    await view.find("button.linkaccept").trigger("click");
    await flushPromises();
    expect(store.status).toContain("has changed since you read it");
    await read(view);
    editField("REQ-1", "title", "Brakes");
    await view.find("button.linkaccept").trigger("click");
    await flushPromises();
    expect(sent).toHaveLength(1);
    expect(view.find(".linknote").exists()).toBe(true);
  });

  it("offers nothing to accept when the target is missing", async () => {
    states = [{ rel: "verified_by", to: "TC-1", state: "missing" }];
    const view = await panel();
    expect(view.find(".linknote").text()).toContain("does not exist");
    expect(view.find("button.linkaccept").exists()).toBe(false);
  });
});

describe("roles", () => {
  afterEach(() => {
    store.projects = [];
  });

  it("offers a decision to a reviewer, and the acceptance of a link to an author", async () => {
    states = [{ rel: "verified_by", to: "TC-1", state: "changed", accepted_revision: 1, current: "r2@sha384-x" }];
    const offered = async (role: Role): Promise<[boolean, boolean]> => {
      store.projects = [{ id: "p1", name: "P", role }];
      const links = await panel();
      const review = await panel("Review");
      const buttons = review.findAll(".dec-approve, .dec-relu, .dec-refuse");
      expect(buttons).toHaveLength(3);
      return [links.find(".linkread").exists(), buttons.every((b) => b.attributes("disabled") === undefined)];
    };
    expect(await offered("reader")).toEqual([false, false]);
    expect(await offered("author")).toEqual([true, false]);
    expect(await offered("reviewer")).toEqual([true, true]);
  });
});

describe("titles of the linked objects", () => {
  it("are asked for once each", async () => {
    const ids = ["TC-1", "TC-2", "TC-3", "GONE"];
    const asked: string[] = [];
    vi.stubGlobal("fetch", async (url: string) => {
      const id = url.split("/item/")[1];
      if (!id) return json({ rows: [] });
      asked.push(id);
      if (id === "GONE") return json({ error: "no item" }, 404);
      await new Promise((done) => setTimeout(done, 5 * asked.length));
      return json({ ...item({ id }), title: `Title of ${id}` });
    });
    store.items = [item({ links: [...ids, "TC-1"].map((to, n) => ({ rel: n < 4 ? "verified_by" : "covers", to })) })];
    const view = mount(PropertiesPanel);
    await vi.waitFor(() => expect(view.text()).toContain("Title of TC-3"));
    expect(asked.sort()).toEqual([...ids].sort());
  });
});
