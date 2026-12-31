/** Traceability table: the types that an item is expected to be linked to. */
import { describe, expect, it } from "vitest";
import type { LinkRelDto } from "../api";
import { traceColumns } from "../trace";

const rel = (from: string, to: string): LinkRelDto => ({ id: `${from}-${to}`, label: "", from, to }) as unknown as LinkRelDto;

describe("traceability", () => {
  it("expects the types that the relations of a type lead to", () => {
    const rels = [rel("requirement", "testcase"), rel("requirement", "testcase"), rel("requirement", "requirement"), rel("risk", "requirement")];
    expect(traceColumns("requirement", rels)).toEqual(["testcase"]);
    // Nothing leaves a test case: what leads to it is shown.
    expect(traceColumns("testcase", rels)).toEqual(["requirement"]);
    expect(traceColumns("acronym", rels)).toEqual([]);
    // An end open to any type hides nothing.
    expect(traceColumns("requirement", [rel("risk", "requirement"), rel("requirement", "")])).toEqual(["risk"]);
  });
});
