// @vitest-environment jsdom
/** A statement that the rich editor cannot write back is edited as Markdown. */
import { enableAutoUnmount, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { nextTick } from "vue";
import ItemCard from "../components/ItemCard.vue";
import type { ItemDto } from "../api";
import { store } from "../store";

const FIGURE = "Circuit:\n\n![Brake circuit](brake.png)\n\n- [ ] to check";

function show(body: string) {
  const item: ItemDto = {
    id: "REQ-0001",
    kind: "requirement",
    uid: "REQ-0001",
    title: "Brake",
    status: "draft",
    revision: 1,
    owner: "",
    doc: "SRS",
    section: "",
    context: "",
  };
  store.doc = { id: "SRS", title: "SRS", sections: [{ name: "", items: [item] }] } as unknown as typeof store.doc;
  store.bodies = { "REQ-0001": body };
  return mount(ItemCard, { props: { item: { ...item, body_md: body } } });
}

// The editor keeps a timer: it must not outlive the page of the test.
enableAutoUnmount(afterEach);

beforeEach(() => {
  store.pending = [];
});

describe("statement of a card", () => {
  it("opens the rich editor when nothing would be lost", async () => {
    const card = show("Stop within **35 m**.");
    await nextTick();
    expect(card.find(".tiptap-body").exists()).toBe(true);
    expect(card.find("textarea.source").exists()).toBe(false);
  });

  it("shows the Markdown when the rich editor would lose a part", async () => {
    const card = show(FIGURE);
    await nextTick();
    expect(card.find(".tiptap-body").exists()).toBe(false);
    expect((card.find("textarea.source").element as HTMLTextAreaElement).value).toBe(FIGURE);
    expect(store.pending).toEqual([]);
  });

  it("queues exactly what was typed in the Markdown", async () => {
    const card = show(FIGURE);
    await nextTick();
    await card.find("textarea.source").setValue(`${FIGURE}\n- [ ] to weld`);
    expect(store.pending.map((e) => [e.field, e.value])).toEqual([["body_md", `${FIGURE}\n- [ ] to weld`]]);
  });

  it("stays in the Markdown when the server gives back the text without its last blanks", async () => {
    const card = show(FIGURE);
    await nextTick();
    await card.find("textarea.source").setValue("hello\n");
    await card.setProps({ item: { ...card.props("item"), body_md: "hello" } });
    await nextTick();
    expect(card.find("textarea.source").exists()).toBe(true);
  });

  it("switches when the text arrives after the card", async () => {
    const card = show("");
    await card.setProps({ item: { ...card.props("item"), body_md: FIGURE } });
    await nextTick();
    expect(card.find("textarea.source").exists()).toBe(true);
    expect(store.pending).toEqual([]);
  });
});
