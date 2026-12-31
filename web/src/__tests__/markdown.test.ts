import { describe, expect, it } from "vitest";
import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { Markdown } from "@tiptap/markdown";
import { TableKit } from "@tiptap/extension-table";
import { keepRefs } from "../markdown";

/** What is saved after the editor has read `md` and nothing was changed. */
function roundTrip(md: string): string {
  const ed = new Editor({ extensions: [StarterKit, Markdown, TableKit], content: md, contentType: "markdown" });
  const out = keepRefs(ed.getMarkdown());
  ed.destroy();
  return out.trim();
}

describe("statement through the editor", () => {
  it.each([
    "See [[ACME-00001]]; verified by [[TC_A-00016]].",
    "**Bold**, *italic* and `code`.",
    "1. Place the target.\n2. Drive at 60 km/h.",
    "- one\n- two",
    "First paragraph.\n\nSecond paragraph.",
    "## Heading\n\nText",
    "```\nlet a = [1];\n```",
  ])("keeps %j", (md) => {
    expect(roundTrip(md)).toBe(md);
  });

  it("keeps the cells of a table", () => {
    const out = roundTrip("| Signal | Range |\n| --- | --- |\n| [[SIG-0001]] | 0 to 5 V |");
    expect(out).toMatch(/\|\s*Signal\s*\|\s*Range\s*\|/);
    expect(out).toMatch(/\|\s*\[\[SIG-0001\]\]\s*\|\s*0 to 5 V\s*\|/);
  });

  it("leaves other escaped brackets alone", () => {
    expect(keepRefs("a \\[note\\] b")).toBe("a \\[note\\] b");
  });
});
