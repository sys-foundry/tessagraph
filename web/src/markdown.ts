/** Text of a statement as the editor writes it, with the references put back.
 *
 * The editor escapes every bracket of the plain text, so `[[REQ-0001]]` would
 * be saved as `\[\[REQ-0001\]\]`, which is no longer a reference. */
export function keepRefs(md: string): string {
  return md.replace(/\\?\[\\?\[((?:[\w.:-]|\\_)+)\\?\]\\?\]/g, (_, id: string) => `[[${id.replace(/\\_/g, "_")}]]`);
}

type Change = (text: string) => string;

/** Applies `change` to the text outside of escaped characters and of inline
 * code, which a run of as many backquotes as the first one ends. */
function outsideInlineCode(text: string, change: Change): string {
  const runs = new Map<number, number[]>();
  for (const m of text.matchAll(/`+/g)) {
    const starts = runs.get(m[0].length);
    if (starts) starts.push(m.index);
    else runs.set(m[0].length, [m.index]);
  }
  // From the last to the first, so that `pop` gives the next one.
  for (const starts of runs.values()) starts.reverse();
  let out = "";
  let at = 0;
  for (const m of text.matchAll(/\\[\s\S]|`+/g)) {
    if (m.index < at) continue;
    let end = m.index + m[0].length;
    if (m[0].startsWith("`")) {
      const starts = runs.get(m[0].length) ?? [];
      while ((starts.at(-1) ?? end) < end) starts.pop();
      const close = starts.at(-1);
      if (close === undefined) continue;
      end = close + m[0].length;
    }
    out += change(text.slice(at, m.index)) + text.slice(m.index, end);
    at = end;
  }
  return out + change(text.slice(at));
}

/** Applies `change` to the text outside of code: blocks between fences, and
 * inline code. */
function outsideCode(md: string, change: Change): string {
  let out = "";
  let text = "";
  let fence = "";
  for (const line of md.split(/(?<=\n)/)) {
    const [, mark = "", rest = ""] = /^ {0,3}(`{3,}|~{3,})(.*)/.exec(line) ?? [];
    if (fence) {
      out += line;
      if (mark.startsWith(fence) && !rest.trim()) fence = "";
    } else if (mark && !(mark.startsWith("`") && rest.includes("`"))) {
      out += outsideInlineCode(text, change) + line;
      text = "";
      fence = mark;
    } else {
      // There, also after the mark of a list or of a quote, a bare `>` would
      // open a quote.
      text += line.replace(/^([ \t]*(?:(?:[-*+>]|\d+[.)])[ \t]+)*)&gt;/, "$1\\>");
    }
  }
  return out + outsideInlineCode(text, change);
}

/** `<`, `>` and `&` as typed: the editor writes them as HTML entities, which
 * the documents would print letter by letter. */
function keepSigns(md: string): string {
  return outsideCode(md, (text) =>
    text.replace(/&(lt|gt|amp);/g, (_, name: string) => ({ lt: "<", gt: ">" })[name] ?? "&"),
  );
}

/** What is saved for a statement written in the rich editor. */
export function savedMarkdown(md: string): string {
  return keepSigns(keepRefs(md));
}

/** Drops what changes the layout of the Markdown but not its meaning. */
function meaning(md: string): string {
  return md
    .replace(/\\([!-/:-@[-`{-~])/g, "$1")
    .replace(/^([ \t]*)[*+] /gm, "$1- ")
    .replace(/^[ \t]*\|.*$/gm, (row) => row.replace(/-{2,}/g, "-").split("|").map((cell) => cell.trim()).join("|"))
    .replace(/\s+/g, " ")
    .trim();
}

/** Whether the rich editor gives back the statement that it was given. If not,
 * it does not know a part of it (image, check box, footnote...) and saving its
 * text would remove that part from the file. */
export function sameStatement(source: string, written: string): boolean {
  return meaning(source) === meaning(written);
}
