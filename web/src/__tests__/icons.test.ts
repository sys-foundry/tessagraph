// @vitest-environment jsdom
/** Icons of the item types: what is drawn, and the choice in the library. */
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const files: Record<string, Record<string, string>> = {
  c: { cube: "M-cube", car: "M-car", "car-crash": "M-crash", checklist: "M-list" },
  f: { "file-description": "M-file" },
  s: { "steering-wheel": "M-wheel" },
  words: { cube: "3d", car: "vehicles drive", "car-crash": "vehicles accident", "steering-wheel": "vehicles car", "file-description": "document" },
};
let down: boolean;
let asked: string[];
enableAutoUnmount(afterEach);
beforeEach(() => {
  vi.resetModules();
  down = false;
  asked = [];
  vi.stubGlobal("fetch", vi.fn(async (url: string) => {
    const name = /icons\/(\w+)\.json$/.exec(url)?.[1] ?? "";
    asked.push(name);
    return down || !files[name] ? new Response("", { status: down ? 503 : 404 }) : new Response(JSON.stringify(files[name]));
  }));
});

async function typeIcon(kind: string, chosen?: string) {
  const { store } = await import("../store");
  store.boot = { kinds: [{ kind, label: kind, prefix: "X", icon: chosen }] } as never;
  const icon = mount((await import("../components/TypeIcon.vue")).default, { props: { kind } });
  await flushPromises();
  return { icon, path: () => icon.get("path").attributes("d") };
}

describe("icon of a type", () => {
  it("is the one chosen, or the usual one of the type", async () => {
    expect((await typeIcon("requirement")).path()).toBe("M-file");
    expect((await typeIcon("requirement", "car")).path()).toBe("M-car");
    expect((await typeIcon("safety_goal")).path()).toBe("M-cube");
    expect(asked).toEqual(["f", "c"]);
  });

  it("falls back when the library does not hold the name", async () => {
    expect((await typeIcon("requirement", "constructor")).path()).toBe("M-cube");
    expect((await typeIcon("requirement", "../secret")).path()).toBe("M-cube");
    expect(asked.every((a) => a === "c")).toBe(true);
    // No file for this first sign: asked once.
    expect((await typeIcon("requirement", "9-lives")).path()).toBe("M-cube");
    expect((await typeIcon("requirement", "9-lives")).path()).toBe("M-cube");
    expect(asked.filter((a) => a === "9")).toHaveLength(1);
  });

  it("draws nothing without the library, and asks again later", async () => {
    down = true;
    expect((await typeIcon("safety_goal")).path()).toBe("");
    down = false;
    expect((await typeIcon("safety_goal")).path()).toBe("M-cube");
  });
});

describe("table", () => {
  it("draws the icon of a type that the project does not declare", async () => {
    const { store } = await import("../store");
    const row = (id: string, kind: string) => ({ id, uid: id, kind, title: id, status: "draft", revision: 1, owner: "", doc: "D", section: "", context: "", links: [], attrs: {}, body_md: "" });
    Object.assign(store, { boot: { kinds: [{ kind: "requirement", label: "Requirement", prefix: "R", icon: "car" }] }, items: [row("R1", "requirement"), row("H1", "hazard")], docId: "D", gridScope: "doc" });
    const grid = mount((await import("../views/GridView.vue")).default, { global: { stubs: { RevoGrid: { name: "TestGrid", props: ["columns"], template: "<i />" } } } });
    await flushPromises();
    const column = grid.getComponent({ name: "TestGrid" }).props("columns").find((c: { prop: string }) => c.prop === "kind");
    const h = (tag: string, given: { d?: string }, inside: unknown[]): string => (tag === "path" ? String(given.d) : inside.join(" "));
    expect(column.cellTemplate(h, { model: { kind: "requirement" } })).toBe("M-car Requirement");
    expect(column.cellTemplate(h, { model: { kind: "hazard" } })).toBe("M-cube Hazard");
  });
});

describe("choice of an icon", () => {
  async function picker(icon = "") {
    const box = mount((await import("../admin/IconPicker.vue")).default, { props: { kind: "requirement", label: "Requirement", modelValue: icon }, attachTo: document.body });
    await flushPromises();
    return box;
  }

  it("finds by name and by meaning, the closest first", async () => {
    const box = await picker();
    expect(box.findAll(".iconchoice").length).toBeGreaterThan(40);
    expect(box.get('[aria-pressed="true"]').attributes("title")).toBe("file-description");
    expect(asked).not.toContain("words");
    await box.get(".iconsearch").setValue("car");
    await flushPromises();
    expect(box.findAll(".iconchoice").map((b) => b.attributes("title"))).toEqual(["car", "car-crash", "steering-wheel"]);
    await box.get(".iconsearch").setValue("nothing like it");
    await flushPromises();
    expect(box.get(".iconcount").text()).toContain("Try another word");
    await box.get(".iconsearch").setValue("Car");
    await flushPromises();
    await box.get(".iconchoice").trigger("click");
    expect(box.emitted("update:modelValue")).toEqual([["car"]]);
    expect(box.emitted("close")).toHaveLength(1);
  });

  it("goes back to the usual one, and says when a name is unknown", async () => {
    const box = await picker("cat");
    expect(box.text()).toContain("“cat” is not in this library");
    await box.get(".iconreset").trigger("click");
    expect(box.emitted("update:modelValue")).toEqual([[""]]);
  });

  it("says that the library cannot be read, and can try again", async () => {
    const box = await picker();
    down = true;
    await box.get(".iconsearch").setValue("car");
    await flushPromises();
    expect(box.get("[role=alert]").text()).toContain("cannot be read");
    expect(box.find(".iconchoice").exists()).toBe(false);
    expect(box.find(".iconcount").exists()).toBe(false);
    down = false;
    await box.get(".iconsearch").setValue("cars");
    await box.get(".iconsearch").setValue("car");
    await flushPromises();
    expect(box.find("[role=alert]").exists()).toBe(false);
    await box.get(".iconpicker").trigger("keydown", { key: "Escape" });
    expect(box.emitted("close")).toHaveLength(1);
  });
});
