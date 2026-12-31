import { describe, expect, it } from "vitest";
import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { Markdown } from "@tiptap/markdown";
import { TableKit } from "@tiptap/extension-table";
import { keepRefs, sameStatement, savedMarkdown } from "../markdown";

/** What is saved after the editor has read `md` and nothing was changed. */
function roundTrip(md: string): string {
  const ed = new Editor({ extensions: [StarterKit, Markdown, TableKit], content: md, contentType: "markdown" });
  const out = savedMarkdown(ed.getMarkdown());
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
    "See [the standard](https://example.org/iso).",
    "> A quote",
    "Latency < 5 ms, load > 80 % & no loss.",
    "Use `a < b && c > d` here, then x < y.",
    "```\nif a < b && c > d\n```",
    "Written as `&lt;` in HTML.",
    "First line<br>second <b>line</b>",
    "- \\> 5 V\n- one",
    "1. \\> 5 V",
    "> \\> 5 V",
    "```\n> 5 V\n&gt; 5 V\n```",
  ])("keeps %j", (md) => {
    expect(roundTrip(md)).toBe(md);
  });

  it("keeps the cells of a table", () => {
    const out = roundTrip("| Signal | Range |\n| --- | --- |\n| [[SIG-0001]] | 0 to 5 V |");
    expect(out).toMatch(/\|\s*Signal\s*\|\s*Range\s*\|/);
    expect(out).toMatch(/\|\s*\[\[SIG-0001\]\]\s*\|\s*0 to 5 V\s*\|/);
  });

  it.each([
    ["``a ` &lt;`` &lt;", "``a ` &lt;`` <"],
    ["one ` alone &lt;", "one ` alone <"],
    ["\\`&lt;` &lt;", "\\`<` <"],
    ["```` md\n```\n&lt;\n````\n&lt;", "```` md\n```\n&lt;\n````\n<"],
    ["```a``` &lt;", "```a``` <"],
    ["~~~\n&lt;", "~~~\n&lt;"],
    ["```\n&gt; 5 V\n```", "```\n&gt; 5 V\n```"],
    ["`a`&gt; b", "`a`> b"],
  ])("changes the signs outside of code only: %j", (written, saved) => {
    expect(savedMarkdown(written)).toBe(saved);
  });

  it("stays fast on a text full of backquotes", () => {
    const text = Array.from({ length: 2000 }, (_, i) => "`".repeat((i % 700) + 1)).join(" ");
    const start = performance.now();
    savedMarkdown(text);
    expect(performance.now() - start).toBeLessThan(1000);
  });

  it("does not turn a typed > into a quote", () => {
    expect(savedMarkdown("&gt; 5 V\n\na &gt; b")).toBe("\\> 5 V\n\na > b");
  });

  it.each([
    "* star\n* list",
    "| a | b |\n|---|--:|\n| 1 | 2 |",
    "a_b_c and 3 * 4",
    "First line\nsecond line",
  ])("accepts a mere change of layout: %j", (md) => {
    expect(sameStatement(md, roundTrip(md))).toBe(true);
  });

  it.each([
    "![Brake circuit](brake.png)",
    "- [ ] to do\n- [x] done",
    "Text[^1].\n\n[^1]: note",
    "H~2~O",
  ])("notices what the editor cannot keep: %j", (md) => {
    expect(sameStatement(md, roundTrip(md))).toBe(false);
  });

  it("leaves other escaped brackets alone", () => {
    expect(keepRefs("a \\[note\\] b")).toBe("a \\[note\\] b");
  });
});
