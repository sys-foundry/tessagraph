/** Traceability table: what an item is linked to, whoever carries the link. */
import { describe, expect, it } from "vitest";
import type { ItemDto, LinkRelDto } from "../api";
import { traceColumns, traceRows } from "../trace";

const rel = (from: string, to: string): LinkRelDto => ({ id: `${from}-${to}`, label: "", from, to }) as unknown as LinkRelDto;
const item = (id: string, kind: string, ...to: string[]): ItemDto =>
  ({ id, kind, title: id, links: to.map((t) => ({ rel: "x", to: t })) }) as unknown as ItemDto;

describe("traceability", () => {
  it("expects the types that the relations of a type lead to", () => {
    const rels = [rel("requirement", "testcase"), rel("requirement", "testcase"), rel("requirement", "requirement"), rel("risk", "requirement")];
    expect(traceColumns("requirement", rels)).toEqual(["testcase"]);
    // Nothing leaves a test case: what leads to it is shown.
    expect(traceColumns("testcase", rels)).toEqual(["requirement"]);
    expect(traceColumns("acronym", rels)).toEqual([]);
  });

  it("finds the links written on either side, once each", () => {
    const items = [item("R1", "requirement", "T1"), item("R2", "requirement"), item("R3", "requirement", "GONE"), item("T1", "testcase", "R1"), item("T2", "testcase", "R2")];
    const rows = traceRows("requirement", items, ["testcase"]);
    expect(rows.map((r) => r.linked.get("testcase")?.map((i) => i.id))).toEqual([["T1"], ["T2"], []]);
    expect(rows.map((r) => r.complete)).toEqual([true, true, false]);
  });
});
